use std::io::{Read, Write};
use std::net::TcpListener;
use std::thread;

fn main() {
    let port = std::env::var("PORT").unwrap_or_else(|_| "18080".to_string());
    let listener = TcpListener::bind(format!("127.0.0.1:{port}")).unwrap();
    for stream in listener.incoming().flatten() {
        thread::spawn(move || {
            let mut stream = stream;
            let _ = stream.set_nodelay(true);
            let mut buf = [0u8; 4096];
            loop {
                let Ok(n) = stream.read(&mut buf) else { break; };
                if n == 0 { break; }
                let req = String::from_utf8_lossy(&buf[..n]);
                let first = req.lines().next().unwrap_or("");
                let (ct, body) = if first.starts_with("GET /health") {
                    ("application/json", "{\"status\":\"ok\"}")
                } else {
                    ("text/plain", "hello")
                };
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: {ct}\r\nContent-Length: {}\r\nConnection: keep-alive\r\n\r\n{body}",
                    body.len()
                );
                if stream.write_all(resp.as_bytes()).is_err() { break; }
            }
        });
    }
}
