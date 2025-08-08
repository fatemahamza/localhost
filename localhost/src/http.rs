use crate::session::parse_cookies;
use std::collections::HashMap;

// Represents a parsed HTTP request with all its components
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
    // Parse raw HTTP request bytes into structured HttpRequest
    pub fn parse(data: &[u8]) -> Option<Self> {
        let request_str = String::from_utf8_lossy(data);

        // Check if we have complete headers (marked by double CRLF)
        if !request_str.contains("\r\n\r\n") {
            return None; // Request incomplete, need more data
        }

        let mut lines = request_str.lines();

        // Parse request line: "GET /path HTTP/1.1"
        let request_line = lines.next()?;
        let parts: Vec<&str> = request_line.split_whitespace().collect();

        if parts.len() != 3 {
            return None; // Malformed request line
        }

        let method = parts[0].to_string(); // Extract HTTP method
        let path = parts[1].to_string(); // Extract URL path

        // Parse headers into HashMap
        let mut headers = HashMap::new();
        let mut header_end = 0;

        for line in lines {
            if line.is_empty() {
                break; // Empty line marks end of headers
            }

            // Split header on first colon: "Content-Type: text/html"
            if let Some((key, value)) = line.split_once(':') {
                headers.insert(
                    key.trim().to_lowercase(), // Normalize header names
                    value.trim().to_string(),  // Clean header values
                );
            }
        }

        let cookies = if let Some(cookie_header) = headers.get("cookie") {
            parse_cookies(cookie_header)
        } else {
            HashMap::new()
        };

        // Find where headers end to locate body
        if let Some(pos) = request_str.find("\r\n\r\n") {
            header_end = pos + 4; // Skip past double CRLF
        }

        // Extract request body (everything after headers)
        let body = if header_end < data.len() {
            data[header_end..].to_vec()
        } else {
            Vec::new() // No body data
        };

        // Check if we have complete body based on Content-Length
        let content_length = headers
            .get("content-length")
            .and_then(|s| s.parse::<usize>().ok()) // Parse to number
            .unwrap_or(0); // Default to 0 if no header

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
}

// Generate standard HTTP error response
pub fn error_response(code: u16, message: &str) -> String {
    let body = format!("<h1>{} {}</h1>", code, message);
    format!(
        "HTTP/1.1 {} {}\r\nContent-Type: text/html\r\nContent-Length: {}\r\n\r\n{}",
        code,
        message,
        body.len(),
        body
    )
}
