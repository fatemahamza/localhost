# Localhost — HTTP/1.1 Server in Rust

A single-threaded, non-blocking HTTP/1.1 web server written from scratch in Rust, built to serve static sites, handle uploads and run CGI scripts. Behaviour is compared against NGINX as the reference.

## Features

- **Event-driven I/O** — one process, one thread; every read and write goes through a single poll loop (`mio`), all sockets non-blocking
- **HTTP/1.1** — `GET`, `POST`, `DELETE`, keep-alive, chunked and unchunked request bodies, correct status codes
- **Multiple servers and ports** — virtual hosts by `server_name`, with a default host per `host:port`
- **Routing** — per-route allowed methods, root directory, index file, directory listing on/off, 301/302 redirects
- **File uploads** with a configurable client body size limit
- **CGI** — runs `.py` scripts by extension (forked process, `PATH_INFO` support)
- **Cookies and sessions**
- **Timeouts** for read, write and keep-alive, so slow clients can't hang the server
- **Error pages** for 400, 403, 404, 405, 413 and 500, with custom templates

## Getting started

Requires Rust (edition 2024).

```bash
cd localhost
cargo run                       # uses config.toml
cargo run custom.toml           # custom config
cargo run -- --validate-config  # check a config file
cargo run -- --generate-config  # write a default config.toml
```

Then open http://127.0.0.1:8080.

## Configuration

Servers, routes, redirects and error pages are defined in `config.toml`:

```toml
[[server]]
host = "127.0.0.1"
port = 8080
client_max_body_size = 1048576

[[server.virtual_hosts.localhost.route]]
path = "/cgi-bin"
methods = ["GET", "POST"]
root = "./cgi-bin"
cgi_extension = "py"
cgi_interpreter = "python3"
```

## Testing

| Script | What it checks |
|---|---|
| `siege_test.sh` | Stress test with `siege -b`; target availability ≥ 99.5% |
| `error_test.sh` | All required error codes (400, 403, 404, 405, 413, 500) |
| `port_test.sh` | Multiple ports, duplicate port detection, virtual hosts |

## Project structure

```
localhost/src/
├── main.rs          # entry point, CLI, event loop
├── config.rs        # config parsing and validation
├── connection.rs    # connection pool, timeouts
├── http.rs          # request/response types
├── chunked.rs       # chunked transfer decoding
├── handlers.rs      # GET/POST/DELETE, uploads, redirects
├── cgi.rs           # CGI execution
├── session.rs       # cookies and sessions
├── directory.rs     # directory listing
└── error_pages.rs   # default and custom error pages
```

## Team

Built at [Reboot01](https://reboot01.com) by **Fatema Hamza** and **Haneen Budalama**.
