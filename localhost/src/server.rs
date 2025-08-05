use mio::{Interest, Poll, Token};
use mio::net::TcpListener;
use std::io::Result;
use crate::config::ServerConfig;
use crate::connection::Connection;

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
    
    pub fn accept_connection(&mut self, token: Token) -> Result<Connection> {
        let (stream, addr) = self.listener.accept()?;
        println!("New connection from {} on server '{}'", addr, self.config.server_name);
        
        Connection::new(stream, self.token, token)
    }
}