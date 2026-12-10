use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};

fn free_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind ephemeral port");
    listener.local_addr().unwrap().port()
}

fn send_http_bytes(port: u16, req: &str) -> Vec<u8> {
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
    let mut resp = Vec::new();
    let _ = stream.read_to_end(&mut resp);
    resp
}

#[test]
fn test_w4_static_assets_mime_cache_binary_and_security() {
    let port = free_port();
    let llirc = env!("CARGO_BIN_EXE_llirc");
    let out_dir = PathBuf::from(format!("target/test_web_w4_static_{}", std::process::id()));
    let _ = fs::remove_dir_all(&out_dir);
    let public_dir = out_dir.join("root").join("public");
    fs::create_dir_all(&public_dir).unwrap();
    let abs_out = fs::canonicalize(&out_dir).unwrap();
    let fs_root = abs_out.join("root");

    fs::write(public_dir.join("app.css"), "body{color:#111;}").unwrap();
    let png_bytes: &[u8] = &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x01];
    fs::write(public_dir.join("logo.png"), png_bytes).unwrap();
    fs::write(public_dir.join(".env"), "SECRET=123").unwrap();
    fs::write(fs_root.join("outside.txt"), "outside-public").unwrap();

    let ext = if cfg!(windows) { ".exe" } else { "" };
    let src = abs_out.join("static_srv.llir");
    let bin = abs_out.join(format!("static_srv{ext}"));
    fs::write(
        &src,
        format!(
            r#"(Import "std/web/http.llir")
(Import "std/web/static.llir")

(Serve "127.0.0.1" {port}
    (Route "GET" "/static/*"
        (Set m_css (Call web_static_mime "app.css"))
        (Set m_png (Call web_static_mime "logo.png"))
        (If (Not (EqS m_css "text/css; charset=utf-8")) (Resp 500 "text/plain" "bad mime"))
        (If (Not (EqS m_png "image/png")) (Resp 500 "text/plain" "bad mime"))
        (Set res (Call web_static_resolve (Call http_path) "/static/" "public"))
        (If (IsOk res)
            (Do
                (Set fpath (Str (ResultValue res)))
                (RespHeader "Cache-Control" "public, max-age=3600")
                (RespFile fpath))
            (Do
                (Set err (ResultError res))
                (Resp (If (== (Starts err "400:") 1) 400 404) "text/plain; charset=utf-8" err)))))
"#
        ),
    )
    .unwrap();

    assert!(Command::new(llirc)
        .args([
            src.to_str().unwrap(),
            "--cap=fs,net",
            "-o",
            bin.to_str().unwrap()
        ])
        .status()
        .unwrap()
        .success());

    let mut child = Command::new(&bin)
        .current_dir(&fs_root)
        .env("LLIR_FS_ROOT", fs_root.to_str().unwrap())
        .spawn()
        .expect("launch static_srv");

    // 1. CSS asset + Cache-Control
    let css_raw = send_http_bytes(
        port,
        "GET /static/app.css HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
    );
    let css_str = String::from_utf8_lossy(&css_raw);
    assert!(
        css_str.contains("HTTP/1.1 200")
            && css_str.contains("Cache-Control: public, max-age=3600")
            && css_str.contains("body{color:#111;}"),
        "unexpected css_str: {css_str}"
    );

    // 2. Binary PNG asset (with embedded NUL)
    let png_raw = send_http_bytes(
        port,
        "GET /static/logo.png HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
    );
    let hdr_end = png_raw.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
    let png_hdr = String::from_utf8_lossy(&png_raw[..hdr_end]);
    assert!(
        png_hdr.contains("HTTP/1.1 200"),
        "unexpected png_hdr: {png_hdr}"
    );
    assert_eq!(&png_raw[hdr_end..], png_bytes);

    // 3. Missing file -> 404
    let miss_raw = send_http_bytes(
        port,
        "GET /static/missing.js HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
    );
    assert!(String::from_utf8_lossy(&miss_raw).contains("HTTP/1.1 404"));

    // 4. Directory listing, dotfile, .., and %2e%2e traversal -> 400
    for bad_path in [
        "/static/",
        "/static/.env",
        "/static/../outside.txt",
        "/static/%2e%2e/outside.txt",
    ] {
        let req =
            format!("GET {bad_path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n");
        let resp = send_http_bytes(port, &req);
        let resp_s = String::from_utf8_lossy(&resp);
        assert!(
            resp_s.contains("HTTP/1.1 400")
                && !resp_s.contains("SECRET=123")
                && !resp_s.contains("outside-public"),
            "expected 400 for {bad_path}, got: {resp_s}"
        );
    }

    let _ = child.kill();
    let _ = child.wait();
    let _ = fs::remove_dir_all(&out_dir);
}
