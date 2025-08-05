use mio::{Interest, Poll, Token};
use mio::net::TcpStream;
use std::collections::HashMap;
use std::io::{Read, Write, Result, ErrorKind};
use crate::server::ServerInstance;
use crate::http::HttpRequest;
use crate::handlers::handle_request;
use crate::chunked::ResponseType;

// Represents an active client connection with its state and data
#[derive(Debug)]
pub struct Connection {
    pub stream: TcpStream,
    pub server_token: Token,
    pub token: Token,
    pub request_buffer: Vec<u8>,
    pub response: Option<ResponseType>,
    pub bytes_written: usize,
    pub state: ConnectionState,
}

// State machine for connection lifecycle
#[derive(Debug)]
pub enum ConnectionState {
    Reading,
    Writing,
}

impl Connection {
    // Create a new connection for a client
    pub fn new(stream: TcpStream, server_token: Token, token: Token) -> Result<Self> {
        Ok(Connection {
            stream,
            server_token,
            token,
            request_buffer: Vec::new(),
            response: None,
            bytes_written: 0,
            state: ConnectionState::Reading, // Start by reading request
        })
    }
    
    // Register connection with event polling system for read events
    pub fn register(&mut self, poll: &mut Poll) -> Result<()> {
        poll.registry().register(&mut self.stream, self.token, Interest::READABLE)
    }
    
    // Handle network events on this connection (data ready to read/write)
    pub fn handle_event(
        &mut self, 
        poll: &mut Poll, 
        servers: &HashMap<Token, ServerInstance>,
        event: &mio::event::Event
    ) -> Result<bool> {
        match self.state {
            ConnectionState::Reading => self.handle_read(poll, servers, event),
            ConnectionState::Writing => self.handle_write(event),
        }
    }
    
    // Handle reading HTTP request data from client
    fn handle_read(
        &mut self, 
        poll: &mut Poll, 
        servers: &HashMap<Token, ServerInstance>,
        event: &mio::event::Event
    ) -> Result<bool> {
        if !event.is_readable() {
            return Ok(false); // Not ready to read yet
        }
        
        let mut buffer = [0; 4096]; // 4KB read buffer
        match self.stream.read(&mut buffer) {
            Ok(0) => Ok(true), // Client closed connection
            Ok(n) => {
                // Add received data to our request buffer
                self.request_buffer.extend_from_slice(&buffer[..n]);
                
                // Try to parse complete HTTP request
                if let Some(request) = HttpRequest::parse(&self.request_buffer) {
                    if request.body_complete {
                        // We have a complete request - generate response
                        let server = servers.get(&self.server_token).unwrap();
                        let response = handle_request(&request, &server.config);
                        
                        self.response = Some(response);
                        self.bytes_written = 0;
                        self.state = ConnectionState::Writing;
                        
                        // Switch to monitoring for write-ready events
                        poll.registry().reregister(
                            &mut self.stream,
                            self.token,
                            Interest::WRITABLE,
                        )?;
                    }
                    // If body not complete, continue reading in next event loop
                }
                Ok(false) // Keep connection open
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock => Ok(false), // Try again later
            Err(_) => Ok(true), // Read error - close connection
        }
    }
    
    // Handle writing HTTP response data to client
    fn handle_write(&mut self, event: &mio::event::Event) -> Result<bool> {
        if !event.is_writable() {
            return Ok(false); // Not ready to write yet
        }
        
        match &mut self.response {
            Some(ResponseType::ContentLength(buffer)) => {
                // Send traditional response with Content-Length
                let bytes_to_write = &buffer[self.bytes_written..];
                match self.stream.write(bytes_to_write) {
                    Ok(n) => {
                        self.bytes_written += n;
                        // Return true if we've sent the entire response
                        Ok(self.bytes_written >= buffer.len())
                    }
                    Err(e) if e.kind() == ErrorKind::WouldBlock => Ok(false), // Try again later
                    Err(_) => Ok(true), // Write error - close connection
                }
            }
            Some(ResponseType::Chunked(chunked_response)) => {
                // Send chunked transfer encoding response
                if let Some(chunk_bytes) = chunked_response.get_next_bytes() {
                    match self.stream.write(&chunk_bytes) {
                        Ok(n) => {
                            // Return true if chunk fully sent AND all chunks complete
                            Ok(n == chunk_bytes.len() && chunked_response.is_complete())
                        }
                        Err(e) if e.kind() == ErrorKind::WouldBlock => Ok(false), // Try again later
                        Err(_) => Ok(true), // Write error - close connection
                    }
                } else {
                    Ok(true) // No more chunks to send - close connection
                }
            }
            None => Ok(true), // No response ready - close connection
        }
    }
}