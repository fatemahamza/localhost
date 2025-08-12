use crate::session::parse_cookies;
use std::collections::HashMap;

#[derive(Debug)]
pub struct HttpRequest {
    pub method: String,
    pub path: String,
    pub headers: HashMap<String, String>,
    pub body: Vec<u8>,
    pub body_complete: bool,
    pub cookies: HashMap<String, String>,
}

impl HttpRequest {
    pub fn parse(data: &[u8]) -> Option<Self> {
        let request_str = String::from_utf8_lossy(data);

        // if !request_str.starts_with("GET ") && !request_str.starts_with("POST ") && 
        //    !request_str.starts_with("PUT ") && !request_str.starts_with("DELETE ") &&
        //    !request_str.starts_with("HEAD ") && !request_str.starts_with("OPTIONS ") {
        //     return None; // This will trigger 400 in validation
        // }

        // Check for complete headers
        if !request_str.contains("\r\n\r\n") {
            return None;
        }

        let mut lines = request_str.lines();

        // Parse request line
        let request_line = lines.next()?;
        let parts: Vec<&str> = request_line.split_whitespace().collect();

        if parts.len() != 3 {
            return None;
        }

        let method = parts[0].to_string();
        let path = parts[1].to_string();
        let version = parts[2];

        if !version.starts_with("HTTP/1.") {
            return None; // Invalid HTTP version
        }

        // Parse headers
        let mut headers = HashMap::new();
        let mut header_end = 0;
        let mut has_host_header = false;

        for line in lines {
            if line.is_empty() {
                break;
            }

            // 🔧 FIX: Better header validation
            if let Some((key, value)) = line.split_once(':') {
                let key = key.trim();
                let value = value.trim();
                
                // Validate header name (basic check)
                if key.is_empty() || key.contains(' ') {
                    return None; // Invalid header name
                }

                // Check for required Host header
                if key.to_lowercase() == "host" {
                    has_host_header = true;
                }
                
                headers.insert(key.to_lowercase(), value.to_string());
            } else {
                // Header line without colon - malformed
                return None;
            }
        }

        if version == "HTTP/1.1" && !has_host_header {
            return None; // Missing required Host header
        }

        // Parse cookies
        let cookies = if let Some(cookie_header) = headers.get("cookie") {
            parse_cookies(cookie_header)
        } else {
            HashMap::new()
        };

        // Find body start
        if let Some(pos) = request_str.find("\r\n\r\n") {
            header_end = pos + 4;
        }

        // Extract body
        let body = if header_end < data.len() {
            data[header_end..].to_vec()
        } else {
            Vec::new()
        };

        // Check if body is complete
        let content_length = headers
            .get("content-length")
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(0);

        let body_complete = body.len() >= content_length;

        Some(HttpRequest {
            method,
            path,
            headers,
            body,
            body_complete,
            cookies,
        })
    }
    
    // 🔧 FIX: Better malformation detection
    pub fn is_malformed(&self) -> bool {
        // Check for empty method or path
        if self.method.is_empty() || self.path.is_empty() {
            return true;
        }
        
        // Check for valid HTTP methods
        if !matches!(self.method.as_str(), "GET" | "POST" | "PUT" | "DELETE" | "HEAD" | "OPTIONS" | "PATCH") {
            return true;
        }
        
        // Check for valid path format
        if !self.path.starts_with('/') && !self.path.starts_with("http") {
            return true;
        }
        
        // Check for malformed content-length
        if let Some(cl_str) = self.headers.get("content-length") {
            if cl_str.parse::<usize>().is_err() {
                return true;
            }
        }
        
        false
    }
}