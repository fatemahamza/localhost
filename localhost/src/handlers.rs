use std::fs;
use std::path::Path;
use crate::config::ServerConfig;
use crate::http::{HttpRequest, error_response};
use crate::chunked::{ResponseType, ChunkedResponse, should_use_chunked_encoding};

pub fn handle_request(request: &HttpRequest, server_config: &ServerConfig) -> ResponseType {
    match request.method.as_str() {
        "GET" => handle_get(&request.path, server_config, request),
        "POST" => handle_post(request, server_config),
        "DELETE" => handle_delete(&request.path, server_config),
        _ => ResponseType::ContentLength(error_response(405, "Method Not Allowed").into_bytes()),
    }
}

fn handle_get(path: &str, config: &ServerConfig, request: &HttpRequest) -> ResponseType {
    if let Some(route) = config.find_matching_route(path, "GET") {
        let file_root = route.root.as_ref().unwrap_or(&config.root);
        let mut file_path = path.trim_start_matches('/');
        
        if file_path.is_empty() || file_path == "/" {
            file_path = route.index.as_ref().map(|s| s.as_str()).unwrap_or("index.html");
        }
        
        let full_path = format!("{}/{}", file_root, file_path);
        
        if file_path.contains("..") {
            return ResponseType::ContentLength(error_response(403, "Forbidden").into_bytes());
        }
        
        match fs::read(&full_path) {
            Ok(content) => {
                let content_type = get_content_type(&full_path);
                
                if should_use_chunked_encoding(request, Some(content.len())) {
                    let headers = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: {}\r\nTransfer-Encoding: chunked\r\n\r\n",
                        content_type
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
                        "HTTP/1.1 200 OK\r\nContent-Type: {}\r\nContent-Length: {}\r\n\r\n{}",
                        content_type,
                        content.len(),
                        String::from_utf8_lossy(&content)
                    );
                    ResponseType::ContentLength(response.into_bytes())
                }
            }
            Err(_) => ResponseType::ContentLength(error_response(404, "Not Found").into_bytes()),
        }
    } else {
        ResponseType::ContentLength(error_response(405, "Method Not Allowed").into_bytes())
    }
}

fn handle_post(request: &HttpRequest, config: &ServerConfig) -> ResponseType {
    if let Some(route) = config.find_matching_route(&request.path, "POST") {
        match request.path.as_str() {
            "/upload" => {
                if request.body.len() > config.client_max_body_size {
                    return ResponseType::ContentLength(error_response(413, "Request Entity Too Large").into_bytes());
                }
                
                let upload_dir = route.root.as_ref().unwrap_or(&config.root);
                fs::create_dir_all(upload_dir).ok();
                
                let filename = format!("{}/upload_{}.bin", upload_dir, 
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap()
                        .as_secs());
                
                match fs::write(&filename, &request.body) {
                    Ok(_) => {
                        let body = format!("File uploaded successfully: {}", filename);
                        let response = format!(
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{}",
                            body.len(),
                            body
                        );
                        ResponseType::ContentLength(response.into_bytes())
                    }
                    Err(_) => ResponseType::ContentLength(error_response(500, "Internal Server Error").into_bytes()),
                }
            }
            _ => {
                let body = format!("POST received: {} bytes", request.body.len());
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{}",
                    body.len(),
                    body
                );
                ResponseType::ContentLength(response.into_bytes())
            }
        }
    } else {
        ResponseType::ContentLength(error_response(405, "Method Not Allowed").into_bytes())
    }
}

fn handle_delete(path: &str, config: &ServerConfig) -> ResponseType {
    if let Some(_route) = config.find_matching_route(path, "DELETE") {
        let file_root = &config.root;
        let file_path = path.trim_start_matches('/');
        let full_path = format!("{}/{}", file_root, file_path);
        
        if file_path.contains("..") {
            return ResponseType::ContentLength(error_response(403, "Forbidden").into_bytes());
        }
        
        match fs::remove_file(&full_path) {
            Ok(_) => {
                let body = format!("File deleted successfully: {}", file_path);
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{}",
                    body.len(),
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

fn get_content_type(path: &str) -> &'static str {
    match Path::new(path).extension().and_then(|s| s.to_str()) {
        Some("html") => "text/html",
        Some("css") => "text/css",
        Some("js") => "application/javascript",
        Some("json") => "application/json",
        Some("png") => "image/png",
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        _ => "text/plain",
    }
}