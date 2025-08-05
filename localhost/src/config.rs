#[derive(Debug, Clone)]
pub struct ServerConfig {
    pub host: String,
    pub port: u16,
    pub server_name: String,
    pub root: String,
    pub client_max_body_size: usize,
    pub routes: Vec<RouteConfig>,
}

#[derive(Debug, Clone)]
pub struct RouteConfig {
    pub path: String,
    pub methods: Vec<String>,
    pub root: Option<String>,
    pub index: Option<String>,
}

impl ServerConfig {
    pub fn find_matching_route(&self, path: &str, method: &str) -> Option<&RouteConfig> {
        self.routes.iter().find(|route| {
            path.starts_with(&route.path) && route.methods.contains(&method.to_string())
        })
    }
}

pub fn load_config() -> Vec<ServerConfig> {
    vec![
        ServerConfig {
            host: "127.0.0.1".to_string(),
            port: 8080,
            server_name: "localhost".to_string(),
            root: "./www".to_string(),
            client_max_body_size: 1048576,
            routes: vec![
                RouteConfig {
                    path: "/".to_string(),
                    methods: vec!["GET".to_string(), "POST".to_string(), "DELETE".to_string()],
                    root: Some("./www".to_string()),
                    index: Some("index.html".to_string()),
                },
                RouteConfig {
                    path: "/upload".to_string(),
                    methods: vec!["POST".to_string()],
                    root: Some("./uploads".to_string()),
                    index: None,
                },
                RouteConfig {
                    path: "/api".to_string(),
                    methods: vec!["GET".to_string(), "POST".to_string(), "DELETE".to_string()],
                    root: None,
                    index: None,
                },
            ],
        },
        ServerConfig {
            host: "127.0.0.1".to_string(),
            port: 8081,
            server_name: "test.local".to_string(),
            root: "./www2".to_string(),
            client_max_body_size: 2097152,
            routes: vec![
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