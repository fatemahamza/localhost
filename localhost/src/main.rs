use mio::{Events, Interest, Poll, Token};
use mio::net::{TcpListener, TcpStream};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::fs;
use std::path::Path;

// Configuration structures - like blueprints for each server
#[derive(Debug, Clone)]
struct ServerConfig {
    host: String,                    // IP address to bind to
    port: u16,                      // Port number to listen on
    server_name: String,            // Name identifier for this server
    root: String,                   // Default directory to serve files from
    client_max_body_size: usize,    // Max upload size allowed
    routes: Vec<RouteConfig>,       // List of routing rules
}

// Route configuration - rules for specific paths
#[derive(Debug, Clone)]
struct RouteConfig {
    path: String,                   // URL path this route handles
    methods: Vec<String>,           // HTTP methods allowed (GET, POST, etc.)
    root: Option<String>,           // Override default file directory
    index: Option<String>,          // Default file for directory requests
}

// Parsed HTTP request data
#[derive(Debug)]
struct HttpRequest {
    method: String,                 // GET, POST, DELETE, etc.
    path: String,                   // URL path requested
    headers: HashMap<String, String>, // HTTP headers as key-value pairs
    body: Vec<u8>,                  // Request body data
    body_complete: bool,            // Whether we've received the full body
}

// A running server instance
#[derive(Debug)]
struct ServerInstance {
    listener: TcpListener,          // The socket that accepts new connections
    config: ServerConfig,           // Configuration for this server
    token: Token,                   // Unique identifier for this server
}

// An active client connection
#[derive(Debug)]
struct Connection {
    stream: TcpStream,              // The network connection to the client
    server_token: Token,            // Which server this connection belongs to
    request_buffer: Vec<u8>,        // Data received from client so far
    response_buffer: Vec<u8>,       // Response data to send back
    bytes_written: usize,           // How much of response we've sent
    state: ConnectionState,         // Current state of this connection
}

// State machine for connection handling
#[derive(Debug)]
enum ConnectionState {
    Reading,                        // Currently receiving request from client
    Writing,                        // Currently sending response to client
}

impl HttpRequest {
    // Parse raw bytes into an HTTP request struct
    fn parse(data: &[u8]) -> Option<Self> {
        let request_str = String::from_utf8_lossy(data);
        
        // Check if we have complete headers (double CRLF marks end of headers)
        if !request_str.contains("\r\n\r\n") {
            return None; // Incomplete request, need to wait for more data
        }
        
        let mut lines = request_str.lines();
        
        // Parse the first line: "GET /path HTTP/1.1"
        let request_line = lines.next()?;
        let parts: Vec<&str> = request_line.split_whitespace().collect();
        if parts.len() != 3 {
            return None; // Malformed request line
        }
        
        let method = parts[0].to_string();  // Extract HTTP method
        let path = parts[1].to_string();    // Extract requested path
        
        // Parse headers into a HashMap
        let mut headers = HashMap::new();
        let mut header_end = 0;
        
        for line in lines {
            if line.is_empty() {
                break; // Empty line marks end of headers
            }
            // Split each header line on the first colon
            if let Some((key, value)) = line.split_once(':') {
                headers.insert(
                    key.trim().to_lowercase(),    // Header names are case-insensitive
                    value.trim().to_string()
                );
            }
        }
        
        // Find where headers end to extract body
        if let Some(pos) = request_str.find("\r\n\r\n") {
            header_end = pos + 4; // Skip past the double CRLF
        }
        
        // Extract body data (everything after headers)
        let body = if header_end < data.len() {
            data[header_end..].to_vec()
        } else {
            Vec::new() // No body data
        };
        
        // Check if we have the complete body based on Content-Length header
        let content_length = headers.get("content-length")
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(0);
        
        let body_complete = body.len() >= content_length;
        
        Some(HttpRequest {
            method,
            path,
            headers,
            body,
            body_complete,
        })
    }
}

impl ServerConfig {
    // Find which route matches a given path and method
    fn find_matching_route(&self, path: &str, method: &str) -> Option<&RouteConfig> {
        self.routes.iter().find(|route| {
            // Path must start with route path AND method must be allowed
            path.starts_with(&route.path) && route.methods.contains(&method.to_string())
        })
    }
}

// Load server configurations (hardcoded for now, TODO: read from file)
fn load_config() -> Vec<ServerConfig> {
    vec![
        // First server on port 8080
        ServerConfig {
            host: "127.0.0.1".to_string(),
            port: 8080,
            server_name: "localhost".to_string(),
            root: "./www".to_string(),
            client_max_body_size: 1048576, // 1MB
            routes: vec![
                // Root route - allows GET, POST, DELETE
                RouteConfig {
                    path: "/".to_string(),
                    methods: vec!["GET".to_string(), "POST".to_string(), "DELETE".to_string()],
                    root: Some("./www".to_string()),
                    index: Some("index.html".to_string()),
                },
                // Upload route - only POST allowed
                RouteConfig {
                    path: "/upload".to_string(),
                    methods: vec!["POST".to_string()],
                    root: Some("./uploads".to_string()),
                    index: None,
                },
                // API route - all methods allowed
                RouteConfig {
                    path: "/api".to_string(),
                    methods: vec!["GET".to_string(), "POST".to_string(), "DELETE".to_string()],
                    root: None,
                    index: None,
                },
            ],
        },
        // Second server on port 8081
        ServerConfig {
            host: "127.0.0.1".to_string(),
            port: 8081,
            server_name: "test.local".to_string(),
            root: "./www2".to_string(),
            client_max_body_size: 2097152, // 2MB
            routes: vec![
                // Only GET allowed on this server
                RouteConfig {
                    path: "/".to_string(),
                    methods: vec!["GET".to_string()],
                    root: Some("./www2".to_string()),
                    index: Some("index.html".to_string()),
                },
            ],
        },
    ]
}

// Main request handler - routes to appropriate method handler
fn handle_request(request: &HttpRequest, server_config: &ServerConfig) -> String {
    match request.method.as_str() {
        "GET" => handle_get(&request.path, server_config),
        "POST" => handle_post(request, server_config),
        "DELETE" => handle_delete(&request.path, server_config),
        _ => error_response(405, "Method Not Allowed"), // Unsupported method
    }
}

// Handle GET requests - serve static files
fn handle_get(path: &str, config: &ServerConfig) -> String {
    // Check if this path/method combination is allowed by routing rules
    if let Some(route) = config.find_matching_route(path, "GET") {
        // Use route-specific root directory or fall back to server default
        let file_root = route.root.as_ref().unwrap_or(&config.root);
        
        // Clean up the requested path
        let mut file_path = path.trim_start_matches('/');
        // If requesting root or empty path, use index file
        if file_path.is_empty() || file_path == "/" {
            file_path = route.index.as_ref().map(|s| s.as_str()).unwrap_or("index.html");
        }
        
        let full_path = format!("{}/{}", file_root, file_path);
        
        // Security: prevent directory traversal attacks
        if file_path.contains("..") {
            return error_response(403, "Forbidden");
        }
        
        // Try to read and serve the file
        match fs::read(&full_path) {
            Ok(content) => {
                let content_type = get_content_type(&full_path);
                // Build proper HTTP response with headers
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: {}\r\nContent-Length: {}\r\n\r\n{}",
                    content_type,
                    content.len(),
                    String::from_utf8_lossy(&content)
                )
            }
            Err(_) => error_response(404, "Not Found"), // File doesn't exist
        }
    } else {
        error_response(405, "Method Not Allowed") // Route doesn't allow GET
    }
}

// Handle POST requests - file uploads and data processing
fn handle_post(request: &HttpRequest, config: &ServerConfig) -> String {
    if let Some(route) = config.find_matching_route(&request.path, "POST") {
        match request.path.as_str() {
            "/upload" => {
                // Special handling for file uploads
                if request.body.len() > config.client_max_body_size {
                    return error_response(413, "Request Entity Too Large");
                }
                
                // Save uploaded data to file
                let upload_dir = route.root.as_ref().unwrap_or(&config.root);
                fs::create_dir_all(upload_dir).ok(); // Create directory if it doesn't exist
                
                // Generate unique filename with timestamp
                let filename = format!("{}/upload_{}.bin", upload_dir, 
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap()
                        .as_secs());
                
                match fs::write(&filename, &request.body) {
                    Ok(_) => {
                        let body = format!("File uploaded successfully: {}", filename);
                        format!(
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{}",
                            body.len(),
                            body
                        )
                    }
                    Err(_) => error_response(500, "Internal Server Error"),
                }
            }
            _ => {
                // Generic POST response for other paths
                let body = format!("POST received: {} bytes", request.body.len());
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{}",
                    body.len(),
                    body
                )
            }
        }
    } else {
        error_response(405, "Method Not Allowed") // Route doesn't allow POST
    }
}

// Handle DELETE requests - remove files
fn handle_delete(path: &str, config: &ServerConfig) -> String {
    println!("DELETE request for path: {}", path);
    
    if let Some(_route) = config.find_matching_route(path, "DELETE") {
        println!("Route found for DELETE");
        
        // Use server's default root directory
        let file_root = &config.root;
        let file_path = path.trim_start_matches('/');
        let full_path = format!("{}/{}", file_root, file_path);
        
        println!("Attempting to delete: {}", full_path);
        
        // Security check to prevent directory traversal
        if file_path.contains("..") {
            return error_response(403, "Forbidden");
        }
        
        // Try to delete the file
        match fs::remove_file(&full_path) {
            Ok(_) => {
                let body = format!("File deleted successfully: {}", file_path);
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{}",
                    body.len(),
                    body
                )
            }
            Err(e) => {
                println!("Delete failed: {}", e);
                error_response(404, "Not Found") // File doesn't exist or can't be deleted
            }
        }
    } else {
        println!("No matching route for DELETE {}", path);
        error_response(405, "Method Not Allowed") // Route doesn't allow DELETE
    }
}

// Determine MIME type based on file extension
fn get_content_type(path: &str) -> &'static str {
    match Path::new(path).extension().and_then(|s| s.to_str()) {
        Some("html") => "text/html",
        Some("css") => "text/css",
        Some("js") => "application/javascript",
        Some("json") => "application/json",
        Some("png") => "image/png",
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        _ => "text/plain", // Default for unknown file types
    }
}

// Generate HTTP error response
fn error_response(code: u16, message: &str) -> String {
    let body = format!("<h1>{} {}</h1>", code, message);
    format!(
        "HTTP/1.1 {} {}\r\nContent-Type: text/html\r\nContent-Length: {}\r\n\r\n{}",
        code, message, body.len(), body
    )
}

fn main() -> std::io::Result<()> {
    // Load server configurations
    let configs = load_config();
    
    // Set up event polling system
    let mut poll = Poll::new()?;
    let mut events = Events::with_capacity(128); // Buffer for up to 128 events
    
    // Storage for our servers and active connections
    let mut servers = HashMap::new();
    let mut connections = HashMap::new();
    let mut next_token = 1; // Counter for generating unique tokens
    
    // Create and start all configured servers
    for config in configs {
        let addr = format!("{}:{}", config.host, config.port);
        let mut listener = TcpListener::bind(addr.parse().unwrap())?;
        let token = Token(next_token); // Each server gets a unique token
        next_token += 1;
        
        // Register server socket with event polling system
        poll.registry().register(&mut listener, token, Interest::READABLE)?;
        
        println!("Server '{}' listening on {}", config.server_name, addr);
        
        // Store server instance for later reference
        servers.insert(token, ServerInstance {
            listener,
            config,
            token,
        });
    }
    
    // Main event loop - the heart of the server
    loop {
        // Wait for events (new connections, data to read, ready to write)
        poll.poll(&mut events, None)?;
        
        // Process each event that occurred
        for event in events.iter() {
            let token = event.token();
            
            if servers.contains_key(&token) {
                // This is a server socket event - new connection incoming
                if let Some(server) = servers.get_mut(&token) {
                    match server.listener.accept() {
                        Ok((mut stream, addr)) => {
                            println!("New connection from {} on server '{}'", 
                                addr, server.config.server_name);
                            
                            // Give this connection a unique token
                            let conn_token = Token(next_token);
                            next_token += 1;
                            
                            // Register connection for read events
                            poll.registry().register(
                                &mut stream,
                                conn_token,
                                Interest::READABLE,
                            )?;
                            
                            // Store connection info
                            connections.insert(conn_token, Connection {
                                stream,
                                server_token: token,        // Remember which server this belongs to
                                request_buffer: Vec::new(), // Buffer for incoming data
                                response_buffer: Vec::new(),// Buffer for outgoing data
                                bytes_written: 0,           // Track how much we've sent
                                state: ConnectionState::Reading, // Start in reading state
                            });
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                            // No more connections waiting - this is normal
                        }
                        Err(e) => {
                            eprintln!("Error accepting connection: {}", e);
                        }
                    }
                }
            } else {
                // This is a client connection event - handle data
                handle_client_event(&mut poll, &mut connections, &servers, token, &event)?;
            }
        }
    }
}

// Handle events on client connections (reading requests, writing responses)
fn handle_client_event(
    poll: &mut Poll,
    connections: &mut HashMap<Token, Connection>,
    servers: &HashMap<Token, ServerInstance>,
    token: Token,
    event: &mio::event::Event,
) -> std::io::Result<()> {
    if let Some(connection) = connections.get_mut(&token) {
        match connection.state {
            ConnectionState::Reading => {
                // We're in reading mode - try to read more data from client
                if event.is_readable() {
                    let mut buffer = [0; 4096]; // 4KB read buffer
                    match connection.stream.read(&mut buffer) {
                        Ok(0) => {
                            // Client closed connection
                            connections.remove(&token);
                            return Ok(());
                        }
                        Ok(n) => {
                            // Got some data - add it to our buffer
                            connection.request_buffer.extend_from_slice(&buffer[..n]);
                            
                            // Try to parse what we have so far
                            if let Some(request) = HttpRequest::parse(&connection.request_buffer) {
                                if request.body_complete {
                                    // We have a complete request! Time to generate response
                                    let server = servers.get(&connection.server_token).unwrap();
                                    
                                    // Generate HTTP response
                                    let response = handle_request(&request, &server.config);
                                    connection.response_buffer = response.into_bytes();
                                    connection.bytes_written = 0;
                                    connection.state = ConnectionState::Writing;
                                    
                                    // Switch to waiting for write-ready events
                                    poll.registry().reregister(
                                        &mut connection.stream,
                                        token,
                                        Interest::WRITABLE,
                                    )?;
                                }
                                // If body not complete, keep reading in next loop iteration
                            }
                            // If request not parseable yet, keep reading more data
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                            // No data available right now - normal for non-blocking I/O
                        }
                        Err(_) => {
                            // Some other error - close connection
                            connections.remove(&token);
                        }
                    }
                }
            }
            ConnectionState::Writing => {
                // We're in writing mode - try to send more of our response
                if event.is_writable() {
                    // Get the remaining data to send
                    let bytes_to_write = &connection.response_buffer[connection.bytes_written..];
                    match connection.stream.write(bytes_to_write) {
                        Ok(n) => {
                            // Successfully sent n bytes
                            connection.bytes_written += n;
                            if connection.bytes_written >= connection.response_buffer.len() {
                                // Response complete - close connection (HTTP/1.0 style)
                                connections.remove(&token);
                            }
                            // If not complete, we'll continue writing in next iteration
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                            // Can't write more right now - normal for non-blocking I/O
                        }
                        Err(_) => {
                            // Write error - close connection
                            connections.remove(&token);
                        }
                    }
                }
            }
        }
    }
    Ok(())
}