use mio::{Events, Poll, Token};
use std::collections::HashMap;
use std::env;

mod chunked;
mod config;
mod connection;
mod directory;
mod error_pages;
mod cgi;
mod handlers;
mod http;
mod server;
mod session;

use config::Config;
use connection::ConnectionPool;
use error_pages::ErrorPageManager;
use server::ServerInstance;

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
            arg if arg.starts_with("--") => {
                eprintln!("Unknown option: {}", arg);
                print_help();
                std::process::exit(1);
            }
            _ => {
                // It's a config file, fall through
            }
        }
    }

    let default_config = "config.toml".to_string();
    let config_path = args.get(1).unwrap_or(&default_config);

    println!("Starting HTTP Server...");

    // Load configurations with fallback
    let (server_configs, error_config) = match Config::from_file(config_path) {
        Ok(config) => {
            println!("✓ Loaded configuration from {}", config_path);
            (config.server, config.error_pages)
        }
        Err(config::ConfigError::ConfigFileNotFound(_)) => {
            eprintln!(
                "⚠ Config file '{}' not found, using default configuration",
                config_path
            );
            let default_config = Config::default();
            (default_config.server, default_config.error_pages)
        }
        Err(config::ConfigError::DuplicateServer(host, port)) => {
            eprintln!(
                "Duplicate port configuration detected: {}:{} is used by multiple servers",
                host, port
            );
            eprintln!("Please fix your configuration file and try again.");
            std::process::exit(1);
        }
        Err(e) => {
            eprintln!("Configuration error: {}", e);
            eprintln!("Please fix your configuration file and try again.");
            std::process::exit(1);
        }
    };

    // Initialize error page manager
    let error_manager = match ErrorPageManager::new(&error_config) {
        Ok(manager) => manager,
        Err(e) => {
            eprintln!("Error initializing error page manager: {}", e);
            eprintln!("Using fallback error templates");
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
                    eprintln!(
                        "Failed to register server on {}:{}: {}",
                        config.host, config.port, e
                    );
                    continue;
                }

                println!(
                    "✓ Server listening on {}:{} with {} virtual host(s)",
                    server_instance.config.host,
                    server_instance.config.port,
                    server_instance.config.virtual_hosts.len()
                );

                // Print virtual host information
                for (hostname, vhost) in &server_instance.config.virtual_hosts {
                    println!("Virtual Host: {} ({})", hostname, vhost.server_name);
                    println!("Root: {}", vhost.root);
                    
                    if !vhost.route.is_empty() {
                        println!("     Routes:");
                        for route in &vhost.route {
                            println!(
                                "       {} {} -> {}",
                                route.methods.join("|"),
                                route.path,
                                route.root.as_ref().unwrap_or(&"(inherited)".to_string())
                            );
                        }
                    }

                    if !vhost.redirects.is_empty() {
                        println!("     Redirects:");
                        for redirect in &vhost.redirects {
                            println!(
                                "       {} -> {} ({})",
                                redirect.from,
                                redirect.to,
                                redirect.redirect_type
                            );
                        }
                    }
                }

                // Print server-level configuration
                println!(
                    "Max body size: {} bytes",
                    server_instance.config.client_max_body_size
                );
                println!(
                    "Timeouts: read={}s, write={}s, keepalive={}s",
                    server_instance.config.timeout.read_timeout_secs,
                    server_instance.config.timeout.write_timeout_secs,
                    server_instance.config.timeout.keepalive_timeout_secs
                );

                if let Some(default_vhost) = &server_instance.config.default_virtual_host {
                    println!("Default virtual host: {}", default_vhost);
                }

                servers.insert(token, server_instance);
            }
            Err(e) => {
                eprintln!(
                    "Failed to create server on {}:{}: {}",
                    config.host, config.port, e
                );
            }
        }
    }

    if servers.is_empty() {
        eprintln!("No servers could be started. Exiting.");
        std::process::exit(1);
    }

    println!("HTTP Server ready! Press Ctrl+C to stop.");

    // Track stats timing outside the loop
    let mut last_stats_time = std::time::Instant::now();

    // Main event loop
    loop {
        // Check for timed out connections
        let timed_out_tokens = connection_pool.check_timeouts(&servers, &error_manager);

        // 🔧 FIX: Reregister timed out connections for writing
        for token in timed_out_tokens {
            if let Some(connection) = connection_pool.get_connection(&token) {
                if let Err(e) = poll.registry().reregister(
                    &mut connection.stream,
                    connection.token,
                    mio::Interest::WRITABLE,
                ) {
                    eprintln!(
                        "Failed to reregister timed out connection {:?}: {}",
                        token, e
                    );
                    connection_pool.remove_connection(&token);
                } else {
                    println!(
                        "Connection {:?} reregistered for timeout response",
                        token
                    );
                }
            }
        }

        // Poll for events
        if let Err(e) = poll.poll(&mut events, Some(std::time::Duration::from_millis(100))) {
            eprintln!("Poll error: {}", e);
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
                                eprintln!("Failed to register connection: {}", e);
                            } else {
                                println!(
                                    "New connection {:?} to server {}:{}",
                                    Token(next_token),
                                    server.config.host,
                                    server.config.port
                                );
                                connection_pool.add_connection(Token(next_token), connection);
                                next_token += 1;
                            }
                        }
                        Err(e) => {
                            eprintln!(
                                "Failed to accept connection on {}:{}: {}",
                                server.config.host,
                                server.config.port,
                                e
                            );
                        }
                    }
                }
            } else {
                // Client connection event
                let should_remove = if let Some(connection) = connection_pool.get_connection(&token)
                {
                    match connection.handle_event(&mut poll, &servers, &event, &error_manager) {
                        Ok(should_close) => {
                            if should_close {
                                println!("Connection {:?} closed", token);
                            }
                            should_close
                        }
                        Err(e) => {
                            eprintln!("Connection {:?} error: {}", token, e);
                            true
                        }
                    }
                } else {
                    println!("Received event for unknown connection {:?}", token);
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
                println!("Active connections: {}", connection_pool.len());
            }
        }
    }
}

fn generate_default_config() -> std::io::Result<()> {
    let default_config = Config::default();

    match default_config.save_to_file("config.toml") {
        Ok(()) => {
            println!("Generated default config file: config.toml");
            println!("You can now edit this file to customize your server configuration.");

            // Create essential directories only
            if let Err(e) = std::fs::create_dir_all("./pages") {
                eprintln!("Failed to create pages directory: {}", e);
            } else {
                println!("Created pages directory");
            }

            if let Err(e) = std::fs::create_dir_all("./uploads") {
                eprintln!("Failed to create uploads directory: {}", e);
            } else {
                println!("Created uploads directory");
            }

            if let Err(e) = std::fs::create_dir_all("./cgi-bin") {
                eprintln!("Failed to create cgi-bin directory: {}", e);
            } else {
                println!("Created cgi-bin directory");
            }

            if let Err(e) = std::fs::create_dir_all("./www") {
                eprintln!("Failed to create www directory: {}", e);
            } else {
                println!("Created www directory");
            }

            println!("Add your index.html, style.css, and error.html to the pages/ directory");
            println!("Each virtual host can have its own document root and routes");
        }
        Err(e) => {
            eprintln!("Failed to generate config file: {}", e);
            std::process::exit(1);
        }
    }

    Ok(())
}

fn validate_config_file(config_path: &str) -> std::io::Result<()> {
    println!("Validating config file: {}", config_path);

    match Config::from_file(config_path) {
        Ok(config) => {
            println!("Configuration file is valid!");
            println!("Summary:");
            println!("   - {} server(s) configured", config.server.len());

            for (i, server) in config.server.iter().enumerate() {
                println!(
                    "   - Server {}: {}:{} with {} virtual host(s)",
                    i + 1,
                    server.host,
                    server.port,
                    server.virtual_hosts.len()
                );
                println!("     Max body size: {} bytes", server.client_max_body_size);
                println!(
                    "     Timeouts: read={}s, write={}s, keepalive={}s",
                    server.timeout.read_timeout_secs,
                    server.timeout.write_timeout_secs,
                    server.timeout.keepalive_timeout_secs
                );

                if let Some(default_vhost) = &server.default_virtual_host {
                    println!("     Default virtual host: {}", default_vhost);
                }

                println!("     Virtual Hosts:");
                for (hostname, vhost) in &server.virtual_hosts {
                    println!("       {} ({})", hostname, vhost.server_name);
                    println!("         Root: {}", vhost.root);
                    println!("         Routes: {}", vhost.route.len());
                    println!("         Redirects: {}", vhost.redirects.len());
                    
                    if vhost.error_pages.is_some() {
                        println!("         Custom error pages: Yes");
                    }
                }
            }

            // Validate directories exist
            println!("\nChecking directory structure:");
            for server in &config.server {
                for (hostname, vhost) in &server.virtual_hosts {
                    if std::path::Path::new(&vhost.root).exists() {
                        println!("    {}: {} exists", hostname, vhost.root);
                    } else {
                        println!("     {}: {} does not exist", hostname, vhost.root);
                    }

                    // Check route-specific directories
                    for route in &vhost.route {
                        if let Some(route_root) = &route.root {
                            if std::path::Path::new(route_root).exists() {
                                println!("      Route {}: {} exists", route.path, route_root);
                            } else {
                                println!("       Route {}: {} does not exist", route.path, route_root);
                            }
                        }
                    }
                }
            }

            // Check error page template
            if std::path::Path::new(&config.error_pages.template_path).exists() {
                println!("    Error template: {} exists", config.error_pages.template_path);
            } else {
                println!("     Error template: {} does not exist", config.error_pages.template_path);
            }
        }
        Err(e) => {
            eprintln!("Configuration validation failed: {}", e);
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
