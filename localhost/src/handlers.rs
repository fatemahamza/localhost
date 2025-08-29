use crate::cgi::{CgiExecutor, ResponseType as CgiResponseType};
use crate::chunked::{ResponseBuilder, ResponseType};
use crate::config::{RouteConfig, ServerConfig};
use crate::directory::handle_directory_request;
use crate::error_pages::ErrorPageManager;
use crate::http::HttpRequest;
use crate::session::{Cookie, get_session_id, get_session_manager};
use std::fs;
use std::path::Path;

// Threshold for when to use chunked encoding (8KB)
const CHUNKED_THRESHOLD: usize = 8192;

// --- small helper to map CGI responses to the server-wide ResponseType ---
fn map_cgi_response(resp: CgiResponseType) -> ResponseType {
    match resp {
        CgiResponseType::ContentLength(b) => ResponseType::ContentLength(b),
        CgiResponseType::Chunked(b) => ResponseType::Chunked(b),
    }
}

// Main entry point - route requests to appropriate handler based on HTTP method
pub fn handle_request(
    request: &HttpRequest,
    server_config: &ServerConfig,
    error_manager: &ErrorPageManager,
) -> ResponseType {
    // Get virtual host based on Host header
    let host_header = request.headers.get("host").map(|x| x.as_str());
    let virtual_host = match server_config.get_virtual_host(host_header) {
        Some(vhost) => vhost,
        None => {
            // No virtual host found - use fallback error response
            return ResponseType::ContentLength(error_manager.error_response_fallback(
                400,
                "Bad Request: Invalid Host",
                server_config,
            ));
        }
    };

    // First validate the request
    if let Some(error) = validate_request(request, server_config) {
        let (code, message) = error;
        return ResponseType::ContentLength(error_manager.error_response(
            code,
            message,
            server_config,
            virtual_host,
        ));
    }

    // CHECK FOR REDIRECTS FIRST
    if let Some(redirect) = server_config.find_redirect(host_header, &request.path, &request.method) {
        return handle_redirect(redirect, &request.path, server_config, virtual_host);
    }

    match request.method.as_str() {
        "GET"    => handle_get(&request.path, server_config, virtual_host, request, error_manager),
        "POST"   => handle_post(request, server_config, virtual_host, error_manager),
        "DELETE" => handle_delete(&request.path, server_config, virtual_host, error_manager),
        "PUT"    => handle_put(request, server_config, virtual_host, error_manager),
        "PATCH"  => ResponseType::ContentLength(error_manager.error_response(
            405,
            "Method Not Allowed",
            server_config,
            virtual_host,
        )),
        _ => ResponseType::ContentLength(error_manager.error_response(
            405,
            "Method Not Allowed",
            server_config,
            virtual_host,
        )),
    }
}

fn handle_redirect(
    redirect: &crate::config::RedirectConfig,
    original_path: &str,
    _server_config: &ServerConfig,
    virtual_host: &crate::config::VirtualHostConfig,
) -> ResponseType {
    let target_url = redirect.process_redirect_url(original_path);

    println!(
        "Redirecting {} -> {} ({}) for host: {}",
        original_path, target_url, redirect.redirect_type, virtual_host.server_name
    );

    let status_text = match redirect.redirect_type {
        301 => "Moved Permanently",
        302 => "Found",
        _ => "Found",
    };

    let response = format!(
        "HTTP/1.1 {} {}\r\nLocation: {}\r\nContent-Length: 0\r\nServer: {}\r\n\r\n",
        redirect.redirect_type, status_text, target_url, virtual_host.server_name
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
    server_config: &ServerConfig,
    virtual_host: &crate::config::VirtualHostConfig,
    request: &HttpRequest,
    error_manager: &ErrorPageManager,
) -> ResponseType {
    // Security check first
    if check_directory_traversal(path) {
        println!("Directory traversal attempt blocked: {}", path);
        return ResponseType::ContentLength(error_manager.error_response(403, "Forbidden", server_config, virtual_host));
    }

    let host_header = request.headers.get("host").map(|x| x.as_str());
    let Some(route) = server_config.find_matching_route(host_header, path, "GET") else {
        println!("No route found for path: '{}' on host: {}", path, virtual_host.server_name);
        return ResponseType::ContentLength(error_manager.error_response(404, "Not Found", server_config, virtual_host));
    };

    let file_root = route.root.as_ref().unwrap_or(&virtual_host.root);
    let file_path = if path.starts_with(&route.path) {
        path[route.path.len()..].trim_start_matches('/')
    } else {
        path.trim_start_matches('/')
    };

    let full_path = if file_path.is_empty() || path.ends_with('/') {
        format!("{}/{}", file_root, file_path.trim_end_matches('/'))
    } else {
        format!("{}/{}", file_root, file_path)
    };

    println!("GET - Host: '{}'", virtual_host.server_name);
    println!("GET - Route: '{}'", route.path);
    println!("GET - File root: '{}'", file_root);
    println!("GET - File path: '{}'", file_path);
    println!("GET - Full path: '{}'", full_path);

    // CGI execution first if it's a file & matches CGI
    let cgi_executor = CgiExecutor::default();
    if Path::new(&full_path).is_file() && cgi_executor.is_cgi_file(&full_path, route) {
        println!("Executing CGI script: {}", full_path);
        match cgi_executor.execute_cgi(&full_path, request, server_config, virtual_host, route) {
            Ok(resp) => return map_cgi_response(resp),
            Err(err) => {
                println!("CGI execution failed: {}", err);
                return ResponseType::ContentLength(error_manager.error_response(
                    500,
                    "Internal Server Error",
                    server_config,
                    virtual_host,
                ));
            }
        }
    }

    // Session cookie if none present
    let mut cookie_value: Option<String> = None;
    if get_session_id(&request.cookies).is_none() {
        let mut session_manager = get_session_manager().lock().unwrap();
        let session_id = session_manager.create_session();
        let cookie = Cookie::new("SESSID".to_string(), session_id);
        cookie_value = Some(cookie.to_header());
    }

    // For directory handler (expects raw header lines as &str)
    let extra_headers_for_dir = cookie_value
        .as_ref()
        .map(|v| format!("Set-Cookie: {}\r\n", v))
        .unwrap_or_default();

    if Path::new(&full_path).is_dir() {
        handle_directory_request(
            &full_path,
            route,
            server_config,
            virtual_host,
            &extra_headers_for_dir,
            path,
            error_manager,
        )
    } else {
        handle_file_request(&full_path, server_config, virtual_host, cookie_value, request, error_manager)
    }
}

// Directory traversal guard
fn check_directory_traversal(path: &str) -> bool {
    if path.contains("..")
        || path.contains("../")
        || path.contains("..\\")
        || path.contains("%2e%2e")
        || path.contains("%2E%2E")
        || path.contains("..%2f")
        || path.contains("..%2F")
        || path.contains("%2e%2e%2f")
        || path.contains("%2E%2E%2F")
        || path.contains("%2f%2e%2e")
        || path.contains("%2F%2E%2E")
    {
        return true;
    }
    false
}

fn handle_file_request(
    full_path: &str,
    server_config: &ServerConfig,
    virtual_host: &crate::config::VirtualHostConfig,
    session_cookie: Option<String>,
    _request: &HttpRequest,
    error_manager: &ErrorPageManager,
) -> ResponseType {
    match fs::read(full_path) {
        Ok(content) => {
            let content_type = get_content_type(full_path);

            let mut builder = ResponseBuilder::ok(virtual_host.server_name.clone())
                .content_type(content_type);

            if let Some(cookie_val) = session_cookie {
                builder = builder.header("Set-Cookie", &cookie_val);
            }

            // Let ResponseBuilder choose Content-Length vs Chunked
            builder.build_with_threshold(content, CHUNKED_THRESHOLD)
        }
        Err(_) => {
            ResponseType::ContentLength(error_manager.error_response(404, "Not Found", server_config, virtual_host))
        }
    }
}

fn handle_post(
    request: &HttpRequest,
    server_config: &ServerConfig,
    virtual_host: &crate::config::VirtualHostConfig,
    error_manager: &ErrorPageManager,
) -> ResponseType {
    let host_header = request.headers.get("host").map(|x| x.as_str());
    let Some(route) = server_config.find_matching_route(host_header, &request.path, "POST") else {
        return ResponseType::ContentLength(error_manager.error_response(
            405,
            "Method Not Allowed",
            server_config,
            virtual_host,
        ));
    };

    if request.body.len() > server_config.client_max_body_size {
        return ResponseType::ContentLength(error_manager.error_response(
            413,
            "Payload Too Large",
            server_config,
            virtual_host,
        ));
    }

    // Check for CGI execution
    let file_root = route.root.as_ref().unwrap_or(&virtual_host.root);
    let file_path = request.path.trim_start_matches('/');
    let full_path = format!("{}/{}", file_root, file_path);

    let cgi_executor = CgiExecutor::default();
    if Path::new(&full_path).is_file() && cgi_executor.is_cgi_file(&full_path, route) {
        println!("Executing CGI script via POST: {}", full_path);
        match cgi_executor.execute_cgi(&full_path, request, server_config, virtual_host, route) {
            Ok(resp) => return map_cgi_response(resp),
            Err(err) => {
                println!("CGI execution failed: {}", err);
                return ResponseType::ContentLength(error_manager.error_response(
                    500,
                    "Internal Server Error",
                    server_config,
                    virtual_host,
                ));
            }
        }
    }

    if request.path.starts_with("/upload") {
        handle_upload(request, route, server_config, virtual_host, error_manager)
    } else {
        let body = format!(
            "POST received on {}: {} bytes",
            request.path,
            request.body.len()
        );
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nServer: {}\r\n\r\n{}",
            body.len(),
            virtual_host.server_name,
            body
        );
        ResponseType::ContentLength(response.into_bytes())
    }
}

fn handle_upload(
    request: &HttpRequest,
    route: &RouteConfig,
    server_config: &ServerConfig,
    virtual_host: &crate::config::VirtualHostConfig,
    error_manager: &ErrorPageManager,
) -> ResponseType {
    let upload_dir = route.root.as_ref().unwrap_or(&virtual_host.root);

    if fs::create_dir_all(upload_dir).is_err() {
        return ResponseType::ContentLength(error_manager.error_response(
            500,
            "Internal Server Error",
            server_config,
            virtual_host,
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
                virtual_host.server_name,
                body
            );
            ResponseType::ContentLength(response.into_bytes())
        }
        Err(_) => ResponseType::ContentLength(error_manager.error_response(
            500,
            "Internal Server Error",
            server_config,
            virtual_host,
        )),
    }
}

fn handle_delete(
    path: &str,
    server_config: &ServerConfig,
    virtual_host: &crate::config::VirtualHostConfig,
    error_manager: &ErrorPageManager,
) -> ResponseType {
    if check_directory_traversal(path) {
        println!("Directory traversal attempt blocked in DELETE: {}", path);
        return ResponseType::ContentLength(error_manager.error_response(403, "Forbidden", server_config, virtual_host));
    }

    let host_header = None; // We don't have request object here, but virtual host is already resolved
    let Some(route) = server_config.find_matching_route(host_header, path, "DELETE") else {
        return ResponseType::ContentLength(error_manager.error_response(404, "Not Found", server_config, virtual_host));
    };

    let file_root = route.root.as_ref().unwrap_or(&virtual_host.root);
    let file_path = if path.starts_with(&route.path) {
        let remaining = &path[route.path.len()..];
        remaining.trim_start_matches('/')
    } else {
        path.trim_start_matches('/')
    };

    let full_path = format!("{}/{}", file_root, file_path);

    println!("DELETE - Host: {}", virtual_host.server_name);
    println!("DELETE - Path: {}", path);
    println!("DELETE - Route: {}", route.path);  
    println!("DELETE - File root: {}", file_root);
    println!("DELETE - File path: {}", file_path);
    println!("DELETE - Full path: {}", full_path);

    match fs::remove_file(&full_path) {
        Ok(_) => {
            let body = format!("File deleted successfully: {}", file_path);
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nServer: {}\r\n\r\n{}",
                body.len(),
                virtual_host.server_name,
                body
            );
            ResponseType::ContentLength(response.into_bytes())
        }
        Err(_) => {
            ResponseType::ContentLength(error_manager.error_response(404, "Not Found", server_config, virtual_host))
        }
    }
}

fn handle_put(
    request: &HttpRequest,
    server_config: &ServerConfig,
    virtual_host: &crate::config::VirtualHostConfig,
    error_manager: &ErrorPageManager,
) -> ResponseType {
    if check_directory_traversal(&request.path) {
        println!(
            "Directory traversal attempt blocked in PUT: {}",
            request.path
        );
        return ResponseType::ContentLength(error_manager.error_response(403, "Forbidden", server_config, virtual_host));
    }

    let host_header = request.headers.get("host").map(|x| x.as_str());
    let Some(route) = server_config.find_matching_route(host_header, &request.path, "PUT") else {
        return ResponseType::ContentLength(error_manager.error_response(404, "Not Found", server_config, virtual_host));
    };

    if request.body.len() > server_config.client_max_body_size {
        return ResponseType::ContentLength(error_manager.error_response(
            413,
            "Payload Too Large",
            server_config,
            virtual_host,
        ));
    }

    let file_root = route.root.as_ref().unwrap_or(&virtual_host.root);
    let file_path = request.path.trim_start_matches('/');

    let full_path = format!("{}/{}", file_root, file_path);

    if let Some(parent) = Path::new(&full_path).parent() {
        if fs::create_dir_all(parent).is_err() {
            return ResponseType::ContentLength(error_manager.error_response(
                500,
                "Internal Server Error",
                server_config,
                virtual_host,
            ));
        }
    }

    match fs::write(&full_path, &request.body) {
        Ok(_) => {
            let body = format!("File updated successfully: {}", file_path);
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nServer: {}\r\n\r\n{}",
                body.len(),
                virtual_host.server_name,
                body
            );
            ResponseType::ContentLength(response.into_bytes())
        }
        Err(_) => ResponseType::ContentLength(error_manager.error_response(
            500,
            "Internal Server Error",
            server_config,
            virtual_host,
        )),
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