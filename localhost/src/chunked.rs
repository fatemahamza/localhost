// Two types of HTTP responses we can send
#[derive(Debug)]
pub enum ResponseType {
    ContentLength(Vec<u8>),             // Traditional response with known size
    Chunked(ChunkedResponse),           // Chunked transfer encoding for streaming
}

// Manages chunked transfer encoding state and data
#[derive(Debug)]
pub struct ChunkedResponse {
    chunks: Vec<Vec<u8>>,               // List of data chunks to send
    current_chunk: usize,               // Which chunk we're currently sending
    chunk_state: ChunkState,            // What part of current chunk we're sending
    bytes_sent: usize,                  // How many bytes of current chunk sent
}

// State machine for chunked encoding protocol
#[derive(Debug)]
enum ChunkState {
    Size,                               // Sending chunk size header (e.g., "1A4\r\n")
    Data,                               // Sending actual chunk data
    Trailer,                            // Sending chunk trailer ("\r\n")
    Final,                              // Sending final chunk ("0\r\n\r\n")
    Complete,                           // All chunks sent, response finished
}

impl ChunkedResponse {
    // Create new empty chunked response
    pub fn new() -> Self {
        Self {
            chunks: Vec::new(),
            current_chunk: 0,
            chunk_state: ChunkState::Size,  // Start by sending first chunk size
            bytes_sent: 0,
        }
    }
    
    // Add a chunk of data to the response
    pub fn add_chunk(&mut self, data: Vec<u8>) {
        if !data.is_empty() {
            self.chunks.push(data);
        }
    }
    
    // Check if all chunks have been sent
    pub fn is_complete(&self) -> bool {
        matches!(self.chunk_state, ChunkState::Complete)
    }
    
    // Get next bytes to write for chunked encoding protocol
    pub fn get_next_bytes(&mut self) -> Option<Vec<u8>> {
        match self.chunk_state {
            ChunkState::Size => {
                if self.current_chunk < self.chunks.len() {
                    // Send chunk size in hexadecimal + CRLF (e.g., "FF\r\n" for 255 bytes)
                    let size = self.chunks[self.current_chunk].len();
                    let size_line = format!("{:X}\r\n", size);
                    self.chunk_state = ChunkState::Data;
                    self.bytes_sent = 0;
                    Some(size_line.into_bytes())
                } else {
                    // No more chunks - send final chunk marker
                    self.chunk_state = ChunkState::Final;
                    Some(b"0\r\n\r\n".to_vec())  // Final chunk is always "0\r\n\r\n"
                }
            }
            ChunkState::Data => {
                // Send the actual chunk data
                let chunk = &self.chunks[self.current_chunk];
                let remaining = &chunk[self.bytes_sent..];
                if !remaining.is_empty() {
                    let to_send = remaining.to_vec();
                    self.bytes_sent += to_send.len();
                    if self.bytes_sent >= chunk.len() {
                        // Finished sending this chunk's data
                        self.chunk_state = ChunkState::Trailer;
                    }
                    Some(to_send)
                } else {
                    // No data left in this chunk, send trailer
                    self.chunk_state = ChunkState::Trailer;
                    Some(b"\r\n".to_vec())
                }
            }
            ChunkState::Trailer => {
                // Send CRLF after chunk data, then move to next chunk
                self.current_chunk += 1;
                self.chunk_state = ChunkState::Size;
                Some(b"\r\n".to_vec())
            }
            ChunkState::Final => {
                // Final chunk sent, mark as complete
                self.chunk_state = ChunkState::Complete;
                None  // No more data to send
            }
            ChunkState::Complete => None,  // Response is finished
        }
    }
}

// Decide whether to use chunked encoding based on request and content
pub fn should_use_chunked_encoding(request: &crate::http::HttpRequest, content_length: Option<usize>) -> bool {
    // Get HTTP version from request headers
    let http_version = request.headers.get("http-version")
        .map(|s| s.as_str())
        .unwrap_or("1.0");  // Default to HTTP/1.0 if not specified
    
    // Chunked encoding requires HTTP/1.1 or higher
    if http_version < "1.1" {
        return false;
    }
    
    // Use chunked encoding when:
    match content_length {
        None => true,                    // Unknown content size - must use chunked
        Some(size) => size > 1_048_576,  // Large files (>1MB) - prefer chunked for memory efficiency
    }
}