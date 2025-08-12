use crate::chunked::ResponseType;
use crate::config::TimeOutConfig;
use crate::error_pages::ErrorPageManager;
use crate::handlers::handle_request;
use crate::http::HttpRequest;
use crate::server::ServerInstance;
use mio::net::TcpStream;
use mio::{Interest, Poll, Token};
use std::collections::HashMap;
use std::io::{ErrorKind, Read, Result, Write};
use std::time::{Duration, Instant};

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
    pub last_activity: Instant,
    pub timeout_config: TimeOutConfig,
}

// State machine for connection lifecycle
#[derive(Debug)]
pub enum ConnectionState {
    Reading,
    Writing,
    KeepingAlive,
    TimedOut, // 🔧 ADD: Explicit timeout state
}

impl Connection {
    // Create a new connection for a client
    pub fn new(
        stream: TcpStream,
        server_token: Token,
        token: Token,
        timeout_config: TimeOutConfig,
    ) -> Result<Self> {
        Ok(Connection {
            stream,
            server_token,
            token,
            request_buffer: Vec::new(),
            response: None,
            bytes_written: 0,
            state: ConnectionState::Reading, // Start by reading request
            last_activity: Instant::now(),
            timeout_config,
        })
    }

    // Register connection with event polling system for read events
    pub fn register(&mut self, poll: &mut Poll) -> Result<()> {
        poll.registry()
            .register(&mut self.stream, self.token, Interest::READABLE)
    }

    // Check if the connection has timed out
    pub fn is_timed_out(&self) -> bool {
        let elapsed = self.last_activity.elapsed();
        let timeout_secs = match self.state {
            ConnectionState::Reading => self.timeout_config.read_timeout_secs,
            ConnectionState::Writing => self.timeout_config.write_timeout_secs,
            ConnectionState::KeepingAlive => self.timeout_config.keepalive_timeout_secs,
            ConnectionState::TimedOut => return false,
        };
        elapsed > Duration::from_secs(timeout_secs)
    }

    // Update last activity timestamp
    pub fn update_activity(&mut self) {
        self.last_activity = Instant::now();
    }

    // 🔧 ADD: Handle timeout by sending 408 error page
    pub fn handle_timeout(
        &mut self,
        servers: &HashMap<Token, ServerInstance>,
        error_manager: &ErrorPageManager,
    ) -> bool {
        if let Some(server) = servers.get(&self.server_token) {
            println!(
                "⏰ Connection {:?} timed out in state {:?}",
                self.token, self.state
            );

            // Generate 408 Request Timeout error page
            let timeout_response =
                error_manager.error_response(408, "Request Timeout", &server.config);
            self.response = Some(ResponseType::ContentLength(timeout_response));
            self.bytes_written = 0;
            self.state = ConnectionState::TimedOut;
            return true; // Indicate we need to write this response
        }
        false
    }

    // Handle network events on this connection (data ready to read/write)
    pub fn handle_event(
        &mut self,
        poll: &mut Poll,
        servers: &HashMap<Token, ServerInstance>,
        event: &mio::event::Event,
        error_manager: &ErrorPageManager,
    ) -> Result<bool> {
        // Check for timeout first (but not if already in TimedOut state)
        if self.is_timed_out() {
            if self.handle_timeout(servers, error_manager) {
                // Switch to writable to send timeout response
                if let Err(e) =
                    poll.registry()
                        .reregister(&mut self.stream, self.token, Interest::WRITABLE)
                {
                    eprintln!("Failed to reregister for timeout response: {}", e);
                    return Ok(true); // Close connection on reregister failure
                }
            }
            return Ok(false); // Keep connection alive to send timeout response
        }

        self.update_activity();

        match self.state {
            ConnectionState::Reading => self.handle_read(poll, servers, event, error_manager),
            ConnectionState::Writing => self.handle_write(event),
            ConnectionState::KeepingAlive => {
                self.handle_keepalive(poll, event, servers, error_manager)
            }
            ConnectionState::TimedOut => {
                // 🔧 FIX: Send timeout response and then close connection
                let should_close = self.handle_write(event)?;
                if should_close {
                    println!(
                        "👋 Connection {:?} closed after sending timeout response",
                        self.token
                    );
                }
                Ok(should_close)
            }
        }
    }

    // Handle reading HTTP request data from client
    fn handle_read(
        &mut self,
        poll: &mut Poll,
        servers: &HashMap<Token, ServerInstance>,
        event: &mio::event::Event,
        error_manager: &ErrorPageManager,
    ) -> Result<bool> {
        if !event.is_readable() {
            return Ok(false);
        }

        let mut buffer = [0; 4096]; // 4KB read buffer
        match self.stream.read(&mut buffer) {
            Ok(0) => Ok(true), // Client closed connection
            Ok(n) => {
                self.request_buffer.extend_from_slice(&buffer[..n]);

                let server = servers.get(&self.server_token).unwrap();

                // Check if we've exceeded the configured body size limit
                if self.request_buffer.len() > server.config.client_max_body_size {
                    println!(
                        "📦 Request too large: {} bytes (limit: {})",
                        self.request_buffer.len(),
                        server.config.client_max_body_size
                    );
                    self.response = Some(ResponseType::ContentLength(
                        error_manager.error_response(413, "Payload Too Large", &server.config),
                    ));
                    self.state = ConnectionState::Writing;
                    poll.registry()
                        .reregister(&mut self.stream, self.token, Interest::WRITABLE)?;
                    return Ok(false);
                }

                let request_str = String::from_utf8_lossy(&self.request_buffer);
                if let Some(headers_end) = request_str.find("\r\n\r\n") {
                    let headers_part = &request_str[..headers_end];

                    // Look for Content-Length header
                    for line in headers_part.lines() {
                        if let Some((key, value)) = line.split_once(':') {
                            if key.trim().to_lowercase() == "content-length" {
                                if let Ok(content_length) = value.trim().parse::<usize>() {
                                    if content_length > server.config.client_max_body_size {
                                        println!(
                                            "📦 Content-Length too large: {} bytes (limit: {})",
                                            content_length, server.config.client_max_body_size
                                        );
                                        self.response = Some(ResponseType::ContentLength(
                                            error_manager.error_response(
                                                413,
                                                "Payload Too Large",
                                                &server.config,
                                            ),
                                        ));
                                        self.state = ConnectionState::Writing;
                                        poll.registry().reregister(
                                            &mut self.stream,
                                            self.token,
                                            Interest::WRITABLE,
                                        )?;
                                        return Ok(false);
                                    }
                                }
                                break;
                            }
                        }
                    }

                    // 🔧 FIX: Try to parse complete HTTP request with proper error handling
                    match HttpRequest::parse(&self.request_buffer) {
                        Some(request) => {
                            if request.body_complete {
                                // We have a complete request - generate response
                                let response =
                                    handle_request(&request, &server.config, error_manager);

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
                        None => {
                            // 🔧 FIX: We have complete headers but parsing failed = malformed request
                            println!("🚫 Malformed request detected from {:?}", self.token);
                            println!(
                                "Request data: {:?}",
                                String::from_utf8_lossy(&self.request_buffer)
                            );

                            self.response = Some(ResponseType::ContentLength(
                                error_manager.error_response(400, "Bad Request", &server.config),
                            ));
                            self.state = ConnectionState::Writing;
                            poll.registry().reregister(
                                &mut self.stream,
                                self.token,
                                Interest::WRITABLE,
                            )?;
                            return Ok(false);
                        }
                    }
                }
                // If we don't have complete headers yet (\r\n\r\n), continue reading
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
                        let finished = self.bytes_written >= buffer.len();

                        // Always close connection after timeout response
                        if matches!(self.state, ConnectionState::TimedOut) {
                            return Ok(true);
                        }

                        Ok(finished)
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

    // Handle keep-alive state (waiting for next request)
    fn handle_keepalive(
        &mut self,
        poll: &mut Poll,
        event: &mio::event::Event,
        servers: &HashMap<Token, ServerInstance>,
        error_manager: &ErrorPageManager,
    ) -> Result<bool> {
        if event.is_readable() {
            // New request coming in, switch back to reading mode
            self.request_buffer.clear();
            self.response = None;
            self.bytes_written = 0;
            self.state = ConnectionState::Reading;

            // Reregister for read events
            poll.registry()
                .reregister(&mut self.stream, self.token, Interest::READABLE)?;

            // Process the new request
            self.handle_read(poll, servers, event, error_manager)
        } else {
            Ok(false) // Continue waiting
        }
    }
}

// Connection pool for managing multiple connections and their timeouts
pub struct ConnectionPool {
    connections: HashMap<Token, Connection>,
    last_timeout_check: Instant,
}

impl ConnectionPool {
    pub fn new() -> Self {
        Self {
            connections: HashMap::new(),
            last_timeout_check: Instant::now(),
        }
    }

    pub fn add_connection(&mut self, token: Token, connection: Connection) {
        self.connections.insert(token, connection);
    }

    pub fn remove_connection(&mut self, token: &Token) -> Option<Connection> {
        self.connections.remove(token)
    }

    pub fn get_connection(&mut self, token: &Token) -> Option<&mut Connection> {
        self.connections.get_mut(token)
    }

    // 🔧 FIX: Handle timeouts by sending error pages first
    pub fn check_timeouts(
        &mut self,
        servers: &HashMap<Token, ServerInstance>,
        error_manager: &ErrorPageManager,
    ) -> Vec<Token> {
        let now = Instant::now();
        if now.duration_since(self.last_timeout_check) < Duration::from_secs(1) {
            return Vec::new(); // Check every second for better responsiveness
        }

        self.last_timeout_check = now;
        let mut timed_out_tokens = Vec::new();

        for (token, connection) in &mut self.connections {
            // 🔧 FIX: Only check for timeout if not already in TimedOut state
            if connection.is_timed_out() {
                if connection.handle_timeout(servers, error_manager) {
                    timed_out_tokens.push(*token);
                }
            }
        }

        timed_out_tokens
    }

    pub fn len(&self) -> usize {
        self.connections.len()
    }
}
