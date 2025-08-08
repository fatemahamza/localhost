use std::fs;
use std::path::Path;
use crate::config::{ServerConfig, RouteConfig};
use crate::http::{HttpRequest, error_response};
use crate::chunked::{ResponseType, ChunkedResponse, should_use_chunked_encoding};
use crate::session::{get_session_manager, Cookie, get_session_id};
use crate::directory::handle_directory_request;


// Main entry point - route requests to appropriate handler based on HTTP method
pub fn handle_request(request: &HttpRequest, server_config: &ServerConfig) -> ResponseType {
    match request.method.as_str() {
        "GET" => handle_get(&request.path, server_config, request),
        "POST" => handle_post(request, server_config),
        "DELETE" => handle_delete(&request.path, server_config),
        "PUT" => handle_put(request, server_config),
        "HEAD" => handle_head(&request.path, server_config, request),
        "OPTIONS" => handle_options(&request.path, server_config),
        _ => ResponseType::ContentLength(error_response(405, "Method Not Allowed").into_bytes()),
    }
}

// Handle GET requests - serve static files and directories
fn handle_get(path: &str, config: &ServerConfig, request: &HttpRequest) -> ResponseType {
    // Check if this path/method combination is allowed by routing rules
    if let Some(route) = config.find_matching_route(path, "GET") {
        let file_root = route.root.as_ref().unwrap_or(&config.root);
        let file_path: &str = path.trim_start_matches('/');
        
        // Build full path for the requested resource
        let full_path = if file_path.is_empty() || file_path.ends_with('/') {
            // Directory request
            format!("{}/{}", file_root, file_path.trim_end_matches('/'))
        } else {
            // File request
            format!("{}/{}", file_root, file_path)
        };
        
        // Security: prevent directory traversal attacks
        if file_path.contains("..") {
            return ResponseType::ContentLength(error_response(403, "Forbidden").into_bytes());
        }
        
        // Check if we need to create a session for new visitors
        let mut extra_headers = String::new();
        if get_session_id(&request.cookies).is_none() {
            let mut session_manager = get_session_manager().lock().unwrap();
            let session_id = session_manager.create_session();
            let cookie = Cookie::new("SESSID".to_string(), session_id);
            extra_headers = format!("Set-Cookie: {}\r\n", cookie.to_header());
        }
        
        // Check what type of resource this is
        if Path::new(&full_path).is_dir() {
            // This is a directory request
            handle_directory_request(&full_path, route, config, &extra_headers, path)
        } else {
            // This is a file request
            handle_file_request(&full_path, route, config, &extra_headers, request)
        }
    } else {
        ResponseType::ContentLength(error_response(405, "Method Not Allowed").into_bytes())
    }
}

// Handle file requests
fn handle_file_request(
    full_path: &str, 
    _route: &RouteConfig, 
    config: &ServerConfig, 
    extra_headers: &str,
    request: &HttpRequest
) -> ResponseType {
    match fs::read(full_path) {
        Ok(content) => {
            let content_type = get_content_type(full_path);
            
            // Use chunked encoding for large files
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
        Err(_) => ResponseType::ContentLength(error_response(404, "Not Found").into_bytes()),
    }
}

// Handle POST requests - file uploads and data processing
fn handle_post(request: &HttpRequest, config: &ServerConfig) -> ResponseType {
    if let Some(route) = config.find_matching_route(&request.path, "POST") {
        // Check if upload size exceeds server limit
        if request.body.len() > config.client_max_body_size {
            return ResponseType::ContentLength(error_response(413, "Request Entity Too Large").into_bytes());
        }

        match request.path.as_str() {
            path if path.starts_with("/upload") => {
                // Ensure upload directory exists
                let upload_dir = route.root.as_ref().unwrap_or(&config.root);
                if let Err(_) = fs::create_dir_all(upload_dir) {
                    return ResponseType::ContentLength(error_response(500, "Cannot create upload directory").into_bytes());
                }
                
                // Generate unique filename with timestamp
                let filename = format!("{}/upload_{}.bin", upload_dir, 
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap()
                        .as_secs());
                
                // Save uploaded data to file
                match fs::write(&filename, &request.body) {
                    Ok(_) => {
                        // Track upload in session if available
                        let mut session_info = String::new();
                        if let Some(session_id) = get_session_id(&request.cookies) {
                            let mut session_manager = get_session_manager().lock().unwrap();
                            if let Some(session) = session_manager.get_session(&session_id) {
                                // Store upload info in session
                                session.data.insert("last_upload".to_string(), filename.clone());
                                let upload_count = session.data.get("upload_count")
                                    .and_then(|s| s.parse::<u32>().ok())
                                    .unwrap_or(0) + 1;
                                session.data.insert("upload_count".to_string(), upload_count.to_string());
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
                    Err(_) => ResponseType::ContentLength(error_response(500, "Internal Server Error").into_bytes()),
                }
            }
            _ => {
                // Generic POST handler for other endpoints
                let body = format!("POST received on {}: {} bytes", request.path, request.body.len());
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nServer: {}\r\n\r\n{}",
                    body.len(),
                    config.server_name,
                    body
                );
                ResponseType::ContentLength(response.into_bytes())
            }
        }
    } else {
        ResponseType::ContentLength(error_response(405, "Method Not Allowed").into_bytes())
    }
}

// Handle DELETE requests - remove files from filesystem
fn handle_delete(path: &str, config: &ServerConfig) -> ResponseType {
    if let Some(route) = config.find_matching_route(path, "DELETE") {
        let file_root = route.root.as_ref().unwrap_or(&config.root);
        let file_path = path.trim_start_matches('/');
        let full_path = format!("{}/{}", file_root, file_path);
        
        // Security: prevent directory traversal attacks
        if file_path.contains("..") {
            return ResponseType::ContentLength(error_response(403, "Forbidden").into_bytes());
        }
        
        // Try to delete the requested file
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
            Err(_) => ResponseType::ContentLength(error_response(404, "Not Found").into_bytes()),
        }
    } else {
        ResponseType::ContentLength(error_response(405, "Method Not Allowed").into_bytes())
    }
}

// Handle PUT requests - update/create files
fn handle_put(request: &HttpRequest, config: &ServerConfig) -> ResponseType {
    if let Some(route) = config.find_matching_route(&request.path, "PUT") {
        // Check if upload size exceeds server limit
        if request.body.len() > config.client_max_body_size {
            return ResponseType::ContentLength(error_response(413, "Request Entity Too Large").into_bytes());
        }

        let file_root = route.root.as_ref().unwrap_or(&config.root);
        let file_path = request.path.trim_start_matches('/');
        let full_path = format!("{}/{}", file_root, file_path);
        
        // Security: prevent directory traversal attacks
        if file_path.contains("..") {
            return ResponseType::ContentLength(error_response(403, "Forbidden").into_bytes());
        }
        
        // Ensure directory exists
        if let Some(parent) = Path::new(&full_path).parent() {
            if let Err(_) = fs::create_dir_all(parent) {
                return ResponseType::ContentLength(error_response(500, "Cannot create directory").into_bytes());
            }
        }
        
        // Write file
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
            Err(_) => ResponseType::ContentLength(error_response(500, "Internal Server Error").into_bytes()),
        }
    } else {
        ResponseType::ContentLength(error_response(405, "Method Not Allowed").into_bytes())
    }
}

// Handle HEAD requests - like GET but only return headers
fn handle_head(path: &str, config: &ServerConfig, _request: &HttpRequest) -> ResponseType {
    if let Some(route) = config.find_matching_route(path, "HEAD") {
        let file_root = route.root.as_ref().unwrap_or(&config.root);
        let mut file_path = path.trim_start_matches('/');
        
        // Handle directory requests - serve index file
        if file_path.is_empty() || file_path.ends_with('/') {
            file_path = route.index.as_ref().map(|s| s.as_str()).unwrap_or("index.html");
        }
        
        let full_path = format!("{}/{}", file_root, file_path);
        
        // Security: prevent directory traversal attacks
        if file_path.contains("..") {
            return ResponseType::ContentLength(error_response(403, "Forbidden").into_bytes());
        }
        
        // Check if file exists and get its size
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
            Err(_) => ResponseType::ContentLength(error_response(404, "Not Found").into_bytes()),
        }
    } else {
        ResponseType::ContentLength(error_response(405, "Method Not Allowed").into_bytes())
    }
}

// Handle OPTIONS requests - return allowed methods
fn handle_options(path: &str, config: &ServerConfig) -> ResponseType {
    if let Some(route) = config.find_matching_route(path, "OPTIONS") {
        let allowed_methods = route.methods.join(", ");
        let response = format!(
            "HTTP/1.1 200 OK\r\nAllow: {}\r\nContent-Length: 0\r\nServer: {}\r\n\r\n",
            allowed_methods,
            config.server_name
        );
        ResponseType::ContentLength(response.into_bytes())
    } else {
        // Even if route doesn't explicitly allow OPTIONS, we can still return basic info
        let response = format!(
            "HTTP/1.1 200 OK\r\nAllow: GET, POST, DELETE, PUT, HEAD, OPTIONS\r\nContent-Length: 0\r\nServer: {}\r\n\r\n",
            config.server_name
        );
        ResponseType::ContentLength(response.into_bytes())
    }
}

// Determine MIME type based on file extension for proper Content-Type headers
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
        _ => "application/octet-stream", // Default for binary/unknown file types
    }
}