use mio::{Events, Poll, Token};
use std::collections::HashMap;
use std::env;

mod config;
mod http;
mod server;
mod handlers;
mod chunked;
mod connection;
mod session;
mod directory;

use config::{Config, load_config_with_fallback};
use server::ServerInstance;

fn main() -> std::io::Result<()> {
    let args: Vec<String> = env::args().collect();
    
    // Handle command line arguments
    if args.len() > 1 {
        match args[1].as_str() {
            "--generate-config" => {
                return generate_default_config();
            }
            "--validate-config" => {
                let default_config = "config.toml".to_string();
                let config_path = args.get(2).unwrap_or(&default_config);
                return validate_config_file(config_path);
            }
            "--help" | "-h" => {
                print_help();
                return Ok(());
            }
            _ => {
                eprintln!("Unknown argument: {}", args[1]);
                print_help();
                std::process::exit(1);
            }
        }
    }

    // Determine config file path
    let default_config = "config.toml".to_string();
    let config_path = args.get(1).unwrap_or(&default_config);
    
    println!("🚀 Starting HTTP Server...");
    
    // Load server configurations with fallback
    let configs = load_config_with_fallback(config_path);
    
    // Set up event polling system
    let mut poll = Poll::new()?;
    let mut events = Events::with_capacity(128);
    
    // Storage for servers and connections
    let mut servers = HashMap::new();
    let mut connections = HashMap::new();
    let mut next_token = 1;
    
    // Create and start all configured servers
    for config in configs {
        match ServerInstance::new(config.clone(), Token(next_token)) {
            Ok(mut server_instance) => {
                let token = server_instance.token;
                next_token += 1;
                
                // Register server with poll
                if let Err(e) = server_instance.register(&mut poll) {
                    eprintln!("❌ Failed to register server '{}' on {}:{}: {}", 
                        config.server_name, config.host, config.port, e);
                    continue;
                }
                
                println!("✓ Server '{}' listening on {}:{}", 
                    server_instance.config.server_name,
                    server_instance.config.host,
                    server_instance.config.port
                );
                
                // Print route information
                if !server_instance.config.route.is_empty() {
                    println!("  Routes:");
                    for route in &server_instance.config.route {
                        println!("    {} {} -> {}", 
                            route.methods.join("|"), 
                            route.path,
                            route.root.as_ref().unwrap_or(&"(no root)".to_string())
                        );
                    }
                }
                
                servers.insert(token, server_instance);
            }
            Err(e) => {
                eprintln!("❌ Failed to create server '{}' on {}:{}: {}", 
                    config.server_name, config.host, config.port, e);
                eprintln!("   This might be due to port already in use or permission issues.");
            }
        }
    }
    
    if servers.is_empty() {
        eprintln!("❌ No servers could be started. Exiting.");
        std::process::exit(1);
    }
    
    println!("🎯 HTTP Server ready! Waiting for connections...");
    
    // Main event loop
    loop {
        if let Err(e) = poll.poll(&mut events, None) {
            eprintln!("❌ Poll error: {}", e);
            continue;
        }
        
        for event in events.iter() {
            let token = event.token();
            
            if servers.contains_key(&token) {
                // Server socket event - new connection
                if let Some(server) = servers.get_mut(&token) {
                    match server.accept_connection(Token(next_token)) {
                        Ok(mut connection) => {
                            if let Err(e) = connection.register(&mut poll) {
                                eprintln!("❌ Failed to register connection: {}", e);
                            } else {
                                connections.insert(Token(next_token), connection);
                                next_token += 1;
                            }
                        }
                        Err(e) => {
                            eprintln!("❌ Failed to accept connection on '{}': {}", 
                                server.config.server_name, e);
                        }
                    }
                }
            } else {
                // Client connection event
                let should_remove = if let Some(connection) = connections.get_mut(&token) {
                    match connection.handle_event(&mut poll, &servers, &event) {
                        Ok(should_close) => should_close,
                        Err(e) => {
                            eprintln!("❌ Connection error: {}", e);
                            true // Remove connection on error
                        }
                    }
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

fn generate_default_config() -> std::io::Result<()> {
    let default_config = Config::default();
    
    match default_config.save_to_file("config.toml") {
        Ok(()) => {
            println!("✅ Generated default config file: config.toml");
            println!("💡 You can now edit this file to customize your server configuration.");
        }
        Err(e) => {
            eprintln!("❌ Failed to generate config file: {}", e);
            std::process::exit(1);
        }
    }
    
    Ok(())
}

fn validate_config_file(config_path: &str) -> std::io::Result<()> {
    println!("🔍 Validating config file: {}", config_path);
    
    match Config::from_file(config_path) {
        Ok(config) => {
            println!("✅ Configuration file is valid!");
            println!("📋 Summary:");
            println!("   - {} server(s) configured", config.server.len());
            
            for (i, server) in config.server.iter().enumerate() {
                println!("   - Server {}: '{}' on {}:{}", 
                    i + 1, server.server_name, server.host, server.port);
                println!("     Root: {}", server.root);
                println!("     Max body size: {} bytes", server.client_max_body_size);
                println!("     Routes: {}", server.route.len());
                
                for route in &server.route {
                    println!("       {} {} -> {}", 
                        route.methods.join("|"), 
                        route.path,
                        route.root.as_ref().unwrap_or(&"(inherited)".to_string())
                    );
                }
            }
        }
        Err(e) => {
            eprintln!("❌ Configuration validation failed: {}", e);
            std::process::exit(1);
        }
    }
    
    Ok(())
}

fn print_help() {
    println!("HTTP Server - A simple, configurable HTTP/1.1 server");
    println!();
    println!("USAGE:");
    println!("    cargo run [OPTIONS] [CONFIG_FILE]");
    println!();
    println!("OPTIONS:");
    println!("    --generate-config    Generate a default config.toml file");
    println!("    --validate-config    Validate configuration file");
    println!("    --help, -h          Show this help message");
    println!();
    println!("EXAMPLES:");
    println!("    cargo run                          # Run with config.toml");
    println!("    cargo run custom.toml              # Run with custom config");
    println!("    cargo run -- --generate-config     # Generate default config");
    println!("    cargo run -- --validate-config     # Validate config.toml");
}