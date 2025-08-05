use mio::{Events, Poll, Token};
use std::collections::HashMap;

mod config;
mod http;
mod server;
mod handlers;
mod chunked;
mod connection;

// use config::ServerConfig;
use server::ServerInstance;
// use connection::{Connection, ConnectionState};
// use http::HttpRequest;
// use handlers::handle_request;

fn main() -> std::io::Result<()> {
    // Load server configurations
    let configs = config::load_config();
    
    // Set up event polling system
    let mut poll = Poll::new()?;
    let mut events = Events::with_capacity(128);
    
    // Storage for servers and connections
    let mut servers = HashMap::new();
    let mut connections = HashMap::new();
    let mut next_token = 1;
    
    // Create and start all configured servers
    for config in configs {
        let mut server_instance = ServerInstance::new(config, Token(next_token))?;
        let token = server_instance.token;
        next_token += 1;
        
        // Register server with poll
        server_instance.register(&mut poll)?;
        
        println!("Server '{}' listening on {}:{}", 
            server_instance.config.server_name,
            server_instance.config.host,
            server_instance.config.port
        );
        
        servers.insert(token, server_instance);
    }
    
    // Main event loop
    loop {
        poll.poll(&mut events, None)?;
        
        for event in events.iter() {
            let token = event.token();
            
            if servers.contains_key(&token) {
                // Server socket event - new connection
                if let Some(server) = servers.get_mut(&token) {
                    if let Ok(mut connection) = server.accept_connection(Token(next_token)) {
                        connection.register(&mut poll)?;
                        connections.insert(Token(next_token), connection);
                        next_token += 1;
                    }
                }
            } else {
                // Client connection event
                let should_remove = if let Some(connection) = connections.get_mut(&token) {
                    connection.handle_event(&mut poll, &servers, &event)?
                } else {
                    true
                };
                
                if should_remove {
                    connections.remove(&token);
                }
            }
        }
    }
}