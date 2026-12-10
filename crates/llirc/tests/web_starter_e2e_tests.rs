use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
}

fn free_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind ephemeral port");
    listener.local_addr().unwrap().port()
}

fn send_http(port: u16, req: &str) -> String {
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut stream = loop {
        match TcpStream::connect(("127.0.0.1", port)) {
            Ok(s) => break s,
            Err(_) if Instant::now() < deadline => thread::sleep(Duration::from_millis(25)),
            Err(e) => panic!("failed to connect to 127.0.0.1:{port}: {e}"),
        }
    };
    stream.set_read_timeout(Some(Duration::from_secs(5))).ok();
    stream.write_all(req.as_bytes()).unwrap();
    let mut resp = String::new();
    let _ = stream.read_to_string(&mut resp);
    resp
}

#[test]
fn test_w5_web_starter_app_end_to_end() {
    let root = repo_root();
    let port = free_port();
    let llirc = env!("CARGO_BIN_EXE_llirc");

    let out_dir = PathBuf::from(format!("target/test_web_w5_{}", std::process::id()));
    let _ = fs::remove_dir_all(&out_dir);
    let fs_root = out_dir.join("runtime");
    let pub_dir = fs_root.join("public");
    fs::create_dir_all(&pub_dir).unwrap();
    fs::copy(
        root.join("examples/web_starter/public/app.css"),
        pub_dir.join("app.css"),
    )
    .unwrap();

    let abs_out = fs::canonicalize(&out_dir).unwrap();
    let abs_root = abs_out.join("runtime");
    let db_path = abs_root.join("starter.db");
    let ext = if cfg!(windows) { ".exe" } else { "" };
    let bin = abs_out.join(format!("web_starter{ext}"));

    assert!(Command::new(llirc)
        .args([
            root.join("examples/web_starter/main.llir")
                .to_str()
                .unwrap(),
            "--cap=fs,net,sqlite",
            "-o",
            bin.to_str().unwrap(),
        ])
        .status()
        .unwrap()
        .success());

    let mut child = Command::new(&bin)
        .current_dir(&abs_root)
        .env("LLIR_FS_ROOT", abs_root.to_str().unwrap())
        .env("WEB_PORT", port.to_string())
        .env("WEB_DB", db_path.to_str().unwrap())
        .env("WEB_CSRF_SECRET", "e2e-secret")
        .spawn()
        .expect("launch web_starter");

    // 1. GET /
    let home = send_http(
        port,
        "GET / HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
    );
    assert!(
        home.contains("HTTP/1.1 200")
            && home.contains("LLIR Web Starter")
            && home.contains("/static/app.css"),
        "unexpected home: {home}"
    );

    let sid_prefix = "Set-Cookie: sid=";
    let s_start = home.find(sid_prefix).unwrap() + sid_prefix.len();
    let s_end = home[s_start..].find(';').unwrap() + s_start;
    let sid = &home[s_start..s_end];

    let csrf_prefix = "name=\"csrf\" value=\"";
    let c_start = home.find(csrf_prefix).unwrap() + csrf_prefix.len();
    let c_end = home[c_start..].find('"').unwrap() + c_start;
    let csrf = &home[c_start..c_end];

    // 2. GET /static/app.css
    let css = send_http(
        port,
        "GET /static/app.css HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
    );
    assert!(css.contains("HTTP/1.1 200") && css.contains("Cache-Control: public, max-age=3600"));

    // 3. GET /api/health
    let health = send_http(
        port,
        "GET /api/health HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
    );
    assert!(health.contains("HTTP/1.1 200") && health.contains("llir-web-starter"));

    // 4. POST /contact with hostile <script> payload + valid CSRF
    let post_body = format!("csrf={csrf}&author=Alice&body=%3Cscript%3Ealert(1)%3C/script%3E");
    let post_req = format!(
        "POST /contact HTTP/1.1\r\nHost: 127.0.0.1\r\nCookie: sid={sid}\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{post_body}",
        post_body.len()
    );
    let post_resp = send_http(port, &post_req);
    assert!(
        post_resp.contains("HTTP/1.1 302") && post_resp.contains("Location: /"),
        "unexpected post_resp: {post_resp}"
    );

    // 5. GET / renders escaped message from SQLite
    let home2 = send_http(
        port,
        &format!(
            "GET / HTTP/1.1\r\nHost: 127.0.0.1\r\nCookie: sid={sid}\r\nConnection: close\r\n\r\n"
        ),
    );
    assert!(
        home2.contains("Alice")
            && home2.contains("&lt;script&gt;alert(1)&lt;/script&gt;")
            && !home2.contains("<script>alert(1)</script>"),
        "unexpected home2: {home2}"
    );

    // 6. POST /contact with tampered CSRF -> 400
    let bad_body = "csrf=bad.1.sig&author=Bob&body=hi";
    let bad_req = format!(
        "POST /contact HTTP/1.1\r\nHost: 127.0.0.1\r\nCookie: sid={sid}\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{bad_body}",
        bad_body.len()
    );
    let bad_resp = send_http(port, &bad_req);
    assert!(bad_resp.contains("HTTP/1.1 400"));

    let _ = child.kill();
    let _ = child.wait();
    let _ = fs::remove_dir_all(&out_dir);
}
