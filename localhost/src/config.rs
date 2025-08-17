use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;
use std::io;
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    pub server: Vec<ServerConfig>,
    #[serde(default)]
    pub error_pages: ErrorPagesConfig,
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
    #[serde(default)]
    pub timeout: TimeOutConfig,
    #[serde(default)]
    pub redirects: Vec<RedirectConfig>,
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
    #[serde(default)]
    pub cgi_extension: Option<String>,
    #[serde(default)]
    pub cgi_interpreter: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ErrorPagesConfig {
    #[serde(default = "default_error_template")]
    pub template_path: String,
    #[serde(default)]
    pub custom_pages: HashMap<u16, String>, // status code to custom page mapping
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TimeOutConfig {
    #[serde(default = "default_read_timeout")]
    pub read_timeout_secs: u64, // in seconds
    #[serde(default = "default_write_timeout")]
    pub write_timeout_secs: u64, // in seconds
    #[serde(default = "default_keepalive_timeout")]
    pub keepalive_timeout_secs: u64, // in seconds
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RedirectConfig {
    pub from: String,
    pub to: String,
    #[serde(default = "default_redirect_type")]
    pub redirect_type: u16, // 301 or 302
    #[serde(default)]
    pub conditions: Option<RedirectConditions>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RedirectConditions {
    #[serde(default)]
    pub methods: Option<Vec<String>>,
    #[serde(default)]
    pub headers: Option<HashMap<String, String>>,
}

// Default values for optional fields
fn default_client_max_body_size() -> usize {
    1_048_576 // 1MB default
}

fn default_directory_listing() -> bool {
    false // Directory listing disabled by default for security
}

fn default_error_template() -> String {
    "./pages/error.html".to_string() // Default error template
}

fn default_read_timeout() -> u64 {
    30 // 30 seconds
}

fn default_write_timeout() -> u64 {
    30 // 30 seconds
}

fn default_keepalive_timeout() -> u64 {
    60 // 60 seconds
}

fn default_redirect_type() -> u16 {
    301 // Default to permanent redirect
}

impl Default for RouteConfig {
    fn default() -> Self {
        Self {
            path: "/".to_string(),
            methods: vec!["GET".to_string()],
            root: None,
            index: None,
            directory_listing: false,
            cgi_extension: None,
            cgi_interpreter: None,
        }
    }
}

impl Default for ErrorPagesConfig {
    fn default() -> Self {
        Self {
            template_path: default_error_template(),
            custom_pages: HashMap::new(),
        }
    }
}

impl Default for TimeOutConfig {
    fn default() -> Self {
        Self {
            read_timeout_secs: default_read_timeout(),
            write_timeout_secs: default_write_timeout(),
            keepalive_timeout_secs: default_keepalive_timeout(),
        }
    }
}

impl ServerConfig {
    pub fn find_matching_route(&self, path: &str, method: &str) -> Option<&RouteConfig> {
        // Sort routes by path length (longest first) to match most specific routes first
        let mut routes: Vec<&RouteConfig> = self.route.iter().collect();
        routes.sort_by(|a, b| b.path.len().cmp(&a.path.len()));
        
        routes.iter().find(|route| {
            path.starts_with(&route.path) && route.methods.contains(&method.to_string())
        }).copied()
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

        // Validate redirects
        for redirect in &self.redirects {
            redirect.validate()?;
        }

        // Check for redirect loops
        self.validate_redirect_loops()?;

        Ok(())
    }

    fn validate_redirect_loops(&self) -> Result<(), ConfigError> {
        for redirect in &self.redirects {
            if self.detect_redirect_loop(&redirect.from, &mut std::collections::HashSet::new(), 10)? {
                return Err(ConfigError::RedirectLoop(redirect.from.clone()));
            }
        }
        Ok(())
    }

    fn detect_redirect_loop(&self, path: &str, visited: &mut std::collections::HashSet<String>, max_depth: usize) -> Result<bool, ConfigError> {
        if visited.len() > max_depth {
            return Ok(true); // Assume loop if too deep
        }
        
        if visited.contains(path) {
            return Ok(true); // Loop detected
        }
        
        visited.insert(path.to_string());
        
        // Find redirect for this path
        if let Some(redirect) = self.find_redirect(path, "GET") {
            return self.detect_redirect_loop(&redirect.to, visited, max_depth);
        }
        
        Ok(false)
    }

    pub fn find_redirect(&self, path: &str, method: &str) -> Option<&RedirectConfig> {
        self.redirects.iter().find(|redirect| {
            // Check if path matches
            let path_matches = if redirect.from.ends_with('*') {
                let prefix = &redirect.from[..redirect.from.len() - 1];
                path.starts_with(prefix)
            } else {
                path == redirect.from
            };

            if !path_matches {
                return false;
            }

            // Check method conditions
            if let Some(ref conditions) = redirect.conditions {
                if let Some(ref methods) = conditions.methods {
                    if !methods.contains(&method.to_string()) {
                        return false;
                    }
                }
            }

            true
        })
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

        // Validate CGI configuration
        if let (Some(_), None) = (&self.cgi_extension, &self.cgi_interpreter) {
            return Err(ConfigError::InvalidCgiConfig("CGI extension specified without interpreter".to_string()));
        }
        if let (None, Some(_)) = (&self.cgi_extension, &self.cgi_interpreter) {
            return Err(ConfigError::InvalidCgiConfig("CGI interpreter specified without extension".to_string()));
        }

        Ok(())
    }
}

impl RedirectConfig {
    pub fn validate(&self) -> Result<(), ConfigError> {
        if self.from.is_empty() {
            return Err(ConfigError::InvalidRedirectPath("from path cannot be empty".to_string()));
        }

        if self.to.is_empty() {
            return Err(ConfigError::InvalidRedirectPath("to path cannot be empty".to_string()));
        }

        if !self.from.starts_with('/') {
            return Err(ConfigError::InvalidRedirectPath(format!("from path must start with '/': {}", self.from)));
        }

        // FIX: Change != instead of !==
        if self.redirect_type != 301 && self.redirect_type != 302 {
            return Err(ConfigError::InvalidRedirectType(self.redirect_type));
        }

        Ok(())
    }

    pub fn process_redirect_url(&self, original_path: &str) -> String {
        if self.from.ends_with('*') && self.to.contains("$1") {
            let prefix = &self.from[..self.from.len() - 1];
            if original_path.starts_with(prefix) {
                let captured = &original_path[prefix.len()..];
                return self.to.replace("$1", captured);
            }
        }
        self.to.clone()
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

    #[error("Invalid redirect path: {0}")]
    InvalidRedirectPath(String),
    
    #[error("Invalid redirect type: {0}")]
    InvalidRedirectType(u16),
    
    #[error("Redirect loop detected starting from: {0}")]
    RedirectLoop(String),

    #[error("Invalid timeout configuration: {0}")]
    InvalidTimeout(String),

    #[error("Invalid CGI configuration: {0}")]
    InvalidCgiConfig(String),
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
                    root: "./pages".to_string(),
                    client_max_body_size: 1_048_576,
                    timeout: TimeOutConfig::default(),
                    redirects: vec![
                        RedirectConfig {
                            from: "/old".to_string(),
                            to: "/new".to_string(),
                            redirect_type: 301,
                            conditions: None,
                        },
                        RedirectConfig {
                            from: "/temp/*".to_string(),
                            to: "/temporary/$1".to_string(),
                            redirect_type: 302,
                            conditions: Some(RedirectConditions {
                                methods: Some(vec!["GET".to_string()]),
                                headers: None,
                            }),
                        },
                    ],
                    route: vec![
                        RouteConfig {
                            path: "/".to_string(),
                            methods: vec!["GET".to_string(), "POST".to_string(), "DELETE".to_string()],
                            root: Some("./pages".to_string()),
                            index: Some("index.html".to_string()),
                            directory_listing: true,
                            cgi_extension: None,
                            cgi_interpreter: None,
                        },
                        RouteConfig {
                            path: "/upload".to_string(),
                            methods: vec!["POST".to_string()],
                            root: Some("./uploads".to_string()),
                            index: None,
                            directory_listing: true,
                            cgi_extension: None,
                            cgi_interpreter: None,
                        },
                        RouteConfig {
                            path: "/cgi-bin".to_string(),
                            methods: vec!["GET".to_string(), "POST".to_string()],
                            root: Some("./cgi-bin".to_string()),
                            index: None,
                            directory_listing: false,
                            cgi_extension: Some("py".to_string()),
                            cgi_interpreter: Some("python3".to_string()),
                        },
                        RouteConfig {
                            path: "/api".to_string(),
                            methods: vec!["GET".to_string(), "POST".to_string(), "DELETE".to_string()],
                            root: None,
                            index: None,
                            directory_listing: false,
                            cgi_extension: None,
                            cgi_interpreter: None,
                        },
                    ],
                },
                ServerConfig {
                    host: "127.0.0.1".to_string(),
                    port: 8081,
                    server_name: "test.local".to_string(),
                    root: "./pages".to_string(),
                    client_max_body_size: 2_097_152,
                    timeout: TimeOutConfig::default(),
                    // FIX: Add missing redirects field
                    redirects: vec![
                        RedirectConfig {
                            from: "/old".to_string(),
                            to: "/new".to_string(),
                            redirect_type: 301,
                            conditions: None,
                        },
                        RedirectConfig {
                            from: "/temp/*".to_string(),
                            to: "/temporary/$1".to_string(),
                            redirect_type: 302,
                            conditions: Some(RedirectConditions {
                                methods: Some(vec!["GET".to_string()]),
                                headers: None,
                            }),
                        },
                    ],
                    route: vec![
                        RouteConfig {
                            path: "/".to_string(),
                            methods: vec!["GET".to_string()],
                            root: Some("./pages".to_string()),
                            index: Some("index.html".to_string()),
                            directory_listing: true,
                            cgi_extension: None,
                            cgi_interpreter: None,
                        },
                    ],
                },
            ],
            error_pages: ErrorPagesConfig::default(),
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