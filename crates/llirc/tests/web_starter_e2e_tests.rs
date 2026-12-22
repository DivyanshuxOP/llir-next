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
    let _db_path = abs_root.join("starter.db");
    let ext = if cfg!(windows) { ".exe" } else { "" };
    let bin = abs_out.join(format!("web_starter{ext}"));

    assert!(Command::new(llirc)
        .args([
            root.join("examples/web_starter/main.llir")
                .to_str()
                .unwrap(),
            "--cap=fs,net,sqlite,env",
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
        .env("WEB_DB", "starter.db")
        .env("WEB_CSRF_SECRET", "0123456789abcdef0123456789abcdef")
        .env("WEB_SECURE_COOKIES", "1")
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
            && home.contains("/static/app.css")
            && home.contains("X-Content-Type-Options: nosniff")
            && home.contains("X-Frame-Options: DENY")
            && home.contains("Content-Security-Policy:"),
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
    assert!(
        css.contains("HTTP/1.1 200")
            && css.contains("Content-Type: text/css; charset=utf-8")
            && css.contains("X-Content-Type-Options: nosniff")
            && css.contains("Cache-Control: public, max-age=3600"),
        "unexpected css response: {css}"
    );

    // 3. GET /api/health & /api/readyz
    let health = send_http(
        port,
        "GET /api/health HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
    );
    assert!(
        health.contains("HTTP/1.1 200")
            && health.contains("llir-web-starter")
            && health.contains("\"db\":\"ok\""),
        "unexpected health: {health}"
    );
    let readyz = send_http(
        port,
        "GET /api/readyz HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
    );
    assert!(
        readyz.contains("HTTP/1.1 200")
            && readyz.contains("\"ready\":1")
            && readyz.contains("\"db\":\"ok\""),
        "unexpected readyz: {readyz}"
    );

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

    // 7. Fail closed when WEB_CSRF_SECRET is omitted/short, WEB_SECURE_COOKIES=0, or invalid WEB_PORT
    let fail_out = Command::new(&bin)
        .current_dir(&abs_root)
        .env("LLIR_FS_ROOT", abs_root.to_str().unwrap())
        .env("WEB_PORT", free_port().to_string())
        .env("WEB_DB", "starter.db")
        .env("WEB_CSRF_SECRET", "short-secret")
        .env("WEB_SECURE_COOKIES", "1")
        .env_remove("WEB_ENV")
        .output()
        .expect("run web_starter with short secret");
    assert!(
        !fail_out.status.success(),
        "expected web_starter to fail closed on short WEB_CSRF_SECRET"
    );

    let fail_cookie = Command::new(&bin)
        .current_dir(&abs_root)
        .env("LLIR_FS_ROOT", abs_root.to_str().unwrap())
        .env("WEB_PORT", free_port().to_string())
        .env("WEB_DB", "starter.db")
        .env("WEB_CSRF_SECRET", "0123456789abcdef0123456789abcdef")
        .env("WEB_SECURE_COOKIES", "0")
        .env_remove("WEB_ENV")
        .output()
        .expect("run web_starter with insecure cookies in prod");
    assert!(
        !fail_cookie.status.success(),
        "expected web_starter to fail closed when WEB_SECURE_COOKIES=0 in production"
    );

    let bad_port_out = Command::new(&bin)
        .current_dir(&abs_root)
        .env("LLIR_FS_ROOT", abs_root.to_str().unwrap())
        .env("WEB_PORT", "99999")
        .env("WEB_DB", "starter.db")
        .env("WEB_CSRF_SECRET", "0123456789abcdef0123456789abcdef")
        .env("WEB_SECURE_COOKIES", "1")
        .output()
        .expect("run web_starter with invalid WEB_PORT");
    assert!(
        !bad_port_out.status.success(),
        "expected web_starter to fail closed on invalid WEB_PORT"
    );

    let _ = fs::remove_dir_all(&out_dir);
}

#[test]
fn test_step9_htmx_progressive_enhancement_and_immutable_assets() {
    let root = repo_root();
    let port = free_port();
    let llirc = env!("CARGO_BIN_EXE_llirc");

    let out_dir = PathBuf::from(format!("target/test_web_htmx_{}", std::process::id()));
    let _ = fs::remove_dir_all(&out_dir);
    let fs_root = out_dir.join("runtime");
    let pub_assets = fs_root.join("public").join("assets");
    fs::create_dir_all(&pub_assets).unwrap();
    fs::copy(
        root.join("examples/web_htmx_starter/public/app.css"),
        fs_root.join("public/app.css"),
    )
    .unwrap();
    fs::write(pub_assets.join("app-1234abcd.css"), "body{margin:0}\n").unwrap();

    let abs_out = fs::canonicalize(&out_dir).unwrap();
    let abs_root = abs_out.join("runtime");
    let _db_path = abs_root.join("htmx.db");
    let ext = if cfg!(windows) { ".exe" } else { "" };
    let bin = abs_out.join(format!("web_htmx_starter{ext}"));

    assert!(Command::new(llirc)
        .args([
            root.join("examples/web_htmx_starter/main.llir")
                .to_str()
                .unwrap(),
            "--cap=fs,net,sqlite,env",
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
        .env("WEB_DB", "htmx.db")
        .env("WEB_CSRF_SECRET", "0123456789abcdef0123456789abcdef")
        .env("WEB_SECURE_COOKIES", "1")
        .env("WEB_CSS_ASSET", "/static/assets/app-1234abcd.css")
        .spawn()
        .expect("launch web_htmx_starter");

    let home = send_http(
        port,
        "GET / HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
    );
    assert!(
        home.contains("HTTP/1.1 200")
            && home.contains("hx-post=\"/items\"")
            && home.contains("/static/assets/app-1234abcd.css"),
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

    // 1. Non-JS standard form POST -> 302 redirect
    let body1 = format!("csrf={csrf}&title=NoJSItem");
    let resp1 = send_http(
        port,
        &format!(
            "POST /items HTTP/1.1\r\nHost: 127.0.0.1\r\nCookie: sid={sid}\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body1}",
            body1.len()
        ),
    );
    assert!(
        resp1.contains("HTTP/1.1 302") && resp1.contains("Location: /"),
        "{resp1}"
    );

    // 2. HTMX POST (HX-Request: true) -> 200 partial <li> fragment with XSS escaped
    let body2 = format!("csrf={csrf}&title=%3Cimg%20src%3Dx%20onerror%3Dalert(1)%3E");
    let resp2 = send_http(
        port,
        &format!(
            "POST /items HTTP/1.1\r\nHost: 127.0.0.1\r\nCookie: sid={sid}\r\nHX-Request: true\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body2}",
            body2.len()
        ),
    );
    assert!(
        resp2.contains("HTTP/1.1 200")
            && resp2.contains("<li class=\"item\">&lt;img src=x onerror=alert(1)&gt;</li>")
            && !resp2.contains("<img src=x"),
        "unexpected htmx response: {resp2}"
    );

    // 3. Vite-style hashed asset -> immutable cache + text/css MIME
    let asset = send_http(
        port,
        "GET /static/assets/app-1234abcd.css HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
    );
    assert!(
        asset.contains("HTTP/1.1 200")
            && asset.contains("Content-Type: text/css; charset=utf-8")
            && asset.contains("Cache-Control: public, max-age=31536000, immutable")
            && asset.contains("X-Content-Type-Options: nosniff"),
        "unexpected asset response: {asset}"
    );

    let _ = child.kill();
    let _ = child.wait();
    let _ = fs::remove_dir_all(&out_dir);
}

#[test]
fn test_issue_tracker_reference_app_e2e() {
    let llirc = env!("CARGO_BIN_EXE_llirc");
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let port = free_port();
    let out_dir = PathBuf::from(format!("target/test_issue_tracker_{}", std::process::id()));
    let _ = fs::remove_dir_all(&out_dir);
    fs::create_dir_all(&out_dir).unwrap();
    let abs_out = out_dir.canonicalize().unwrap();
    let ext = if cfg!(windows) { ".exe" } else { "" };
    let bin = abs_out.join(format!("issue_tracker{ext}"));
    let db_path = abs_out.join("issues.db");
    let css_src = root.join("examples/issue_tracker/public/style.css");
    fs::create_dir(abs_out.join("public")).unwrap();
    fs::copy(&css_src, abs_out.join("public/style.css")).unwrap();

    assert!(Command::new(llirc)
        .args([
            root.join("examples/issue_tracker/main.llir")
                .to_str()
                .unwrap(),
            "--cap=fs,net,sqlite,env",
            "-o",
            bin.to_str().unwrap(),
        ])
        .status()
        .unwrap()
        .success());

    let mut child = Command::new(&bin)
        .current_dir(&abs_out)
        .env("WEB_ENV", "dev")
        .env("WEB_PORT", port.to_string())
        .env("WEB_DB", db_path.to_str().unwrap())
        .spawn()
        .expect("launch issue_tracker");

    let home = send_http(
        port,
        "GET / HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
    );
    assert!(
        home.contains("HTTP/1.1 200") && home.contains("LLIR Issue Tracker"),
        "{home}"
    );
    let sid_prefix = "Set-Cookie: sid=";
    let s_start = home.find(sid_prefix).unwrap() + sid_prefix.len();
    let s_end = home[s_start..].find(';').unwrap() + s_start;
    let sid = &home[s_start..s_end];

    let csrf_prefix = "name=\"csrf\" value=\"";
    let c_start = home.find(csrf_prefix).unwrap() + csrf_prefix.len();
    let c_end = home[c_start..].find('"').unwrap() + c_start;
    let csrf = &home[c_start..c_end];

    let body = format!("csrf={csrf}&title=%3Cscript%3Ealert(1)%3C%2Fscript%3E+bug");
    let create = send_http(
        port,
        &format!(
            "POST /issues HTTP/1.1\r\nHost: 127.0.0.1\r\nCookie: sid={sid}\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        ),
    );
    assert!(create.contains("HTTP/1.1 302"), "{create}");

    let list_html = send_http(
        port,
        &format!(
            "GET / HTTP/1.1\r\nHost: 127.0.0.1\r\nCookie: sid={sid}\r\nConnection: close\r\n\r\n"
        ),
    );
    assert!(
        list_html.contains("&lt;script&gt;alert(1)&lt;/script&gt; bug")
            && !list_html.contains("<script>alert(1)</script>"),
        "{list_html}"
    );

    let metrics = send_http(
        port,
        "GET /metrics HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
    );
    assert!(metrics.contains("issue_tracker_total 1"), "{metrics}");
    let css = send_http(
        port,
        "GET /static/style.css HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
    );

    let _ = child.kill();
    let _ = child.wait();
    let _ = fs::remove_dir_all(&out_dir);
    let (headers, body) = css.split_once("\r\n\r\n").unwrap();
    assert!(headers.contains("HTTP/1.1 200"), "{headers}");
    assert!(
        headers
            .to_ascii_lowercase()
            .contains("content-type: text/css"),
        "{headers}"
    );
    assert_eq!(body, fs::read_to_string(css_src).unwrap());
}
