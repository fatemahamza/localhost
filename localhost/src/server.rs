use mio::{Interest, Poll, Token};
use mio::net::TcpListener;
use std::io::Result;
use crate::config::ServerConfig;
use crate::connection::Connection;

// Represents a single HTTP server listening on a specific port
pub struct ServerInstance {
    pub listener: TcpListener,          // Socket that accepts incoming connections
    pub config: ServerConfig,           // Configuration for this server
    pub token: Token,                   // Unique identifier for event polling
}

impl ServerInstance {
    // Create a new server instance bound to configured address
    pub fn new(config: ServerConfig, token: Token) -> Result<Self> {
        let addr = format!("{}:{}", config.host, config.port);
        let listener = TcpListener::bind(addr.parse().unwrap())?;
        
        Ok(ServerInstance {
            listener,
            config,
            token,
        })
    }
    
    // Register server socket with event polling system
    pub fn register(&mut self, poll: &mut Poll) -> Result<()> {
        poll.registry().register(&mut self.listener, self.token, Interest::READABLE)
    }
    
    // Accept a new client connection
    pub fn accept_connection(&mut self, token: Token) -> Result<Connection> {
        let (stream, addr) = self.listener.accept()?; // Accept incoming connection
        println!("New connection from {} on server '{}'", addr, self.config.server_name);
        
        // Create new Connection object for this client
        Connection::new(stream, self.token, token)
    }
}