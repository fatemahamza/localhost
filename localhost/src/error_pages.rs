use std::fs;
use std::collections::HashMap;
use crate::config::{ErrorPagesConfig, ServerConfig};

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
        server_config: &ServerConfig
    ) -> String {
        let content = self.custom_pages.get(&code).unwrap_or(&self.template);
        
        let description = self.get_error_description(code);
        let timestamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();

        content
            .replace("{{ERROR_CODE}}", &code.to_string())
            .replace("{{ERROR_MESSAGE}}", message)
            .replace("{{ERROR_DESCRIPTION}}", &description)
            .replace("{{SERVER_NAME}}", &server_config.server_name)
            .replace("{{TIMESTAMP}}", &format!("{}", timestamp))
    }

    pub fn error_response(
        &self,
        code: u16,
        message: &str,
        server_config: &ServerConfig
    ) -> Vec<u8> {
        let error_page = self.generate_error_page(code, message, server_config);
        let response = format!(
            "HTTP/1.1 {} {}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            code, message, error_page.len(), error_page
        );
        response.into_bytes()
    }

    fn get_error_description(&self, code: u16) -> String {
        match code {
            400 => "The request could not be understood due to invalid syntax.",
            403 => "You don't have permission to access this resource.",
            404 => "The requested page could not be found on this server.",
            405 => "The request method is not allowed for this resource.",
            408 => "The server timed out waiting for the request.",
            413 => "The request is too large for the server to process.",
            500 => "The server encountered an internal error.",
            _ => "An error occurred while processing your request.",
        }.to_string()
    }
}