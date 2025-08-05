use mio::{Interest, Poll, Token};
use mio::net::TcpStream;
use std::collections::HashMap;
use std::io::{Read, Write, Result, ErrorKind};
use crate::server::ServerInstance;
use crate::http::HttpRequest;
use crate::handlers::handle_request;
use crate::chunked::ResponseType;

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

#[derive(Debug)]
pub enum ConnectionState {
    Reading,
    Writing,
}

impl Connection {
    pub fn new(stream: TcpStream, server_token: Token, token: Token) -> Result<Self> {
        Ok(Connection {
            stream,
            server_token,
            token,
            request_buffer: Vec::new(),
            response: None,
            bytes_written: 0,
            state: ConnectionState::Reading,
        })
    }
    
    pub fn register(&mut self, poll: &mut Poll) -> Result<()> {
        poll.registry().register(&mut self.stream, self.token, Interest::READABLE)
    }
    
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
    
    fn handle_read(
        &mut self, 
        poll: &mut Poll, 
        servers: &HashMap<Token, ServerInstance>,
        event: &mio::event::Event
    ) -> Result<bool> {
        if !event.is_readable() {
            return Ok(false);
        }
        
        let mut buffer = [0; 4096];
        match self.stream.read(&mut buffer) {
            Ok(0) => Ok(true), // Client closed connection
            Ok(n) => {
                self.request_buffer.extend_from_slice(&buffer[..n]);
                
                if let Some(request) = HttpRequest::parse(&self.request_buffer) {
                    if request.body_complete {
                        let server = servers.get(&self.server_token).unwrap();
                        let response = handle_request(&request, &server.config);
                        
                        self.response = Some(response);
                        self.bytes_written = 0;
                        self.state = ConnectionState::Writing;
                        
                        poll.registry().reregister(
                            &mut self.stream,
                            self.token,
                            Interest::WRITABLE,
                        )?;
                    }
                }
                Ok(false)
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock => Ok(false),
            Err(_) => Ok(true), // Error - close connection
        }
    }
    
    fn handle_write(&mut self, event: &mio::event::Event) -> Result<bool> {
        if !event.is_writable() {
            return Ok(false);
        }
        
        match &mut self.response {
            Some(ResponseType::ContentLength(buffer)) => {
                let bytes_to_write = &buffer[self.bytes_written..];
                match self.stream.write(bytes_to_write) {
                    Ok(n) => {
                        self.bytes_written += n;
                        Ok(self.bytes_written >= buffer.len())
                    }
                    Err(e) if e.kind() == ErrorKind::WouldBlock => Ok(false),
                    Err(_) => Ok(true), // Error - close connection
                }
            }
            Some(ResponseType::Chunked(chunked_response)) => {
                if let Some(chunk_bytes) = chunked_response.get_next_bytes() {
                    match self.stream.write(&chunk_bytes) {
                        Ok(n) => Ok(n == chunk_bytes.len() && chunked_response.is_complete()),
                        Err(e) if e.kind() == ErrorKind::WouldBlock => Ok(false),
                        Err(_) => Ok(true), // Error - close connection
                    }
                } else {
                    Ok(true) // No more chunks
                }
            }
            None => Ok(true), // No response - close connection
        }
    }
}