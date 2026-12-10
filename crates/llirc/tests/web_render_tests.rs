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
fn test_w2_html_escaping_attributes_urls_and_duplicate_imports() {
    let llirc = env!("CARGO_BIN_EXE_llirc");
    let out_dir = PathBuf::from(format!("target/test_web_render_{}", std::process::id()));
    let _ = fs::remove_dir_all(&out_dir);
    fs::create_dir_all(&out_dir).unwrap();
    let abs_out = fs::canonicalize(&out_dir).unwrap();
    let ext = if cfg!(windows) { ".exe" } else { "" };

    let src = abs_out.join("html_unit.llir");
    let bin = abs_out.join(format!("html_unit{ext}"));
    fs::write(
        &src,
        r##"(Import "std/web/html.llir")
(Import "std/web/html.llir")

(Set esc (Call web_html_escape "<script>alert('x' & \"y\")</script>"))
(If (Not (EqS esc "&lt;script&gt;alert(&#39;x&#39; &amp; &quot;y&quot;)&lt;/script&gt;"))
    (Ret 1))

(Set uni (Call web_text "Hello こんにちは & <world>"))
(If (Not (EqS uni "Hello こんにちは &amp; &lt;world&gt;"))
    (Ret 2))

(If (!= (Len (Call web_attr "onclick" "alert(1)")) 0) (Ret 3))
(If (!= (Len (Call web_attr "ONMOUSEOVER" "alert(1)")) 0) (Ret 4))
(Set safe_a (Call web_attr "data-user" "\"bob\""))
(If (Not (EqS safe_a " data-user=\"&quot;bob&quot;\"")) (Ret 5))

(If (Not (EqS (Call web_safe_url "javascript:alert(1)") "#")) (Ret 6))
(If (Not (EqS (Call web_safe_url "DATA:text/html,<script>") "#")) (Ret 7))
(If (Not (EqS (Call web_safe_url "//evil.example/x") "#")) (Ret 8))
(If (Not (EqS (Call web_safe_url "/posts/42?q=1") "/posts/42?q=1")) (Ret 9))
(If (Not (EqS (Call web_safe_url "https://llir.dev/docs") "https://llir.dev/docs")) (Ret 10))

(If (!= (Len (Call web_tag "script" "" "alert(1)")) 0) (Ret 11))
(Set p_html (Call web_tag "p" (Call web_attr "class" "lead") (Call web_text "<ok>")))
(If (Not (EqS p_html "<p class=\"lead\">&lt;ok&gt;</p>")) (Ret 12))

(Set page (Call web_page "My <App>" "" p_html))
(If (Not (Has page "<!doctype html>")) (Ret 13))
(If (Not (Has page "<title>My &lt;App&gt;</title>")) (Ret 14))
(If (Not (Has page "<p class=\"lead\">&lt;ok&gt;</p>")) (Ret 15))

(P "W2_HTML_OK\n")
(Ret 0)
"##,
    )
    .unwrap();

    assert!(Command::new(llirc)
        .args([
            src.to_str().unwrap(),
            "--cap=none",
            "-o",
            bin.to_str().unwrap()
        ])
        .status()
        .unwrap()
        .success());
    let out = Command::new(&bin).output().unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "html_unit failed ({:?}): stdout={stdout}, stderr={}",
        out.status.code(),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(stdout.contains("W2_HTML_OK"));

    let _ = fs::remove_dir_all(&out_dir);
}

#[test]
fn test_w2_server_rendered_views_and_redirect_e2e() {
    let port = free_port();
    let llirc = env!("CARGO_BIN_EXE_llirc");
    let out_dir = PathBuf::from(format!("target/test_web_srv_{}", std::process::id()));
    let _ = fs::remove_dir_all(&out_dir);
    fs::create_dir_all(&out_dir).unwrap();
    let abs_out = fs::canonicalize(&out_dir).unwrap();
    let ext = if cfg!(windows) { ".exe" } else { "" };

    let src = abs_out.join("web_srv.llir");
    let bin = abs_out.join(format!("web_srv{ext}"));
    fs::write(
        &src,
        format!(
            r#"(Import "std/web/http.llir")
(Import "std/web/html.llir")

(Serve "127.0.0.1" {port}
    (Route "GET" "/"
        (Set name (Call http_query "name"))
        (Set body (Cat
            (Call web_tag "h1" "" (Call web_text (Cat "Hi, " name)))
            (Call web_link "/about" "About")))
        (Call web_html_ok (Call web_page "Home" "" body)))
    (Route "GET" "/go"
        (Call web_redirect "/target" 302))
    (Route "GET" "/bad-redir"
        (Set rc (Call web_redirect "/evil\r\nX-Injected: 1" 302))
        (If (!= rc 0) (Call web_html_status 400 "bad redirect"))))
"#
        ),
    )
    .unwrap();

    assert!(Command::new(llirc)
        .args([
            src.to_str().unwrap(),
            "--cap=net",
            "-o",
            bin.to_str().unwrap()
        ])
        .status()
        .unwrap()
        .success());

    let mut child = Command::new(&bin).spawn().expect("launch web_srv");
    let page_resp = send_http(
        port,
        "GET /?name=%3Cscript%3Ealert(1)%3C/script%3E HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
    );
    assert!(
        page_resp.contains("HTTP/1.1 200")
            && page_resp.contains("text/html; charset=utf-8")
            && page_resp.contains("&lt;script&gt;alert(1)&lt;/script&gt;")
            && !page_resp.contains("<script>alert(1)</script>"),
        "unexpected page_resp: {page_resp}"
    );

    let redir_resp = send_http(
        port,
        "GET /go HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
    );
    assert!(
        redir_resp.contains("HTTP/1.1 302") && redir_resp.contains("Location: /target\r\n"),
        "unexpected redir_resp: {redir_resp}"
    );

    let bad_resp = send_http(
        port,
        "GET /bad-redir HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
    );
    assert!(
        bad_resp.contains("HTTP/1.1 400") && !bad_resp.contains("X-Injected"),
        "unexpected bad_resp: {bad_resp}"
    );

    let _ = child.kill();
    let _ = child.wait();
    let _ = fs::remove_dir_all(&out_dir);
}
