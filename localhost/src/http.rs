use std::collections::HashMap;

#[derive(Debug)]
pub struct HttpRequest {
    pub method: String,
    pub path: String,
    pub headers: HashMap<String, String>,
    pub body: Vec<u8>,
    pub body_complete: bool,
}

impl HttpRequest {
    pub fn parse(data: &[u8]) -> Option<Self> {
        let request_str = String::from_utf8_lossy(data);
        
        if !request_str.contains("\r\n\r\n") {
            return None;
        }
        
        let mut lines = request_str.lines();
        let request_line = lines.next()?;
        let parts: Vec<&str> = request_line.split_whitespace().collect();
        
        if parts.len() != 3 {
            return None;
        }
        
        let method = parts[0].to_string();
        let path = parts[1].to_string();
        
        let mut headers = HashMap::new();
        let mut header_end = 0;
        
        for line in lines {
            if line.is_empty() {
                break;
            }
            if let Some((key, value)) = line.split_once(':') {
                headers.insert(
                    key.trim().to_lowercase(),
                    value.trim().to_string()
                );
            }
        }
        
        if let Some(pos) = request_str.find("\r\n\r\n") {
            header_end = pos + 4;
        }
        
        let body = if header_end < data.len() {
            data[header_end..].to_vec()
        } else {
            Vec::new()
        };
        
        let content_length = headers.get("content-length")
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(0);
        
        let body_complete = body.len() >= content_length;
        
        Some(HttpRequest {
            method,
            path,
            headers,
            body,
            body_complete,
        })
    }
}

pub fn error_response(code: u16, message: &str) -> String {
    let body = format!("<h1>{} {}</h1>", code, message);
    format!(
        "HTTP/1.1 {} {}\r\nContent-Type: text/html\r\nContent-Length: {}\r\n\r\n{}",
        code, message, body.len(), body
    )
}