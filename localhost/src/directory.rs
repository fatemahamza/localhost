use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};
use crate::config::{ServerConfig, RouteConfig, VirtualHostConfig};
use crate::chunked::ResponseType;
use crate::error_pages::ErrorPageManager;

#[derive(Debug)]
struct DirectoryEntry {
    name: String,
    is_directory: bool,
    size: u64,
    modified: SystemTime,
}

pub fn handle_directory_request(
    full_path: &str, 
    route: &RouteConfig, 
    server_config: &ServerConfig,
    virtual_host: &VirtualHostConfig,
    extra_headers: &str,
    original_path: &str,
    error_manager: &ErrorPageManager
) -> ResponseType {
    // Try to serve index file first
    if let Some(index) = &route.index {
        let index_path = format!("{}/{}", full_path, index);
        if std::path::Path::new(&index_path).exists() {
            match fs::read(&index_path) {
                Ok(content) => {
                    let content_type = get_content_type(&index_path);
                    let response = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: {}\r\n{}Content-Length: {}\r\nServer: {}\r\n\r\n{}",
                        content_type, extra_headers, content.len(), virtual_host.server_name,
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
    
    // Check if directory listing is enabled
    if !route.directory_listing {
        println!("🚫 Directory listing disabled for: {}", original_path);
        return ResponseType::ContentLength(error_manager.error_response(403, "Forbidden", server_config, virtual_host));
    }

    // Generate directory listing
    println!("📁 Generating directory listing for: {}", full_path);
    generate_directory_listing(full_path, server_config, virtual_host, extra_headers, original_path, error_manager)
}

fn generate_directory_listing(
    full_path: &str, 
    server_config: &ServerConfig,
    virtual_host: &VirtualHostConfig,
    extra_headers: &str,
    original_path: &str,
    error_manager: &ErrorPageManager
) -> ResponseType {
    let entries = match read_directory_contents(full_path) {
        Ok(entries) => entries,
        Err(e) => {
            eprintln!("❌ Error reading directory {}: {}", full_path, e);
            return ResponseType::ContentLength(error_manager.error_response(500, "Internal Server Error", server_config, virtual_host));
        }
    };
    
    let html = generate_directory_html(original_path, &entries);
    let response = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\n{}Content-Length: {}\r\nServer: {}\r\n\r\n{}",
        extra_headers, html.len(), virtual_host.server_name, html
    );
    
    ResponseType::ContentLength(response.into_bytes())
}

fn read_directory_contents(path: &str) -> std::io::Result<Vec<DirectoryEntry>> {
    let mut entries = Vec::new();
    let dir = fs::read_dir(path)?;
    
    for entry in dir {
        let entry = entry?;
        let metadata = entry.metadata()?;
        let name = entry.file_name().to_string_lossy().to_string();
        
        // Skip hidden files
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
    
    // Sort: directories first, then alphabetically
    entries.sort_by(|a, b| {
        match (a.is_directory, b.is_directory) {
            (true, false) => std::cmp::Ordering::Less,
            (false, true) => std::cmp::Ordering::Greater,
            _ => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
        }
    });
    
    Ok(entries)
}

fn generate_directory_html(path: &str, entries: &[DirectoryEntry]) -> String {
    let title = format!("Index of {}", path);
    
    let mut html = format!(r#"<!DOCTYPE html>
<html>
<head>
    <meta charset="utf-8">
    <title>{}</title>
    <style>
        body {{
            font-family: 'Segoe UI', Tahoma, Geneva, Verdana, sans-serif;
            margin: 20px;
            background: linear-gradient(135deg, #0E0C0A 0%, #1a1612 100%);
            color: #e8e8e8;
            min-height: 100vh;
        }}
        .container {{
            background: linear-gradient(145deg, rgba(224, 33, 138, 0.1), rgba(224, 33, 138, 0.05));
            padding: 30px;
            border-radius: 20px;
            backdrop-filter: blur(15px);
            border: 1px solid rgba(224, 33, 138, 0.3);
            box-shadow: 0 8px 32px rgba(224, 33, 138, 0.15);
        }}
        h1 {{
            background: linear-gradient(135deg, #e0218a, #ff4081);
            -webkit-background-clip: text;
            -webkit-text-fill-color: transparent;
            background-clip: text;
            border-bottom: 2px solid rgba(224, 33, 138, 0.3);
            padding-bottom: 10px;
        }}
        table {{
            width: 100%;
            border-collapse: collapse;
            margin-top: 20px;
        }}
        th, td {{
            text-align: left;
            padding: 12px;
            border-bottom: 1px solid rgba(224, 33, 138, 0.2);
        }}
        th {{
            background: rgba(224, 33, 138, 0.2);
            color: #ffffff;
            font-weight: bold;
        }}
        tr:hover {{
            background-color: rgba(224, 33, 138, 0.1);
        }}
        a {{
            text-decoration: none;
            color: #e0218a;
            transition: color 0.3s ease;
        }}
        a:hover {{
            color: #ff4081;
            text-decoration: underline;
        }}
        .directory {{
            font-weight: bold;
        }}
        .size {{
            text-align: right;
        }}
        .footer {{
            margin-top: 30px;
            padding-top: 20px;
            border-top: 1px solid rgba(224, 33, 138, 0.3);
            color: #b8b8b8;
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
    
    // Add parent directory link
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

fn get_content_type(path: &str) -> &'static str {
    match std::path::Path::new(path).extension().and_then(|s| s.to_str()) {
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