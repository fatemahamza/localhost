// src/http.rs - Simplified HTTP module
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

        // Parse headers
        let mut headers = HashMap::new();
        let mut header_end = 0;

        for line in lines {
            if line.is_empty() {
                break;
            }

            if let Some((key, value)) = line.split_once(':') {
                headers.insert(
                    key.trim().to_lowercase(),
                    value.trim().to_string(),
                );
            }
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
    
    // Simple malformation check
    pub fn is_malformed(&self) -> bool {
        if self.method.is_empty() || self.path.is_empty() {
            return true;
        }
        
        // Check for valid HTTP methods
        match self.method.as_str() {
            "GET" | "POST" | "PUT" | "DELETE" | "HEAD" | "OPTIONS" | "PATCH" => false,
            _ => true,
        }
    }
}