use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};
use crate::config::{ServerConfig, RouteConfig};
use crate::http::{HttpRequest, error_response};
use crate::chunked::{ResponseType, ChunkedResponse, should_use_chunked_encoding};
use crate::session::{get_session_manager, Cookie, get_session_id};

// Directory entry for sorting and display
#[derive(Debug)]
struct DirectoryEntry {
    name: String,
    is_directory: bool,
    size: u64,
    modified: SystemTime,
}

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
        let mut file_path: &str = path.trim_start_matches('/');
        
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

// Handle directory requests
fn handle_directory_request(
    full_path: &str, 
    route: &RouteConfig, 
    config: &ServerConfig, 
    extra_headers: &str,
    original_path: &str
) -> ResponseType {
    // First, try to serve index file if it exists
    if let Some(index) = &route.index {
        let index_path = format!("{}/{}", full_path, index);
        if Path::new(&index_path).exists() {
            match fs::read(&index_path) {
                Ok(content) => {
                    let content_type = get_content_type(&index_path);
                    let response = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: {}\r\n{}Content-Length: {}\r\nServer: {}\r\n\r\n{}",
                        content_type,
                        extra_headers,
                        content.len(),
                        config.server_name,
                        String::from_utf8_lossy(&content)
                    );
                    return ResponseType::ContentLength(response.into_bytes());
                }
                Err(_) => {
                    // Index file exists but can't be read, fall through to directory listing
                }
            }
        }
    }
    
    // No index file found, check if directory listing is enabled
    if route.directory_listing {
        // Generate directory listing
        println!("📁 Generating directory listing for: {}", full_path);
        generate_directory_listing(full_path, config, extra_headers, original_path)
    } else {
        // Directory listing disabled
        println!("🚫 Directory listing disabled for: {}", original_path);
        ResponseType::ContentLength(error_response(403, "Forbidden").into_bytes())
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

// Generate HTML directory listing (placeholder for now)
fn generate_directory_listing(
    full_path: &str, 
    config: &ServerConfig, 
    extra_headers: &str,
    original_path: &str
) -> ResponseType {
    println!("📁 Generating directory listing for: {}", full_path);
    
    // Read directory contents
    let entries = match read_directory_contents(full_path) {
        Ok(entries) => entries,
        Err(e) => {
            eprintln!("❌ Error reading directory {}: {}", full_path, e);
            return ResponseType::ContentLength(error_response(500, "Internal Server Error").into_bytes());
        }
    };
    
    // Generate HTML
    let html = generate_directory_html(original_path, &entries);
    
    let response = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\n{}Content-Length: {}\r\nServer: {}\r\n\r\n{}",
        extra_headers,
        html.len(),
        config.server_name,
        html
    );
    
    ResponseType::ContentLength(response.into_bytes())
}

// Read directory contents and get file metadata
fn read_directory_contents(path: &str) -> std::io::Result<Vec<DirectoryEntry>> {
    let mut entries = Vec::new();
    
    // Read directory
    let dir = fs::read_dir(path)?;
    
    for entry in dir {
        let entry = entry?;
        let metadata = entry.metadata()?;
        let name = entry.file_name().to_string_lossy().to_string();
        
        // Skip hidden files (starting with .)
        if name.starts_with('.') {
            continue;
        }
        
        entries.push(DirectoryEntry {
            name,
            is_directory: metadata.is_dir(),
            size: metadata.len(),
            modified: metadata.modified().unwrap_or(UNIX_EPOCH),
        });
    }
    
    // Sort entries: directories first, then files, both alphabetically
    entries.sort_by(|a, b| {
        match (a.is_directory, b.is_directory) {
            (true, false) => std::cmp::Ordering::Less,   // Directories first
            (false, true) => std::cmp::Ordering::Greater, // Files after directories
            _ => a.name.to_lowercase().cmp(&b.name.to_lowercase()), // Alphabetical within same type
        }
    });
    
    Ok(entries)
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

// Generate HTML page for directory listing
fn generate_directory_html(path: &str, entries: &[DirectoryEntry]) -> String {
    let title = format!("Index of {}", path);
    
    let mut html = format!(r#"<!DOCTYPE html>
<html>
<head>
    <meta charset="utf-8">
    <title>{}</title>
    <style>
        body {{
            font-family: Arial, sans-serif;
            margin: 20px;
            background-color: #f5f5f5;
        }}
        .container {{
            background-color: white;
            padding: 20px;
            border-radius: 8px;
            box-shadow: 0 2px 4px rgba(0,0,0,0.1);
        }}
        h1 {{
            color: #333;
            border-bottom: 2px solid #007acc;
            padding-bottom: 10px;
        }}
        table {{
            width: 100%;
            border-collapse: collapse;
            margin-top: 20px;
        }}
        th, td {{
            text-align: left;
            padding: 8px 12px;
            border-bottom: 1px solid #ddd;
        }}
        th {{
            background-color: #007acc;
            color: white;
            font-weight: bold;
        }}
        tr:hover {{
            background-color: #f0f8ff;
        }}
        a {{
            text-decoration: none;
            color: #007acc;
        }}
        a:hover {{
            text-decoration: underline;
        }}
        .directory {{
            font-weight: bold;
        }}
        .file-icon {{
            margin-right: 8px;
        }}
        .size {{
            text-align: right;
        }}
        .footer {{
            margin-top: 30px;
            padding-top: 20px;
            border-top: 1px solid #ddd;
            color: #666;
            font-size: 0.9em;
        }}
    </style>
</head>
<body>
    <div class="container">
        <h1>📁 {}</h1>
        <table>
            <thead>
                <tr>
                    <th>Name</th>
                    <th>Size</th>
                    <th>Last Modified</th>
                </tr>
            </thead>
            <tbody>"#, title, title);
    
    // Add parent directory link (unless we're at root)
    if path != "/" {
        html.push_str(r#"
                <tr>
                    <td><a href="../" class="directory">📁 ../</a></td>
                    <td>-</td>
                    <td>-</td>
                </tr>"#);
    }
    
    // Add directory entries
    for entry in entries {
        let icon = if entry.is_directory { "📁" } else { "📄" };
        let class = if entry.is_directory { "directory" } else { "" };
        let href = if entry.is_directory {
            format!("{}/", entry.name)
        } else {
            entry.name.clone()
        };
        let size = if entry.is_directory {
            "-".to_string()
        } else {
            format_file_size(entry.size)
        };
        let modified = format_timestamp(entry.modified);
        
        html.push_str(&format!(r#"
                <tr>
                    <td><a href="{}" class="{}">{} {}</a></td>
                    <td class="size">{}</td>
                    <td>{}</td>
                </tr>"#, href, class, icon, entry.name, size, modified));
    }
    
    // Close HTML
    html.push_str(&format!(r#"
            </tbody>
        </table>
        <div class="footer">
            <p>📊 {} items total</p>
            <p>Generated by Rust HTTP Server</p>
        </div>
    </div>
</body>
</html>"#, entries.len()));
    
    html
}

// Format file size in human-readable format
fn format_file_size(size: u64) -> String {
    const UNITS: &[&str] = &["B", "KB", "MB", "GB", "TB"];
    let mut size = size as f64;
    let mut unit_index = 0;
    
    while size >= 1024.0 && unit_index < UNITS.len() - 1 {
        size /= 1024.0;
        unit_index += 1;
    }
    
    if unit_index == 0 {
        format!("{} {}", size as u64, UNITS[unit_index])
    } else {
        format!("{:.1} {}", size, UNITS[unit_index])
    }
}

// Format timestamp in human-readable format
fn format_timestamp(time: SystemTime) -> String {
    match time.duration_since(UNIX_EPOCH) {
        Ok(duration) => {
            let secs = duration.as_secs();
            let days = secs / 86400;
            let hours = (secs % 86400) / 3600;
            let minutes = (secs % 3600) / 60;
            
            if days > 0 {
                format!("{} days ago", days)
            } else if hours > 0 {
                format!("{} hours ago", hours)
            } else if minutes > 0 {
                format!("{} min ago", minutes)
            } else {
                "Just now".to_string()
            }
        }
        Err(_) => "Unknown".to_string(),
    }
}