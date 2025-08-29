use crate::chunked::ChunkedEncoder;
use crate::config::{RouteConfig, ServerConfig, VirtualHostConfig};
use crate::http::HttpRequest;
use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

#[derive(Debug)]
pub enum ResponseType {
    ContentLength(Vec<u8>),             // Traditional response with known size
    Chunked(Vec<u8>),                   // Pre-formatted chunked response
}

pub struct CgiExecutor {
    pub timeout_secs: u64,
}

impl Default for CgiExecutor {
    fn default() -> Self {
        Self { timeout_secs: 30 }
    }
}

impl CgiExecutor {
    pub fn _new(timeout_secs: u64) -> Self {
        Self { timeout_secs }
    }

    // Check if file should be handled by CGI based on extension
    pub fn is_cgi_file(&self, path: &str, route: &RouteConfig) -> bool {
        if let Some(extension) = Path::new(path).extension() {
            if let Some(ext_str) = extension.to_str() {
                // Check if this route has CGI configured for this extension
                return route.cgi_extension.as_ref().map_or(false, |cgi_ext| cgi_ext == ext_str);
            }
        }
        false
    }

    // Execute CGI script and return HTTP response
    pub fn execute_cgi(
        &self,
        script_path: &str,
        request: &HttpRequest,
        server_config: &ServerConfig,
        virtual_host: &VirtualHostConfig,
        route: &RouteConfig,
    ) -> Result<ResponseType, CgiError> {
        // Security: Ensure script is within allowed directory
        let script_path_buf = PathBuf::from(script_path);
        let canonical_script = script_path_buf.canonicalize()
            .map_err(|_| CgiError::ScriptNotFound)?;

        let root_path = route.root.as_ref().unwrap_or(&virtual_host.root);
        let canonical_root = PathBuf::from(root_path).canonicalize()
            .map_err(|_| CgiError::SecurityViolation)?;

        if !canonical_script.starts_with(&canonical_root) {
            return Err(CgiError::SecurityViolation);
        }

        // Get interpreter command
        let interpreter = route.cgi_interpreter.as_ref()
            .ok_or(CgiError::NoInterpreter)?;

        // Build CGI environment
        let env_vars = self.build_cgi_environment(request, server_config, virtual_host, &canonical_script, route)?;

        // Execute script with fork (as required by project)
        let output = self.execute_with_fork(interpreter, &canonical_script, request, env_vars)?;

        // Parse and return response
        self.parse_cgi_output(&output, virtual_host)
    }

    fn execute_with_fork(
        &self,
        interpreter: &str,
        script_path: &Path,
        request: &HttpRequest,
        env_vars: HashMap<String, String>,
    ) -> Result<Vec<u8>, CgiError> {
        let mut command = Command::new(interpreter);
        command
            .arg(script_path) // File as first argument (as required)
            .envs(&env_vars)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .current_dir(script_path.parent().unwrap_or(Path::new(".")));

        let mut child = command.spawn()
            .map_err(|e| CgiError::ExecutionFailed(e.to_string()))?;

        // Send request body to stdin, ending with EOF
        if let Some(mut stdin) = child.stdin.take() {
            if !request.body.is_empty() {
                stdin.write_all(&request.body)
                    .map_err(|e| CgiError::ExecutionFailed(e.to_string()))?;
            }
            // stdin automatically closes (EOF) when dropped
        }

        // Wait with timeout
        let output = self.wait_with_timeout(child)?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(CgiError::ScriptError(stderr.to_string()));
        }

        Ok(output.stdout)
    }

    fn wait_with_timeout(&self, child: std::process::Child) -> Result<std::process::Output, CgiError> {
        use std::thread;
        use std::sync::mpsc;

        let timeout = Duration::from_secs(self.timeout_secs);
        let (sender, receiver) = mpsc::channel();

        thread::spawn(move || {
            let result = child.wait_with_output();
            let _ = sender.send(result);
        });

        match receiver.recv_timeout(timeout) {
            Ok(result) => result.map_err(|e| CgiError::ExecutionFailed(e.to_string())),
            Err(_) => Err(CgiError::Timeout),
        }
    }

    fn build_cgi_environment(
        &self,
        request: &HttpRequest,
        server_config: &ServerConfig,
        virtual_host: &VirtualHostConfig,
        script_path: &Path,
        _route: &RouteConfig,
    ) -> Result<HashMap<String, String>, CgiError> {
        let mut env = HashMap::new();

        // Required CGI/1.1 environment variables
        env.insert("REQUEST_METHOD".to_string(), request.method.clone());
        env.insert("SCRIPT_NAME".to_string(), request.path.clone());
        env.insert("REQUEST_URI".to_string(), request.path.clone());
        // Parse query string from request path
        let query_string = if let Some(query_pos) = request.path.find('?') {
            &request.path[query_pos + 1..]
        } else {
            ""
        };
        env.insert("QUERY_STRING".to_string(), query_string.to_string());
        
        // Use virtual host's server_name instead of server_config
        env.insert("SERVER_NAME".to_string(), virtual_host.server_name.clone());
        env.insert("SERVER_PORT".to_string(), server_config.port.to_string());
        env.insert("SERVER_PROTOCOL".to_string(), "HTTP/1.1".to_string());
        env.insert("GATEWAY_INTERFACE".to_string(), "CGI/1.1".to_string());

        // PATH_INFO as required by project description
        env.insert("PATH_INFO".to_string(), request.path.clone());
        env.insert("SCRIPT_FILENAME".to_string(), script_path.to_string_lossy().to_string());

        // Content headers
        if let Some(content_type) = request.headers.get("content-type") {
            env.insert("CONTENT_TYPE".to_string(), content_type.clone());
        }
        if !request.body.is_empty() {
            env.insert("CONTENT_LENGTH".to_string(), request.body.len().to_string());
        }

        // HTTP headers as environment variables
        for (key, value) in &request.headers {
            let env_key = format!("HTTP_{}", key.to_uppercase().replace("-", "_"));
            env.insert(env_key, value.clone());
        }

        // Add remote address if available (from Host header or connection)
        if let Some(host_header) = request.headers.get("host") {
            env.insert("HTTP_HOST".to_string(), host_header.clone());
        }

        Ok(env)
    }

    fn parse_cgi_output(&self, output: &[u8], virtual_host: &VirtualHostConfig) -> Result<ResponseType, CgiError> {
        // Find headers/body separator
        let mut headers_end = None;
        for i in 0..output.len().saturating_sub(3) {
            if (output[i] == b'\r' && output[i+1] == b'\n' && 
                output[i+2] == b'\r' && output[i+3] == b'\n') ||
               (output[i] == b'\n' && output[i+1] == b'\n') {
                headers_end = Some(if output[i] == b'\r' { i + 4 } else { i + 2 });
                break;
            }
        }

        let (headers_bytes, body_bytes) = if let Some(end) = headers_end {
            (&output[..end-2], &output[end..])
        } else {
            // No separator, treat as all body with default headers
            (b"Content-Type: text/html\r\n" as &[u8], output)
        };

        // Parse headers
        let headers_str = String::from_utf8_lossy(headers_bytes);
        let mut status_code = 200;
        let mut status_text = "OK";
        let mut content_type = "text/html".to_string();

        for line in headers_str.lines() {
            if line.is_empty() { continue; }
            
            if let Some(colon_pos) = line.find(':') {
                let key = line[..colon_pos].trim().to_lowercase();
                let value = line[colon_pos + 1..].trim();
                
                match key.as_str() {
                    "status" => {
                        let parts: Vec<&str> = value.splitn(2, ' ').collect();
                        if let Ok(code) = parts[0].parse::<u16>() {
                            status_code = code;
                            status_text = parts.get(1).unwrap_or(&"");
                        }
                    },
                    "content-type" => {
                        content_type = value.to_string();
                    },
                    _ => {} // Ignore other headers for minimal implementation
                }
            }
        }

        // Build response headers using virtual host's server name
        let response_header = format!(
            "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nServer: {}\r\n",
            status_code, status_text, content_type, virtual_host.server_name
        );

        // Handle chunked vs unchunked based on size (as required)
        if body_bytes.len() > 8192 {
            // Use chunked encoding for large responses
            let chunked_header = format!("{}Transfer-Encoding: chunked\r\n\r\n", response_header);
            
            // Create a buffer to build the complete chunked response
            let mut response_buffer = Vec::new();
            response_buffer.extend_from_slice(chunked_header.as_bytes());
            
            // Use ChunkedEncoder to encode the body - pass ownership of the buffer
            let mut encoder = ChunkedEncoder::new(response_buffer);
            
            // Add body in chunks
            const CHUNK_SIZE: usize = 8192;
            for chunk in body_bytes.chunks(CHUNK_SIZE) {
                encoder.write_chunk(chunk)
                    .map_err(|e| CgiError::ExecutionFailed(format!("Chunked encoding failed: {}", e)))?;
            }
            
            // Finish the chunked encoding and get the buffer back
            let final_buffer = encoder.into_inner()
                .map_err(|e| CgiError::ExecutionFailed(format!("Failed to finish chunked encoding: {}", e)))?;
            
            Ok(ResponseType::Chunked(final_buffer))
        } else {
            // Use content-length for smaller responses
            let full_header = format!("{}Content-Length: {}\r\n\r\n", response_header, body_bytes.len());
            
            let mut response_bytes = full_header.into_bytes();
            response_bytes.extend_from_slice(body_bytes);
            
            Ok(ResponseType::ContentLength(response_bytes))
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum CgiError {
    #[error("CGI script not found")]
    ScriptNotFound,
    
    #[error("Security violation")]
    SecurityViolation,
    
    #[error("No interpreter configured")]
    NoInterpreter,
    
    #[error("Execution failed: {0}")]
    ExecutionFailed(String),
    
    #[error("Script timeout")]
    Timeout,
    
    #[error("Script error: {0}")]
    ScriptError(String),
}