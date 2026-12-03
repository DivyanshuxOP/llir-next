use std::collections::VecDeque;
use std::env;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::Duration;

fn find_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n").map(|i| i + 4)
}

fn parse_req(hdr: &[u8]) -> (&str, &str, usize, bool, String) {
    let text = std::str::from_utf8(hdr).unwrap_or("");
    let mut lines = text.split("\r\n");
    let first = lines.next().unwrap_or("");
    let mut parts = first.split_whitespace();
    let method = parts.next().unwrap_or("");
    let path = parts.next().unwrap_or("");
    let mut cl = 0usize;
    let mut close = false;
    let mut req_id = String::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            let kt = k.trim();
            let vt = v.trim();
            if kt.eq_ignore_ascii_case("content-length") {
                cl = vt.parse().unwrap_or(0);
            } else if kt.eq_ignore_ascii_case("connection") && vt.eq_ignore_ascii_case("close") {
                close = true;
            } else if kt.eq_ignore_ascii_case("x-request-id") {
                req_id = vt.to_string();
            }
        }
    }
    (method, path, cl, close, req_id)
}

fn json_escape(s: &str, out: &mut String) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                use std::fmt::Write as _;
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

fn build_json() -> String {
    let items = ["alpha", "beta", "gamma"];
    let mut out = String::with_capacity(64);
    out.push_str("{\"ok\":1,\"n\":42,\"items\":[");
    for (i, it) in items.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        json_escape(it, &mut out);
    }
    out.push_str("]}");
    out
}

fn serve(mut stream: TcpStream) {
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let mut buf = Vec::with_capacity(4096);
    let mut chunk = [0u8; 4096];
    let mut count = 0u32;
    loop {
        let hdr_end = loop {
            if let Some(p) = find_end(&buf) {
                break p;
            }
            match stream.read(&mut chunk) {
                Ok(0) | Err(_) => return,
                Ok(n) => buf.extend_from_slice(&chunk[..n]),
            }
        };
        let (method, path, cl, req_close, req_id) = parse_req(&buf[..hdr_end]);
        let method = method.to_string();
        let path = path.to_string();
        let total = hdr_end + cl;
        while buf.len() < total {
            match stream.read(&mut chunk) {
                Ok(0) | Err(_) => return,
                Ok(n) => buf.extend_from_slice(&chunk[..n]),
            }
        }
        let body_bytes = buf[hdr_end..total].to_vec();
        buf.drain(..total);
        count += 1;
        let close = req_close || count >= 64;
        let conn_hdr = if close { "close" } else { "keep-alive" };

        let (status, ctype, resp_body): (&str, &str, Vec<u8>) = match (method.as_str(), path.as_str()) {
            ("GET", "/bench") => ("200 OK", "text/plain", b"ok".to_vec()),
            ("GET", "/slow") => {
                thread::sleep(Duration::from_millis(20));
                ("200 OK", "text/plain", b"slow".to_vec())
            }
            ("GET", "/json") => ("200 OK", "application/json", build_json().into_bytes()),
            ("POST", "/echo") => ("200 OK", "text/plain", body_bytes),
            _ => ("404 Not Found", "text/plain", Vec::new()),
        };

        let hdr_str = format!(
            "HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nX-Request-Id: {}\r\nConnection: {}\r\n\r\n",
            status, ctype, resp_body.len(), req_id, conn_hdr
        );
        if stream.write_all(hdr_str.as_bytes()).is_err() || (!resp_body.is_empty() && stream.write_all(&resp_body).is_err()) {
            return;
        }
        if close {
            return;
        }
    }
}

fn main() {
    let _ = env::args().nth(1);
    let port: u16 = env::args().nth(2).and_then(|s| s.parse().ok()).unwrap_or(18080);
    let listener = TcpListener::bind(("127.0.0.1", port)).unwrap();
    let queue: Arc<(Mutex<VecDeque<TcpStream>>, Condvar)> =
        Arc::new((Mutex::new(VecDeque::new()), Condvar::new()));
    for _ in 0..16 {
        let q = Arc::clone(&queue);
        thread::spawn(move || loop {
            let stream = {
                let (lock, cvar) = &*q;
                let mut g = lock.lock().unwrap();
                while g.is_empty() {
                    g = cvar.wait(g).unwrap();
                }
                g.pop_front().unwrap()
            };
            serve(stream);
        });
    }
    for stream in listener.incoming().flatten() {
        let (lock, cvar) = &*queue;
        let mut g = lock.lock().unwrap();
        g.push_back(stream);
        cvar.notify_one();
    }
}
