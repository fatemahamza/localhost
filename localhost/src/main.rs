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
mod error_pages;

use config::{Config, load_config_with_fallback};
use server::ServerInstance;
use connection::ConnectionPool;
use error_pages::ErrorPageManager;

fn main() -> std::io::Result<()> {
    let args: Vec<String> = env::args().collect();
    
    // Handle command line arguments
    if args.len() > 1 {
        match args[1].as_str() {
            "--generate-config" => return generate_default_config(),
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

    let default_config = "config.toml".to_string();
    let config_path = args.get(1).unwrap_or(&default_config);
    
    println!("🚀 Starting HTTP Server...");
    
    // Load configurations with fallback
    let (server_configs, error_config) = load_config_with_fallback(config_path);
    
    // Initialize error page manager
    let error_manager = match ErrorPageManager::new(&error_config) {
        Ok(manager) => manager,
        Err(e) => {
            eprintln!("⚠ Error initializing error page manager: {}", e);
            eprintln!("💡 Using fallback error templates");
            ErrorPageManager::new(&config::ErrorPagesConfig::default()).unwrap()
        }
    };
    
    // Set up event polling
    let mut poll = Poll::new()?;
    let mut events = Events::with_capacity(128);
    
    // Storage for servers and connection pool
    let mut servers = HashMap::new();
    let mut connection_pool = ConnectionPool::new();
    let mut next_token = 1;
    
    // Create and start all configured servers
    for config in server_configs {
        match ServerInstance::new(config.clone(), Token(next_token)) {
            Ok(mut server_instance) => {
                let token = server_instance.token;
                next_token += 1;
                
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
                            route.root.as_ref().unwrap_or(&"(inherited)".to_string())
                        );
                    }
                }
                
                // Print timeout configuration
                println!("  Timeouts: read={}s, write={}s, keepalive={}s",
                    server_instance.config.timeout.read_timeout_secs,
                    server_instance.config.timeout.write_timeout_secs,
                    server_instance.config.timeout.keepalive_timeout_secs
                );
                
                servers.insert(token, server_instance);
            }
            Err(e) => {
                eprintln!("❌ Failed to create server '{}' on {}:{}: {}", 
                    config.server_name, config.host, config.port, e);
            }
        }
    }
    
    if servers.is_empty() {
        eprintln!("❌ No servers could be started. Exiting.");
        std::process::exit(1);
    }
    
    println!("🎯 HTTP Server ready! Press Ctrl+C to stop.");
    
    // Track stats timing outside the loop
    let mut last_stats_time = std::time::Instant::now();
    
    // Main event loop
    loop {
        // Check for timed out connections
        let timed_out_tokens = connection_pool.check_timeouts(&error_manager);
        for token in timed_out_tokens {
            connection_pool.remove_connection(&token);
            println!("🗑️ Removed timed out connection {:?}", token);
        }
        
        // Poll for events
        if let Err(e) = poll.poll(&mut events, Some(std::time::Duration::from_millis(100))) {
            eprintln!("❌ Poll error: {}", e);
            continue;
        }
        
        for event in events.iter() {
            let token = event.token();
            
            if servers.contains_key(&token) {
                // Server socket event - new connection
                if let Some(server) = servers.get_mut(&token) {
                    match server.accept_connection(Token(next_token), &error_manager) {
                        Ok(mut connection) => {
                            if let Err(e) = connection.register(&mut poll) {
                                eprintln!("❌ Failed to register connection: {}", e);
                            } else {
                                println!("🔗 New connection {:?} to server '{}'", 
                                    Token(next_token), server.config.server_name);
                                connection_pool.add_connection(Token(next_token), connection);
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
                let should_remove = if let Some(connection) = connection_pool.get_connection(&token) {
                    match connection.handle_event(&mut poll, &servers, &event, &error_manager) {
                        Ok(should_close) => {
                            if should_close {
                                println!("👋 Connection {:?} closed normally", token);
                            }
                            should_close
                        }
                        Err(e) => {
                            eprintln!("❌ Connection {:?} error: {}", token, e);
                            true
                        }
                    }
                } else {
                    true
                };
                
                if should_remove {
                    connection_pool.remove_connection(&token);
                }
            }
        }
        
        // Print stats periodically - simple approach
        let now = std::time::Instant::now();
        if now.duration_since(last_stats_time) > std::time::Duration::from_secs(5) {
            last_stats_time = now;
            if connection_pool.len() > 0 {
                println!("📊 Active connections: {}", connection_pool.len());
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
            
            // Create essential directories
            if let Err(e) = std::fs::create_dir_all("./pages") {
                eprintln!("⚠ Failed to create pages directory: {}", e);
            } else {
                println!("✅ Created pages directory");
            }
            
            if let Err(e) = std::fs::create_dir_all("./uploads") {
                eprintln!("⚠ Failed to create uploads directory: {}", e);
            } else {
                println!("✅ Created uploads directory");
            }
            
            // Only create error.html if it doesn't exist
            if !std::path::Path::new("pages/error.html").exists() {
                let error_manager = ErrorPageManager::new(&config::ErrorPagesConfig::default()).unwrap();
                let sample_config = config::ServerConfig {
                    host: "localhost".to_string(),
                    port: 8080,
                    server_name: "localhost".to_string(),
                    root: "./pages".to_string(),
                    client_max_body_size: 1024,
                    timeout: config::TimeOutConfig::default(),
                    route: vec![],
                };
                let sample_page = error_manager.generate_error_page(404, "Not Found", &sample_config);
                if let Err(e) = std::fs::write("pages/error.html", sample_page) {
                    eprintln!("⚠ Failed to create sample error page: {}", e);
                } else {
                    println!("✅ Created sample error page: pages/error.html");
                }
            }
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
                println!("     Timeouts: read={}s, write={}s, keepalive={}s",
                    server.timeout.read_timeout_secs,
                    server.timeout.write_timeout_secs,
                    server.timeout.keepalive_timeout_secs);
                println!("     Routes: {}", server.route.len());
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
    println!("HTTP Server - A simple, configurable HTTP/1.1 server with error pages and timeouts");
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