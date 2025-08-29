use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::Path;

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
    #[serde(default = "default_client_max_body_size")]
    pub client_max_body_size: usize,
    #[serde(default)]
    pub timeout: TimeOutConfig,
    // Virtual hosts configuration - each hostname has its own configuration
    pub virtual_hosts: HashMap<String, VirtualHostConfig>,
    // Default virtual host (used when Host header doesn't match any virtual host)
    #[serde(default)]
    pub default_virtual_host: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VirtualHostConfig {
    pub server_name: String,
    pub root: String,
    #[serde(default)]
    pub route: Vec<RouteConfig>,
    #[serde(default)]
    pub redirects: Vec<RedirectConfig>,
    #[serde(default)]
    pub error_pages: Option<ErrorPagesConfig>, // Override global error pages if needed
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
    pub custom_pages: HashMap<u16, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TimeOutConfig {
    #[serde(default = "default_read_timeout")]
    pub read_timeout_secs: u64,
    #[serde(default = "default_write_timeout")]
    pub write_timeout_secs: u64,
    #[serde(default = "default_keepalive_timeout")]
    pub keepalive_timeout_secs: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RedirectConfig {
    pub from: String,
    pub to: String,
    #[serde(default = "default_redirect_type")]
    pub redirect_type: u16,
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
    false
}

fn default_error_template() -> String {
    "./pages/error.html".to_string()
}

fn default_read_timeout() -> u64 {
    30
}

fn default_write_timeout() -> u64 {
    30
}

fn default_keepalive_timeout() -> u64 {
    60
}

fn default_redirect_type() -> u16 {
    301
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
    // Get virtual host configuration based on the Host header
    pub fn get_virtual_host(&self, host_header: Option<&str>) -> Option<&VirtualHostConfig> {
        if let Some(host) = host_header {
            // Extract hostname from Host header (remove port if present)
            let hostname = host.split(':').next().unwrap_or(host);
            
            // Try to find exact match first
            if let Some(vhost) = self.virtual_hosts.get(hostname) {
                return Some(vhost);
            }
            
            // Try wildcard matching (e.g., *.example.com)
            for (vhost_name, vhost_config) in &self.virtual_hosts {
                if vhost_name.starts_with("*.") {
                    let pattern = &vhost_name[2..]; // Remove "*."
                    if hostname.ends_with(pattern) {
                        return Some(vhost_config);
                    }
                }
            }
        }
        
        // Fall back to default virtual host if specified
        if let Some(default_name) = &self.default_virtual_host {
            return self.virtual_hosts.get(default_name);
        }
        
        // Return first virtual host as last resort
        self.virtual_hosts.values().next()
    }

    // Find matching route for a specific virtual host
    pub fn find_matching_route(&self, host_header: Option<&str>, path: &str, method: &str) -> Option<&RouteConfig> {
        let vhost = self.get_virtual_host(host_header)?;
        
        // Sort routes by path length (longest first) to match most specific routes first
        let mut routes: Vec<&RouteConfig> = vhost.route.iter().collect();
        routes.sort_by(|a, b| b.path.len().cmp(&a.path.len()));

        routes
            .iter()
            .find(|route| {
                path.starts_with(&route.path) && route.methods.contains(&method.to_string())
            })
            .copied()
    }

    // Find redirect for a specific virtual host
    pub fn find_redirect(&self, host_header: Option<&str>, path: &str, method: &str) -> Option<&RedirectConfig> {
        let vhost = self.get_virtual_host(host_header)?;
        
        vhost.redirects.iter().find(|redirect| {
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

    // Get document root for a specific virtual host
    pub fn get_document_root(&self, host_header: Option<&str>) -> Option<&str> {
        self.get_virtual_host(host_header).map(|vhost| vhost.root.as_str())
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

        // Validate virtual hosts
        if self.virtual_hosts.is_empty() {
            return Err(ConfigError::NoVirtualHosts);
        }

        // Validate client_max_body_size
        if self.client_max_body_size == 0 {
            return Err(ConfigError::InvalidMaxBodySize(self.client_max_body_size));
        }

        // Validate each virtual host
        for (hostname, vhost) in &self.virtual_hosts {
            vhost.validate(hostname)?;
        }

        // Validate default virtual host exists if specified
        if let Some(default_vhost) = &self.default_virtual_host {
            if !self.virtual_hosts.contains_key(default_vhost) {
                return Err(ConfigError::DefaultVirtualHostNotFound(default_vhost.clone()));
            }
        }

        Ok(())
    }
}

impl VirtualHostConfig {
    pub fn validate(&self, hostname: &str) -> Result<(), ConfigError> {
        // Validate server name
        if self.server_name.is_empty() {
            return Err(ConfigError::InvalidServerName);
        }

        // Validate root directory exists
        if !Path::new(&self.root).exists() {
            return Err(ConfigError::RootDirectoryNotFound(self.root.clone()));
        }

        // Validate routes
        for route in &self.route {
            route.validate()?;
        }

        // Validate redirects
        for redirect in &self.redirects {
            redirect.validate()?;
        }

        // Check for redirect loops within this virtual host
        self.validate_redirect_loops()?;

        Ok(())
    }

    fn validate_redirect_loops(&self) -> Result<(), ConfigError> {
        for redirect in &self.redirects {
            if self.detect_redirect_loop(
                &redirect.from,
                &mut std::collections::HashSet::new(),
                10,
            )? {
                return Err(ConfigError::RedirectLoop(redirect.from.clone()));
            }
        }
        Ok(())
    }

    fn detect_redirect_loop(
        &self,
        path: &str,
        visited: &mut std::collections::HashSet<String>,
        max_depth: usize,
    ) -> Result<bool, ConfigError> {
        if visited.len() > max_depth {
            return Ok(true);
        }

        if visited.contains(path) {
            return Ok(true);
        }

        visited.insert(path.to_string());

        // Find redirect for this path within this virtual host
        if let Some(redirect) = self.redirects.iter().find(|r| {
            if r.from.ends_with('*') {
                let prefix = &r.from[..r.from.len() - 1];
                path.starts_with(prefix)
            } else {
                path == r.from
            }
        }) {
            return self.detect_redirect_loop(&redirect.to, visited, max_depth);
        }

        Ok(false)
    }
}

impl RouteConfig {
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
            return Err(ConfigError::InvalidCgiConfig(
                "CGI extension specified without interpreter".to_string(),
            ));
        }
        if let (None, Some(_)) = (&self.cgi_extension, &self.cgi_interpreter) {
            return Err(ConfigError::InvalidCgiConfig(
                "CGI interpreter specified without extension".to_string(),
            ));
        }

        Ok(())
    }
}

impl RedirectConfig {
    pub fn validate(&self) -> Result<(), ConfigError> {
        if self.from.is_empty() {
            return Err(ConfigError::InvalidRedirectPath(
                "from path cannot be empty".to_string(),
            ));
        }

        if self.to.is_empty() {
            return Err(ConfigError::InvalidRedirectPath(
                "to path cannot be empty".to_string(),
            ));
        }

        if !self.from.starts_with('/') {
            return Err(ConfigError::InvalidRedirectPath(format!(
                "from path must start with '/': {}",
                self.from
            )));
        }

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

    #[error("No virtual hosts configured")]
    NoVirtualHosts,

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

    #[error("Default virtual host not found: {0}")]
    DefaultVirtualHostNotFound(String),

    #[error("Invalid CGI configuration: {0}")]
    InvalidCgiConfig(String),
}

impl Config {
    pub fn from_file(path: &str) -> Result<Self, ConfigError> {
        if !Path::new(path).exists() {
            return Err(ConfigError::ConfigFileNotFound(path.to_string()));
        }

        let contents = fs::read_to_string(path)?;
        let config: Config = toml::from_str(&contents)?;
        config.validate()?;
        Ok(config)
    }

    pub fn validate(&self) -> Result<(), ConfigError> {
        if self.server.is_empty() {
            return Err(ConfigError::NoServers);
        }

        // Check for duplicate server configurations (same host:port)
        let mut seen_servers = std::collections::HashSet::new();
        for server in &self.server {
            let server_key = format!("{}:{}", server.host, server.port);
            if !seen_servers.insert(server_key.clone()) {
                return Err(ConfigError::DuplicateServer(
                    server.host.clone(),
                    server.port,
                ));
            }
        }

        // Validate each server
        for server in &self.server {
            server.validate()?;
        }

        Ok(())
    }

    pub fn default() -> Self {
        let mut virtual_hosts = HashMap::new();
        
        // Add localhost virtual host
        virtual_hosts.insert("localhost".to_string(), VirtualHostConfig {
            server_name: "localhost".to_string(),
            root: "./pages".to_string(),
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
                    methods: vec!["POST".to_string(), "DELETE".to_string()],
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
                    path: "/www".to_string(),
                    methods: vec!["GET".to_string()],
                    root: Some("./www".to_string()),
                    index: None,
                    directory_listing: true,
                    cgi_extension: None,
                    cgi_interpreter: None,
                },
            ],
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
            error_pages: None,
        });
        
        // Add foo.local virtual host
        virtual_hosts.insert("foo.local".to_string(), VirtualHostConfig {
            server_name: "foo.local".to_string(),
            root: "./pages".to_string(),
            route: vec![RouteConfig {
                path: "/".to_string(),
                methods: vec!["GET".to_string()],
                root: Some("./pages".to_string()),
                index: Some("index.html".to_string()),
                directory_listing: true,
                cgi_extension: None,
                cgi_interpreter: None,
            }],
            redirects: vec![],
            error_pages: None,
        });
        
        // Add test.local virtual host
        virtual_hosts.insert("test.local".to_string(), VirtualHostConfig {
            server_name: "test.local".to_string(),
            root: "./pages".to_string(),
            route: vec![RouteConfig {
                path: "/".to_string(),
                methods: vec!["GET".to_string()],
                root: Some("./pages".to_string()),
                index: Some("index.html".to_string()),
                directory_listing: true,
                cgi_extension: None,
                cgi_interpreter: None,
            }],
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
            error_pages: None,
        });

        Config {
            server: vec![ServerConfig {
                host: "127.0.0.1".to_string(),
                port: 8080,
                client_max_body_size: 1_048_576,
                timeout: TimeOutConfig::default(),
                virtual_hosts,
                default_virtual_host: Some("localhost".to_string()),
            }],
            error_pages: ErrorPagesConfig::default(),
        }
    }

    pub fn save_to_file(&self, path: &str) -> Result<(), ConfigError> {
        let toml_string =
            toml::to_string_pretty(self).map_err(|e| ConfigError::TomlSerError(e.to_string()))?;
        fs::write(path, toml_string)?;
        Ok(())
    }
}