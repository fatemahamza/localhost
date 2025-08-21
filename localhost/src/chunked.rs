use std::io::{Write, Result as IoResult};

/// HTTP Response types for the server
#[derive(Debug)]
pub enum ResponseType {
    ContentLength(Vec<u8>),  // Traditional response with Content-Length header
    Chunked(Vec<u8>),        // Pre-formatted chunked transfer encoding response
}

/// Streaming chunked transfer encoder
pub struct ChunkedEncoder<W: Write> {
    writer: Option<W>,
    finished: bool,
}

impl<W: Write> ChunkedEncoder<W> {
    pub fn new(writer: W) -> Self {
        Self {
            writer: Some(writer),
            finished: false,
        }
    }
    
    pub fn write_chunk(&mut self, data: &[u8]) -> IoResult<()> {
        if self.finished {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "Cannot write after finish() was called"
            ));
        }
        
        if data.is_empty() {
            return Ok(());
        }
        
        let writer = self.writer.as_mut().ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::InvalidInput, "Writer already consumed")
        })?;
        
        // Write chunk size in hex followed by CRLF
        write!(writer, "{:X}\r\n", data.len())?;
        writer.write_all(data)?;
        writer.write_all(b"\r\n")?;
        writer.flush()?;
        
        Ok(())
    }
    
    pub fn finish(&mut self) -> IoResult<()> {
        if !self.finished && self.writer.is_some() {
            let writer = self.writer.as_mut().unwrap();
            // Write the final chunk (0-length chunk followed by final CRLF)
            writer.write_all(b"0\r\n\r\n")?;
            writer.flush()?;
            self.finished = true;
        }
        Ok(())
    }
    
    pub fn into_inner(mut self) -> IoResult<W> {
        if !self.finished {
            self.finish()?;
        }
        self.writer.take().ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::InvalidInput, "Writer already consumed")
        })
    }
    
    // Helper method to write headers for chunked encoding
    pub fn write_headers(&mut self, headers: &str) -> IoResult<()> {
        let writer = self.writer.as_mut().ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::InvalidInput, "Writer already consumed")
        })?;
        writer.write_all(headers.as_bytes())?;
        writer.flush()?;
        Ok(())
    }
}

impl<W: Write> Drop for ChunkedEncoder<W> {
    fn drop(&mut self) {
        if !self.finished && self.writer.is_some() {
            let _ = self.finish();
        }
    }
}

/// Response builder for creating HTTP responses
pub struct ResponseBuilder {
    status_code: u16,
    status_text: String,
    headers: Vec<(String, String)>,
    server_name: String,
}

impl ResponseBuilder {
    pub fn new(status_code: u16, server_name: String) -> Self {
        let status_text = match status_code {
            200 => "OK",
            201 => "Created",
            206 => "Partial Content",
            301 => "Moved Permanently",
            302 => "Found",
            304 => "Not Modified",
            400 => "Bad Request",
            401 => "Unauthorized",
            403 => "Forbidden",
            404 => "Not Found",
            405 => "Method Not Allowed",
            408 => "Request Timeout",
            413 => "Payload Too Large",
            416 => "Range Not Satisfiable",
            500 => "Internal Server Error",
            501 => "Not Implemented",
            _ => "Unknown",
        }.to_string();
        
        Self {
            status_code,
            status_text,
            headers: vec![("Server".to_string(), server_name.clone())],
            server_name,
        }
    }
    
    pub fn header(mut self, key: &str, value: &str) -> Self {
        self.headers.push((key.to_string(), value.to_string()));
        self
    }
    
    pub fn content_type(self, content_type: &str) -> Self {
        self.header("Content-Type", content_type)
    }
    
    pub fn build(self, body: Vec<u8>) -> ResponseType {
        self.build_with_threshold(body, 8192) // Default 8KB threshold
    }
    
    pub fn build_with_threshold(self, body: Vec<u8>, chunk_threshold: usize) -> ResponseType {
        if body.len() > chunk_threshold {
            self.build_chunked(body, chunk_threshold)
        } else {
            self.build_content_length(body)
        }
    }
    
    pub fn build_chunked(self, body: Vec<u8>, chunk_size: usize) -> ResponseType {
        let header = self.build_header_string(true);
        let mut response_buffer = Vec::with_capacity(header.len() + body.len() + 1024); // Extra space for chunk headers
        
        // Write headers
        response_buffer.extend_from_slice(header.as_bytes());
        
        // Manually build chunked response to avoid borrowing issues
        for chunk in body.chunks(chunk_size) {
            if chunk.is_empty() {
                continue;
            }
            
            // Write chunk size in hex followed by CRLF
            let chunk_header = format!("{:X}\r\n", chunk.len());
            response_buffer.extend_from_slice(chunk_header.as_bytes());
            response_buffer.extend_from_slice(chunk);
            response_buffer.extend_from_slice(b"\r\n");
        }
        
        // Write final chunk
        response_buffer.extend_from_slice(b"0\r\n\r\n");
        
        ResponseType::Chunked(response_buffer)
    }
    
    pub fn build_content_length(self, body: Vec<u8>) -> ResponseType {
        let header = self.build_header_string(false);
        let content_length_header = format!("Content-Length: {}\r\n\r\n", body.len());
        
        let mut response = Vec::with_capacity(header.len() + content_length_header.len() + body.len());
        response.extend_from_slice(header.as_bytes());
        response.extend_from_slice(content_length_header.as_bytes());
        response.extend_from_slice(&body);
        
        ResponseType::ContentLength(response)
    }
    
    fn build_header_string(&self, chunked: bool) -> String {
        let mut header = format!("HTTP/1.1 {} {}\r\n", self.status_code, self.status_text);
        
        // Add custom headers
        for (key, value) in &self.headers {
            header.push_str(&format!("{}: {}\r\n", key, value));
        }
        
        // Add transfer encoding if chunked
        if chunked {
            header.push_str("Transfer-Encoding: chunked\r\n");
        }
        
        // Add connection keep-alive for better performance
        header.push_str("Connection: keep-alive\r\n");
        
        // Only add final CRLF if not chunked (chunked responses add it after Content-Length)
        if chunked {
            header.push_str("\r\n");
        }
        
        header
    }
    
    // Method to create a streaming chunked response (for use with TcpStream)
    pub fn build_chunked_stream<W: Write>(self, writer: W) -> IoResult<ChunkedEncoder<W>> {
        let header = self.build_header_string(true);
        let mut encoder = ChunkedEncoder::new(writer);
        encoder.write_headers(&header)?;
        Ok(encoder)
    }
    
    // Convenience methods for common responses
    pub fn ok(server_name: String) -> Self {
        Self::new(200, server_name)
    }
    
    pub fn not_found(server_name: String) -> Self {
        Self::new(404, server_name)
    }
    
    pub fn internal_error(server_name: String) -> Self {
        Self::new(500, server_name)
    }
    
    pub fn bad_request(server_name: String) -> Self {
        Self::new(400, server_name)
    }
    
    pub fn payload_too_large(server_name: String) -> Self {
        Self::new(413, server_name)
    }
    
    pub fn partial_content(server_name: String) -> Self {
        Self::new(206, server_name)
    }
}