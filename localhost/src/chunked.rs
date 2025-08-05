// src/chunked.rs - Chunked transfer encoding
#[derive(Debug)]
pub enum ResponseType {
    ContentLength(Vec<u8>),
    Chunked(ChunkedResponse),
}

#[derive(Debug)]
pub struct ChunkedResponse {
    chunks: Vec<Vec<u8>>,
    current_chunk: usize,
    chunk_state: ChunkState,
    bytes_sent: usize,
}

#[derive(Debug)]
enum ChunkState {
    Size,
    Data,
    Trailer,
    Final,
    Complete,
}

impl ChunkedResponse {
    pub fn new() -> Self {
        Self {
            chunks: Vec::new(),
            current_chunk: 0,
            chunk_state: ChunkState::Size,
            bytes_sent: 0,
        }
    }
    
    pub fn add_chunk(&mut self, data: Vec<u8>) {
        if !data.is_empty() {
            self.chunks.push(data);
        }
    }
    
    pub fn is_complete(&self) -> bool {
        matches!(self.chunk_state, ChunkState::Complete)
    }
    
    pub fn get_next_bytes(&mut self) -> Option<Vec<u8>> {
        match self.chunk_state {
            ChunkState::Size => {
                if self.current_chunk < self.chunks.len() {
                    let size = self.chunks[self.current_chunk].len();
                    let size_line = format!("{:X}\r\n", size);
                    self.chunk_state = ChunkState::Data;
                    self.bytes_sent = 0;
                    Some(size_line.into_bytes())
                } else {
                    self.chunk_state = ChunkState::Final;
                    Some(b"0\r\n\r\n".to_vec())
                }
            }
            ChunkState::Data => {
                let chunk = &self.chunks[self.current_chunk];
                let remaining = &chunk[self.bytes_sent..];
                if !remaining.is_empty() {
                    let to_send = remaining.to_vec();
                    self.bytes_sent += to_send.len();
                    if self.bytes_sent >= chunk.len() {
                        self.chunk_state = ChunkState::Trailer;
                    }
                    Some(to_send)
                } else {
                    self.chunk_state = ChunkState::Trailer;
                    Some(b"\r\n".to_vec())
                }
            }
            ChunkState::Trailer => {
                self.current_chunk += 1;
                self.chunk_state = ChunkState::Size;
                Some(b"\r\n".to_vec())
            }
            ChunkState::Final => {
                self.chunk_state = ChunkState::Complete;
                None
            }
            ChunkState::Complete => None,
        }
    }
}

pub fn should_use_chunked_encoding(request: &crate::http::HttpRequest, content_length: Option<usize>) -> bool {
    let http_version = request.headers.get("http-version")
        .map(|s| s.as_str())
        .unwrap_or("1.0");
    
    if http_version < "1.1" {
        return false;
    }
    
    match content_length {
        None => true,
        Some(size) => size > 1_048_576,
    }
}