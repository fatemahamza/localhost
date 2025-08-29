use std::fs;
use std::collections::HashMap;
use crate::config::{ErrorPagesConfig, ServerConfig, VirtualHostConfig};

pub struct ErrorPageManager {
    template: String,
    custom_pages: HashMap<u16, String>,
}

impl ErrorPageManager {
    pub fn new(config: &ErrorPagesConfig) -> Result<Self, std::io::Error> {
        // Always require the template file to exist
        let template = fs::read_to_string(&config.template_path)?;
        let mut custom_pages = HashMap::new();
        
        for (code, path) in &config.custom_pages {
            if std::path::Path::new(path).exists() {
                let content = fs::read_to_string(path)?;
                custom_pages.insert(*code, content);
            }
        }
        
        Ok(ErrorPageManager {
            template,
            custom_pages,
        })
    }

    pub fn generate_error_page(
        &self,
        code: u16,
        message: &str,
        server_config: &ServerConfig,
        virtual_host: &VirtualHostConfig
    ) -> String {
        // Check if virtual host has custom error pages first, then fall back to global
        let content = if let Some(vhost_error_config) = &virtual_host.error_pages {
            // Try virtual host specific custom page first
            if let Some(custom_content) = vhost_error_config.custom_pages.get(&code) {
                // Load the custom page content if it exists
                if std::path::Path::new(custom_content).exists() {
                    fs::read_to_string(custom_content).unwrap_or_else(|_| self.template.clone())
                } else {
                    self.template.clone()
                }
            } else {
                // Try virtual host template
                if std::path::Path::new(&vhost_error_config.template_path).exists() {
                    fs::read_to_string(&vhost_error_config.template_path).unwrap_or_else(|_| self.template.clone())
                } else {
                    self.template.clone()
                }
            }
        } else {
            // Fall back to global error pages
            self.custom_pages.get(&code).unwrap_or(&self.template).clone()
        };
        
        let description = self.get_error_description(code);
        let timestamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        
        content
            .replace("{{ERROR_CODE}}", &code.to_string())
            .replace("{{ERROR_MESSAGE}}", message)
            .replace("{{ERROR_DESCRIPTION}}", &description)
            .replace("{{SERVER_NAME}}", &virtual_host.server_name)  // Use virtual host server name
            .replace("{{SERVER_PORT}}", &server_config.port.to_string())  // Add server port
            .replace("{{TIMESTAMP}}", &format!("{}", timestamp))
    }

    pub fn error_response(
        &self,
        code: u16,
        message: &str,
        server_config: &ServerConfig,
        virtual_host: &VirtualHostConfig
    ) -> Vec<u8> {
        let error_page = self.generate_error_page(code, message, server_config, virtual_host);
        let response = format!(
            "HTTP/1.1 {} {}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nServer: {}\r\nConnection: close\r\n\r\n{}",
            code, message, error_page.len(), virtual_host.server_name, error_page
        );
        response.into_bytes()
    }

    // Convenience method for when you only have server config (uses first virtual host)
    pub fn error_response_fallback(
        &self,
        code: u16,
        message: &str,
        server_config: &ServerConfig
    ) -> Vec<u8> {
        // Use the first virtual host as fallback
        if let Some(virtual_host) = server_config.virtual_hosts.values().next() {
            self.error_response(code, message, server_config, virtual_host)
        } else {
            // Emergency fallback if no virtual hosts exist (shouldn't happen with proper validation)
            let error_page = format!(
                "<!DOCTYPE html><html><head><title>Error {}</title></head><body><h1>Error {}</h1><p>{}</p></body></html>",
                code, code, message
            );
            let response = format!(
                "HTTP/1.1 {} {}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nServer: RustHTTPServer\r\nConnection: close\r\n\r\n{}",
                code, message, error_page.len(), error_page
            );
            response.into_bytes()
        }
    }

    fn get_error_description(&self, code: u16) -> String {
        match code {
            400 => "The request could not be understood due to invalid syntax.",
            401 => "Authentication is required to access this resource.",
            403 => "You don't have permission to access this resource.",
            404 => "The requested page could not be found on this server.",
            405 => "The request method is not allowed for this resource.",
            408 => "The server timed out waiting for the request.",
            409 => "The request conflicts with the current state of the resource.",
            410 => "The requested resource is no longer available.",
            413 => "The request is too large for the server to process.",
            414 => "The request URI is too long.",
            415 => "The request media type is not supported.",
            429 => "Too many requests have been made in a short period of time.",
            500 => "The server encountered an internal error.",
            501 => "The server does not support the requested functionality.",
            502 => "The server received an invalid response from an upstream server.",
            503 => "The server is temporarily unavailable.",
            504 => "The server timed out waiting for an upstream server.",
            _ => "An error occurred while processing your request.",
        }.to_string()
    }
}