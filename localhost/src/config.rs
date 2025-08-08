use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;
use std::io;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    pub server: Vec<ServerConfig>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerConfig {
    pub host: String,
    pub port: u16,
    pub server_name: String,
    pub root: String,
    #[serde(default = "default_client_max_body_size")]
    pub client_max_body_size: usize,
    #[serde(default)]
    pub route: Vec<RouteConfig>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RouteConfig {
    pub path: String,
    pub methods: Vec<String>,
    #[serde(default)]
    pub root: Option<String>,
    #[serde(default)]
    pub index: Option<String>,
    #[serde(default = "default_directory_listing")]
    pub directory_listing: bool,
}

// Default values for optional fields
fn default_client_max_body_size() -> usize {
    1_048_576 // 1MB default
}

fn default_directory_listing() -> bool {
    false // Directory listing disabled by default for security
}

impl Default for RouteConfig {
    fn default() -> Self {
        Self {
            path: "/".to_string(),
            methods: vec!["GET".to_string()],
            root: None,
            index: None,
            directory_listing: false,
        }
    }
}

impl ServerConfig {
    pub fn find_matching_route(&self, path: &str, method: &str) -> Option<&RouteConfig> {
        self.route.iter().find(|route| {
            path.starts_with(&route.path) && route.methods.contains(&method.to_string())
        })
    }

    // Validate server configuration
    pub fn validate(&self) -> Result<(), ConfigError> {
        // Validate port range
        if self.port == 0 {
            return Err(ConfigError::InvalidPort(self.port));
        }

        // Validate host format (basic check)
        if self.host.is_empty() {
            return Err(ConfigError::InvalidHost(self.host.clone()));
        }

        // Validate server name
        if self.server_name.is_empty() {
            return Err(ConfigError::InvalidServerName);
        }

        // Validate root directory exists
        if !Path::new(&self.root).exists() {
            return Err(ConfigError::RootDirectoryNotFound(self.root.clone()));
        }

        // Validate client_max_body_size
        if self.client_max_body_size == 0 {
            return Err(ConfigError::InvalidMaxBodySize(self.client_max_body_size));
        }

        // Validate routes
        for route in &self.route {
            route.validate()?;
        }

        Ok(())
    }
}

impl RouteConfig {
    // Validate route configuration
    pub fn validate(&self) -> Result<(), ConfigError> {
        // Validate path
        if self.path.is_empty() {
            return Err(ConfigError::InvalidRoutePath(self.path.clone()));
        }

        if !self.path.starts_with('/') {
            return Err(ConfigError::InvalidRoutePath(self.path.clone()));
        }

        // Validate methods
        if self.methods.is_empty() {
            return Err(ConfigError::NoMethodsSpecified(self.path.clone()));
        }

        for method in &self.methods {
            match method.as_str() {
                "GET" | "POST" | "DELETE" | "PUT" | "HEAD" | "OPTIONS" | "PATCH" => {}
                _ => return Err(ConfigError::UnsupportedMethod(method.clone())),
            }
        }

        // Validate root directory if specified
        if let Some(root) = &self.root {
            if !Path::new(root).exists() {
                return Err(ConfigError::RouteRootNotFound(root.clone()));
            }
        }

        Ok(())
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("IO error reading config file: {0}")]
    IoError(#[from] io::Error),
    
    #[error("TOML parsing error: {0}")]
    TomlError(#[from] toml::de::Error),
    
    #[error("TOML serialization error: {0}")]
    TomlSerError(String),
    
    #[error("Invalid port number: {0}")]
    InvalidPort(u16),
    
    #[error("Invalid host: {0}")]
    InvalidHost(String),
    
    #[error("Invalid server name - cannot be empty")]
    InvalidServerName,
    
    #[error("Root directory not found: {0}")]
    RootDirectoryNotFound(String),
    
    #[error("Invalid max body size: {0}")]
    InvalidMaxBodySize(usize),
    
    #[error("Invalid route path: {0}")]
    InvalidRoutePath(String),
    
    #[error("No methods specified for route: {0}")]
    NoMethodsSpecified(String),
    
    #[error("Unsupported HTTP method: {0}")]
    UnsupportedMethod(String),
    
    #[error("Route root directory not found: {0}")]
    RouteRootNotFound(String),
    
    #[error("No servers configured")]
    NoServers,
    
    #[error("Duplicate server configuration: {0}:{1}")]
    DuplicateServer(String, u16),
    
    #[error("Config file not found: {0}")]
    ConfigFileNotFound(String),
}

impl Config {
    // Load configuration from TOML file
    pub fn from_file(path: &str) -> Result<Self, ConfigError> {
        // Check if file exists
        if !Path::new(path).exists() {
            return Err(ConfigError::ConfigFileNotFound(path.to_string()));
        }

        // Read file contents
        let contents = fs::read_to_string(path)?;
        
        // Parse TOML
        let config: Config = toml::from_str(&contents)?;
        
        // Validate configuration
        config.validate()?;
        
        Ok(config)
    }

    // Validate entire configuration
    pub fn validate(&self) -> Result<(), ConfigError> {
        if self.server.is_empty() {
            return Err(ConfigError::NoServers);
        }

        // Check for duplicate server configurations (same host:port)
        let mut seen_servers = std::collections::HashSet::new();
        for server in &self.server {
            let server_key = format!("{}:{}", server.host, server.port);
            if !seen_servers.insert(server_key.clone()) {
                return Err(ConfigError::DuplicateServer(server.host.clone(), server.port));
            }
        }

        // Validate each server
        for server in &self.server {
            server.validate()?;
        }

        Ok(())
    }

    // Create default configuration for testing/examples
    pub fn default() -> Self {
        Config {
            server: vec![
                ServerConfig {
                    host: "127.0.0.1".to_string(),
                    port: 8080,
                    server_name: "localhost".to_string(),
                    root: "./www".to_string(),
                    client_max_body_size: 1_048_576,
                    route: vec![
                        RouteConfig {
                            path: "/".to_string(),
                            methods: vec!["GET".to_string(), "POST".to_string(), "DELETE".to_string()],
                            root: Some("./www".to_string()),
                            index: Some("index.html".to_string()),
                            directory_listing: true,
                        },
                        RouteConfig {
                            path: "/upload".to_string(),
                            methods: vec!["POST".to_string()],
                            root: Some("./uploads".to_string()),
                            index: None,
                            directory_listing: true,
                        },
                        RouteConfig {
                            path: "/api".to_string(),
                            methods: vec!["GET".to_string(), "POST".to_string(), "DELETE".to_string()],
                            root: None,
                            index: None,
                            directory_listing: false,
                        },
                    ],
                },
                ServerConfig {
                    host: "127.0.0.1".to_string(),
                    port: 8081,
                    server_name: "test.local".to_string(),
                    root: "./www2".to_string(),
                    client_max_body_size: 2_097_152,
                    route: vec![
                        RouteConfig {
                            path: "/".to_string(),
                            methods: vec!["GET".to_string()],
                            root: Some("./www2".to_string()),
                            index: Some("index.html".to_string()),
                            directory_listing: true,
                        },
                    ],
                },
            ],
        }
    }

    // Save configuration to file (useful for generating config files)
    pub fn save_to_file(&self, path: &str) -> Result<(), ConfigError> {
        let toml_string = toml::to_string_pretty(self)
            .map_err(|e| ConfigError::TomlSerError(e.to_string()))?;
        fs::write(path, toml_string)?;
        Ok(())
    }
}

// Legacy function to maintain compatibility - now loads from config file
// pub fn load_config() -> Result<Vec<ServerConfig>, ConfigError> {
//     let config = Config::from_file("config.toml")?;
//     Ok(config.server)
// }

// Function to load config with fallback to default
pub fn load_config_with_fallback(config_path: &str) -> Vec<ServerConfig> {
    match Config::from_file(config_path) {
        Ok(config) => {
            println!("✓ Loaded configuration from {}", config_path);
            config.server
        }
        Err(ConfigError::ConfigFileNotFound(_)) => {
            eprintln!("⚠ Config file '{}' not found, using default configuration", config_path);
            eprintln!("💡 Generate a config file with: cargo run -- --generate-config");
            Config::default().server
        }
        Err(e) => {
            eprintln!("❌ Error loading config file '{}': {}", config_path, e);
            eprintln!("💡 Using default configuration as fallback");
            Config::default().server
        }
    }
}