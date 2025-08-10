use std::fs;
use std::collections::HashMap;
use crate::config::{ErrorPagesConfig, ServerConfig};

pub struct ErrorPageManager {
    template: String,
    custom_pages: HashMap<u16, String>,
}

impl ErrorPageManager {
    pub fn new(config: &ErrorPagesConfig) -> Result<Self, std::io::Error> {
        let template = if std::path::Path::new(&config.template_path).exists() {
            fs::read_to_string(&config.template_path)?
        } else {
            Self::default_template()
        };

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
        
        // 🔧 FIX: Use the actual passed parameters, not hardcoded values
        let description = self.get_error_description(code);
        let timestamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();

        content
            .replace("{{ERROR_CODE}}", &code.to_string())  // ✅ Use actual code
            .replace("{{ERROR_MESSAGE}}", message)         // ✅ Use actual message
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
        // 🔧 FIX: Debug print to see what we're actually generating
        println!("🐛 Generating error response: {} {}", code, message);
        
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
            405 => "The request method is not allowed for this resource.",  // ✅ Add this
            408 => "The server timed out waiting for the request.",
            413 => "The request is too large for the server to process.",
            500 => "The server encountered an internal error.",
            _ => "An error occurred while processing your request.",
        }.to_string()
    }

    fn default_template() -> String {
        r#"<!DOCTYPE html>
<html lang="en">
<head>
    <meta charset="UTF-8">
    <meta name="viewport" content="width=device-width, initial-scale=1.0">
    <title>{{ERROR_CODE}}</title>
    <style>
        body {
            font-family: 'Segoe UI', Tahoma, Geneva, Verdana, sans-serif;
            max-width: 900px;
            margin: 0 auto;
            padding: 20px;
            background: linear-gradient(135deg, #0E0C0A 0%, #1a1612 100%);
            color: #e8e8e8;
            min-height: 100vh;
        }
        .error-container {
            background: linear-gradient(145deg, rgba(224, 33, 138, 0.1), rgba(224, 33, 138, 0.05));
            padding: 40px;
            border-radius: 20px;
            backdrop-filter: blur(15px);
            border: 1px solid rgba(224, 33, 138, 0.3);
            box-shadow: 0 8px 32px rgba(224, 33, 138, 0.15), inset 0 1px 0 rgba(255, 255, 255, 0.1);
            text-align: center;
        }
        .error-code {
            font-size: 6em;
            font-weight: 900;
            background: linear-gradient(135deg, #e0218a, #ff4081);
            -webkit-background-clip: text;
            -webkit-text-fill-color: transparent;
            background-clip: text;
            margin: 0;
            animation: pulse 2s ease-in-out infinite alternate;
        }
        @keyframes pulse {
            0% { filter: drop-shadow(0 0 20px rgba(224, 33, 138, 0.3)); }
            100% { filter: drop-shadow(0 0 40px rgba(224, 33, 138, 0.6)); }
        }
        .error-message {
            font-size: 2.2em;
            margin: 20px 0;
            color: #ffffff;
            font-weight: 600;
        }
        .error-description {
            font-size: 1.2em;
            color: #b8b8b8;
            margin-bottom: 30px;
            line-height: 1.6;
        }
        button {
            background: linear-gradient(135deg, #e0218a, #ff4081);
            color: white;
            border: none;
            padding: 15px 30px;
            border-radius: 30px;
            cursor: pointer;
            font-size: 16px;
            font-weight: 600;
            transition: all 0.3s ease;
        }
        button:hover {
            transform: translateY(-3px);
            box-shadow: 0 12px 30px rgba(224, 33, 138, 0.4);
        }
        .server-info {
            font-size: 0.95em;
            color: #e0218a;
            margin-top: 30px;
            padding-top: 20px;
            border-top: 2px solid rgba(224, 33, 138, 0.3);
            font-weight: 500;
        }
    </style>
</head>
<body>
    <div class="error-container">
        <h1 class="error-code">{{ERROR_CODE}}</h1>
        <h2 class="error-message">{{ERROR_MESSAGE}}</h2>
        <p class="error-description">{{ERROR_DESCRIPTION}}</p>
        
        <button onclick="history.back()">Go Back</button>
        
        <div class="server-info">
            Server: {{SERVER_NAME}} | {{TIMESTAMP}}
        </div>
    </div>
</body>
</html>"#.to_string()
    }
}