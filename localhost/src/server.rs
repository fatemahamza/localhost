// src/server.rs - Updated to work with error manager
use mio::{Interest, Poll, Token};
use mio::net::{TcpListener, TcpStream};
use std::io::Result;
use crate::config::ServerConfig;
use crate::connection::Connection;
use crate::error_pages::ErrorPageManager;

pub struct ServerInstance {
    pub listener: TcpListener,
    pub config: ServerConfig,
    pub token: Token,
}

impl ServerInstance {
    pub fn new(config: ServerConfig, token: Token) -> Result<Self> {
        let addr = format!("{}:{}", config.host, config.port);
        let listener = TcpListener::bind(addr.parse().unwrap())?;
        
        Ok(ServerInstance {
            listener,
            config,
            token,
        })
    }
    
    pub fn register(&mut self, poll: &mut Poll) -> Result<()> {
        poll.registry().register(&mut self.listener, self.token, Interest::READABLE)
    }
    
    pub fn accept_connection(&mut self, connection_token: Token, _error_manager: &ErrorPageManager) -> Result<Connection> {
        let (stream, _addr) = self.listener.accept()?;
        Connection::new(stream, self.token, connection_token, self.config.timeout.clone())
    }
}