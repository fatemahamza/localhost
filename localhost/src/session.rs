use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};
use std::sync::Mutex;
use std::sync::OnceLock;

// Simple session data storage
#[derive(Debug, Clone)]
pub struct Session {
    // pub id: String,
    pub data: HashMap<String, String>,
    pub expires_at: u64,
}

// Basic session manager
#[derive(Debug)]
pub struct SessionManager {
    sessions: HashMap<String, Session>,
    session_timeout: u64, // seconds
}

impl SessionManager {
    pub fn new() -> Self {
        Self {
            sessions: HashMap::new(),
            session_timeout: 3600, // 1 hour
        }
    }
    
    // Generate unique session ID
    fn generate_session_id() -> String {
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        format!("sess_{}", timestamp)
    }
    
    // Create new session
    pub fn create_session(&mut self) -> String {
        let session_id = Self::generate_session_id();
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs();
        
        let session = Session {
            // id: session_id.clone(),
            data: HashMap::new(),
            expires_at: now + self.session_timeout,
        };
        
        self.sessions.insert(session_id.clone(), session);
        session_id
    }
    
    // Get session by ID
    pub fn get_session(&mut self, session_id: &str) -> Option<&mut Session> {
        self.cleanup_expired();
        
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs();
        
        // Check if session exists and is valid
        if let Some(session) = self.sessions.get(session_id) {
            if now > session.expires_at {
                // Session expired, remove it
                self.sessions.remove(session_id);
                return None;
            }
        } else {
            // Session doesn't exist
            return None;
        }
        
        // Session exists and is valid, extend it and return mutable reference
        if let Some(session) = self.sessions.get_mut(session_id) {
            session.expires_at = now + self.session_timeout;
            Some(session)
        } else {
            None
        }
    }
    
    // Clean expired sessions
    fn cleanup_expired(&mut self) {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs();
        
        self.sessions.retain(|_, session| now <= session.expires_at);
    }
}

// Basic cookie structure
pub struct Cookie {
    pub name: String,
    pub value: String,
    pub path: String,
    pub max_age: Option<u64>,
    pub http_only: bool,
}

impl Cookie {
    pub fn new(name: String, value: String) -> Self {
        Self {
            name,
            value,
            path: "/".to_string(),
            max_age: Some(3600), // 1 hour
            http_only: true,
        }
    }
    
    // Generate Set-Cookie header
    pub fn to_header(&self) -> String {
        let mut header = format!("{}={}", self.name, self.value);
        header.push_str(&format!("; Path={}", self.path));
        
        if let Some(max_age) = self.max_age {
            header.push_str(&format!("; Max-Age={}", max_age));
        }
        
        if self.http_only {
            header.push_str("; HttpOnly");
        }
        
        header
    }
}

// Parse cookies from request header
pub fn parse_cookies(cookie_header: &str) -> HashMap<String, String> {
    let mut cookies = HashMap::new();
    
    for cookie_pair in cookie_header.split(';') {
        let cookie_pair = cookie_pair.trim();
        if let Some((name, value)) = cookie_pair.split_once('=') {
            cookies.insert(name.trim().to_string(), value.trim().to_string());
        }
    }
    
    cookies
}

// Global session manager
static SESSION_MANAGER: OnceLock<Mutex<SessionManager>> = OnceLock::new();

pub fn get_session_manager() -> &'static Mutex<SessionManager> {
    SESSION_MANAGER.get_or_init(|| Mutex::new(SessionManager::new()))
}

// Helper to get session ID from cookies
pub fn get_session_id(cookies: &HashMap<String, String>) -> Option<String> {
    cookies.get("SESSID").cloned()
}