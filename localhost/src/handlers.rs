use crate::chunked::{ChunkedResponse, ResponseType, should_use_chunked_encoding};
use crate::config::{RouteConfig, ServerConfig};
use crate::directory::handle_directory_request;
use crate::error_pages::ErrorPageManager;
use crate::http::HttpRequest;
use crate::session::{Cookie, get_session_id, get_session_manager};
use std::fs;
use std::path::Path;

// Main entry point - route requests to appropriate handler based on HTTP method
pub fn handle_request(
    request: &HttpRequest,
    server_config: &ServerConfig,
    error_manager: &ErrorPageManager,
) -> ResponseType {
    // First validate the request
    if let Some(error) = validate_request(request, server_config) {
        let (code, message) = error;
        return ResponseType::ContentLength(error_manager.error_response(
            code,
            message,
            server_config,
        ));
    }

    // CHECK FOR REDIRECTS FIRST
    if let Some(redirect) = server_config.find_redirect(&request.path, &request.method) {
        return handle_redirect(redirect, &request.path, server_config);
    }

    match request.method.as_str() {
        "GET" => handle_get(&request.path, server_config, request, error_manager),
        "POST" => handle_post(request, server_config, error_manager),
        "DELETE" => handle_delete(&request.path, server_config, error_manager),
        "PUT" => handle_put(request, server_config, error_manager),
        // "HEAD" => handle_head(&request.path, server_config, request, error_manager),
        // "OPTIONS" => handle_options(&request.path, server_config, error_manager),
        "PATCH" => ResponseType::ContentLength(error_manager.error_response(
            405,
            "Method Not Allowed",
            server_config,
        )),

        _ => ResponseType::ContentLength(error_manager.error_response(
            405,
            "Method Not Allowed",
            server_config,
        )),
    }
}

fn handle_redirect(
    redirect: &crate::config::RedirectConfig,
    original_path: &str,
    config: &ServerConfig,
) -> ResponseType {
    let target_url = redirect.process_redirect_url(original_path);
    
    println!("🔀 Redirecting {} -> {} ({})", original_path, target_url, redirect.redirect_type);
    
    let status_text = match redirect.redirect_type {
        301 => "Moved Permanently",
        302 => "Found",
        _ => "Found", // Default to 302
    };

    let response = format!(
        "HTTP/1.1 {} {}\r\nLocation: {}\r\nContent-Length: 0\r\nServer: {}\r\n\r\n",
        redirect.redirect_type,
        status_text,
        target_url,
        config.server_name
    );

    ResponseType::ContentLength(response.into_bytes())
}


fn validate_request(
    request: &HttpRequest,
    server_config: &ServerConfig,
) -> Option<(u16, &'static str)> {
    if request.method.is_empty() || request.path.is_empty() {
        return Some((400, "Bad Request"));
    }

    // Check if path format is valid
    if !request.path.starts_with('/') && !request.path.starts_with("http") {
        return Some((400, "Bad Request"));
    }

    // Check Content-Length against server limits
    if let Some(content_length_str) = request.headers.get("content-length") {
        if let Ok(content_length) = content_length_str.parse::<usize>() {
            if content_length > server_config.client_max_body_size {
                return Some((413, "Payload Too Large"));
            }
        } else {
            return Some((400, "Bad Request"));
        }
    }

    // Check actual body size against server limits (important!)
    if request.body.len() > server_config.client_max_body_size {
        return Some((413, "Payload Too Large"));
    }

    None
}

fn handle_get(
    path: &str,
    config: &ServerConfig,
    request: &HttpRequest,
    error_manager: &ErrorPageManager,
) -> ResponseType {
    // 🔧 FIX: SECURITY CHECK FIRST - before anything else
    if check_directory_traversal(path) {
        println!("🚫 Directory traversal attempt blocked: {}", path);
        return ResponseType::ContentLength(error_manager.error_response(403, "Forbidden", config));
    }
    
    // Then check if route exists for GET method
    let Some(route) = config.find_matching_route(path, "GET") else {
        return ResponseType::ContentLength(error_manager.error_response(404, "Not Found", config));
    };

    let file_root = route.root.as_ref().unwrap_or(&config.root);
    let file_path = path.trim_start_matches('/');
    
    let full_path = if file_path.is_empty() || file_path.ends_with('/') {
        format!("{}/{}", file_root, file_path.trim_end_matches('/'))
    } else {
        format!("{}/{}", file_root, file_path)
    };
    
    // Session handling
    let mut extra_headers = String::new();
    if get_session_id(&request.cookies).is_none() {
        let mut session_manager = get_session_manager().lock().unwrap();
        let session_id = session_manager.create_session();
        let cookie = Cookie::new("SESSID".to_string(), session_id);
        extra_headers = format!("Set-Cookie: {}\r\n", cookie.to_header());
    }
    
    if Path::new(&full_path).is_dir() {
        handle_directory_request(
            &full_path,
            route,
            config,
            &extra_headers,
            path,
            error_manager,
        )
    } else {
        handle_file_request(&full_path, config, &extra_headers, request, error_manager)
    }
}

// Make sure you also have this function in your handlers.rs
fn check_directory_traversal(path: &str) -> bool {
    // Check for directory traversal patterns (both plain and URL-encoded)
    if path.contains("..") || 
       path.contains("../") || 
       path.contains("..\\") ||
       path.contains("%2e%2e") ||
       path.contains("%2E%2E") ||
       path.contains("..%2f") ||
       path.contains("..%2F") ||
       path.contains("%2e%2e%2f") ||
       path.contains("%2E%2E%2F") ||
       path.contains("%2f%2e%2e") ||
       path.contains("%2F%2E%2E") {
        return true;
    }
    
    false
}

fn handle_file_request(
    full_path: &str,
    config: &ServerConfig,
    extra_headers: &str,
    request: &HttpRequest,
    error_manager: &ErrorPageManager,
) -> ResponseType {
    match fs::read(full_path) {
        Ok(content) => {
            let content_type = get_content_type(full_path);

            if should_use_chunked_encoding(request, Some(content.len())) {
                let headers = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: {}\r\n{}Transfer-Encoding: chunked\r\nServer: {}\r\n\r\n",
                    content_type, extra_headers, config.server_name
                );

                let mut chunked = ChunkedResponse::new();
                chunked.add_chunk(headers.into_bytes());

                const CHUNK_SIZE: usize = 8192;
                for chunk_data in content.chunks(CHUNK_SIZE) {
                    chunked.add_chunk(chunk_data.to_vec());
                }

                ResponseType::Chunked(chunked)
            } else {
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: {}\r\n{}Content-Length: {}\r\nServer: {}\r\n\r\n{}",
                    content_type,
                    extra_headers,
                    content.len(),
                    config.server_name,
                    String::from_utf8_lossy(&content)
                );
                ResponseType::ContentLength(response.into_bytes())
            }
        }
        Err(_) => {
            ResponseType::ContentLength(error_manager.error_response(404, "Not Found", config))
        }
    }
}

fn handle_post(
    request: &HttpRequest,
    config: &ServerConfig,
    error_manager: &ErrorPageManager,
) -> ResponseType {
    let Some(route) = config.find_matching_route(&request.path, "POST") else {
        return ResponseType::ContentLength(error_manager.error_response(
            405,
            "Method Not Allowed",
            config,
        ));
    };

    // Size check is done in validate_request, but double-check here too
    if request.body.len() > config.client_max_body_size {
        return ResponseType::ContentLength(error_manager.error_response(
            413,
            "Payload Too Large",
            config,
        ));
    }

    if request.path.starts_with("/upload") {
        handle_upload(request, route, config, error_manager)
    } else {
        // Generic POST handler
        let body = format!(
            "POST received on {}: {} bytes",
            request.path,
            request.body.len()
        );
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nServer: {}\r\n\r\n{}",
            body.len(),
            config.server_name,
            body
        );
        ResponseType::ContentLength(response.into_bytes())
    }
}

fn handle_upload(
    request: &HttpRequest,
    route: &RouteConfig,
    config: &ServerConfig,
    error_manager: &ErrorPageManager,
) -> ResponseType {
    let upload_dir = route.root.as_ref().unwrap_or(&config.root);

    if fs::create_dir_all(upload_dir).is_err() {
        return ResponseType::ContentLength(error_manager.error_response(
            500,
            "Internal Server Error",
            config,
        ));
    }

    let filename = format!(
        "{}/upload_{}.bin",
        upload_dir,
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs()
    );

    match fs::write(&filename, &request.body) {
        Ok(_) => {
            let mut session_info = String::new();
            if let Some(session_id) = get_session_id(&request.cookies) {
                let mut session_manager = get_session_manager().lock().unwrap();
                if let Some(session) = session_manager.get_session(&session_id) {
                    session
                        .data
                        .insert("last_upload".to_string(), filename.clone());
                    let upload_count = session
                        .data
                        .get("upload_count")
                        .and_then(|s| s.parse::<u32>().ok())
                        .unwrap_or(0)
                        + 1;
                    session
                        .data
                        .insert("upload_count".to_string(), upload_count.to_string());
                    session_info = format!(" (Upload #{} for this session)", upload_count);
                }
            }

            let body = format!("File uploaded successfully: {}{}", filename, session_info);
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nServer: {}\r\n\r\n{}",
                body.len(),
                config.server_name,
                body
            );
            ResponseType::ContentLength(response.into_bytes())
        }
        Err(_) => ResponseType::ContentLength(error_manager.error_response(
            500,
            "Internal Server Error",
            config,
        )),
    }
}

fn handle_delete(
    path: &str,
    config: &ServerConfig,
    error_manager: &ErrorPageManager,
) -> ResponseType {
   if check_directory_traversal(path) {
        println!("🚫 Directory traversal attempt blocked in DELETE: {}", path);
        return ResponseType::ContentLength(error_manager.error_response(403, "Forbidden", config));
    }

    let Some(route) = config.find_matching_route(path, "DELETE") else {
        return ResponseType::ContentLength(error_manager.error_response(404, "Not Found", config));
    };

    let file_root = route.root.as_ref().unwrap_or(&config.root);
    let file_path = path.trim_start_matches('/');

    if check_directory_traversal(path) {
        println!("🚫 Directory traversal attempt blocked: {}", path);
        return ResponseType::ContentLength(error_manager.error_response(403, "Forbidden", config));
    }

    let full_path = format!("{}/{}", file_root, file_path);

    match fs::remove_file(&full_path) {
        Ok(_) => {
            let body = format!("File deleted successfully: {}", file_path);
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nServer: {}\r\n\r\n{}",
                body.len(),
                config.server_name,
                body
            );
            ResponseType::ContentLength(response.into_bytes())
        }
        Err(_) => {
            ResponseType::ContentLength(error_manager.error_response(404, "Not Found", config))
        }
    }
}

fn handle_put(
    request: &HttpRequest,
    config: &ServerConfig,
    error_manager: &ErrorPageManager,
) -> ResponseType {
   if check_directory_traversal(&request.path) {
        println!("🚫 Directory traversal attempt blocked in PUT: {}", request.path);
        return ResponseType::ContentLength(error_manager.error_response(403, "Forbidden", config));
    }

    let Some(route) = config.find_matching_route(&request.path, "PUT") else {
        return ResponseType::ContentLength(error_manager.error_response(404, "Not Found", config));
    };

    if request.body.len() > config.client_max_body_size {
        return ResponseType::ContentLength(error_manager.error_response(
            413,
            "Payload Too Large",
            config,
        ));
    }

    let file_root = route.root.as_ref().unwrap_or(&config.root);
    let file_path = request.path.trim_start_matches('/');

    let full_path = format!("{}/{}", file_root, file_path);

    if let Some(parent) = Path::new(&full_path).parent() {
        if fs::create_dir_all(parent).is_err() {
            return ResponseType::ContentLength(error_manager.error_response(
                500,
                "Internal Server Error",
                config,
            ));
        }
    }

    match fs::write(&full_path, &request.body) {
        Ok(_) => {
            let body = format!("File updated successfully: {}", file_path);
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nServer: {}\r\n\r\n{}",
                body.len(),
                config.server_name,
                body
            );
            ResponseType::ContentLength(response.into_bytes())
        }
        Err(_) => ResponseType::ContentLength(error_manager.error_response(
            500,
            "Internal Server Error",
            config,
        )),
    }
}

fn handle_head(
    path: &str,
    config: &ServerConfig,
    _request: &HttpRequest,
    error_manager: &ErrorPageManager,
) -> ResponseType {
    if check_directory_traversal(path) {
        println!("🚫 Directory traversal attempt blocked in HEAD: {}", path);
        return ResponseType::ContentLength(error_manager.error_response(403, "Forbidden", config));
    }

    let Some(route) = config.find_matching_route(path, "HEAD") else {
        return ResponseType::ContentLength(error_manager.error_response(404, "Not Found", config));
    };

    let file_root = route.root.as_ref().unwrap_or(&config.root);
    let mut file_path = path.trim_start_matches('/');

    if file_path.is_empty() || file_path.ends_with('/') {
        file_path = route
            .index
            .as_ref()
            .map(|s| s.as_str())
            .unwrap_or("index.html");
    }

    // // SECURITY CHECK FIRST
    if check_directory_traversal(path) {
        println!("🚫 Directory traversal attempt blocked: {}", path);
        return ResponseType::ContentLength(error_manager.error_response(403, "Forbidden", config));
    }

    let full_path = format!("{}/{}", file_root, file_path);

    match fs::metadata(&full_path) {
        Ok(metadata) => {
            let content_type = get_content_type(&full_path);
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: {}\r\nContent-Length: {}\r\nServer: {}\r\n\r\n",
                content_type,
                metadata.len(),
                config.server_name
            );
            ResponseType::ContentLength(response.into_bytes())
        }
        Err(_) => {
            ResponseType::ContentLength(error_manager.error_response(404, "Not Found", config))
        }
    }
}

fn handle_options(
    path: &str,
    config: &ServerConfig,
    error_manager: &ErrorPageManager,
) -> ResponseType {
    // 🔧 FIX: Check if route exists first, then return allowed methods
    if let Some(route) = config.find_matching_route(path, "GET") {
        // Route exists, return its allowed methods
        let allowed_methods = route.methods.join(", ");
        let response = format!(
            "HTTP/1.1 200 OK\r\nAllow: {}\r\nContent-Length: 0\r\nServer: {}\r\n\r\n",
            allowed_methods, config.server_name
        );
        ResponseType::ContentLength(response.into_bytes())
    } else {
        // Route doesn't exist, return 404
        ResponseType::ContentLength(error_manager.error_response(404, "Not Found", config))
    }
}

fn get_content_type(path: &str) -> &'static str {
    match Path::new(path).extension().and_then(|s| s.to_str()) {
        Some("html") => "text/html",
        Some("css") => "text/css",
        Some("js") => "application/javascript",
        Some("json") => "application/json",
        Some("xml") => "application/xml",
        Some("png") => "image/png",
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("svg") => "image/svg+xml",
        Some("ico") => "image/x-icon",
        Some("pdf") => "application/pdf",
        Some("zip") => "application/zip",
        Some("tar") => "application/x-tar",
        Some("gz") => "application/gzip",
        Some("mp4") => "video/mp4",
        Some("mp3") => "audio/mpeg",
        Some("wav") => "audio/wav",
        Some("txt") => "text/plain",
        Some("md") => "text/markdown",
        _ => "application/octet-stream",
    }
}

fn url_decode(s: &str) -> String {
    let mut result = String::new();
    let mut chars = s.chars().peekable();

    while let Some(c) = chars.next() {
        if c == '%' {
            // Try to parse next two characters as hex
            let hex1 = chars.next();
            let hex2 = chars.next();

            if let (Some(h1), Some(h2)) = (hex1, hex2) {
                let hex_str = format!("{}{}", h1, h2);
                if let Ok(byte_val) = u8::from_str_radix(&hex_str, 16) {
                    result.push(byte_val as char);
                    continue;
                }
            }
            // If hex parsing fails, just add the % and continue
            result.push(c);
            if let Some(h1) = hex1 {
                result.push(h1);
            }
            if let Some(h2) = hex2 {
                result.push(h2);
            }
        } else {
            result.push(c);
        }
    }
    result
}
