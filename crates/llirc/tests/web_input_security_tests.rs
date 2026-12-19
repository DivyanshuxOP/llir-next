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
fn test_w3_form_validation_cookie_and_csrf_unit() {
    let llirc = env!("CARGO_BIN_EXE_llirc");
    let out_dir = PathBuf::from(format!("target/test_web_w3_unit_{}", std::process::id()));
    let _ = fs::remove_dir_all(&out_dir);
    fs::create_dir_all(&out_dir).unwrap();
    let abs_out = fs::canonicalize(&out_dir).unwrap();
    let ext = if cfg!(windows) { ".exe" } else { "" };

    let src = abs_out.join("w3_unit.llir");
    let bin = abs_out.join(format!("w3_unit{ext}"));
    fs::write(
        &src,
        r#"(Import "std/web/form.llir")
(Import "std/web/cookie.llir")
(Import "std/web/security.llir")

(Fn run_tests () -> Result
    ; 1. Valid form decode (+, %XX, UTF-8, empty value)
    (Set f_v (Try (Call web_form_parse "name=Alice+B%21&note=&lang=日本語&age=25&role=admin" "application/x-www-form-urlencoded; charset=utf-8")))
    (If (Not (EqS (Str (MGet f_v "name")) "Alice B!")) (Ret (Fail "bad name")))
    (If (Not (EqS (Str (MGet f_v "note")) "")) (Ret (Fail "bad empty note")))
    (If (Not (EqS (Str (MGet f_v "lang")) "日本語")) (Ret (Fail "bad utf8")))

    ; 2. Negative form cases
    (If (IsOk (Call web_form_parse "a=%ZZ" "application/x-www-form-urlencoded")) (Ret (Fail "accepted bad hex")))
    (If (IsOk (Call web_form_parse "a=%2" "application/x-www-form-urlencoded")) (Ret (Fail "accepted truncated hex")))
    (If (IsOk (Call web_form_parse "a=%00" "application/x-www-form-urlencoded")) (Ret (Fail "accepted NUL escape")))
    (If (IsOk (Call web_form_parse "a=1&a=2" "application/x-www-form-urlencoded")) (Ret (Fail "accepted duplicate key")))
    (If (IsOk (Call web_form_parse "a=1" "application/json")) (Ret (Fail "accepted wrong ctype")))

    ; 3. Validation helpers
    (Try (Call web_form_required f_v "name"))
    (If (IsOk (Call web_form_required f_v "note")) (Ret (Fail "accepted empty required")))
    (Try (Call web_form_str_len "Alice" "name" 2 10))
    (If (IsOk (Call web_form_str_len "A" "name" 2 10)) (Ret (Fail "accepted short str")))
    (Set age_v (Try (Call web_form_int_range "25" "age" 18 99)))
    (If (!= (Int age_v) 25) (Ret (Fail "bad int")))
    (If (IsOk (Call web_form_int_range "12abc" "age" 1 99)) (Ret (Fail "accepted 12abc")))
    (Try (Call web_form_choice "admin" "role" (V "user" "admin")))
    (If (IsOk (Call web_form_choice "root" "role" (V "user" "admin"))) (Ret (Fail "accepted invalid choice")))

    ; 4. Cookie parse & build
    (If (Not (EqS (Call web_cookie_get "sid=abc123; theme=dark" "theme") "dark")) (Ret (Fail "bad cookie get")))
    (Set ck_v (Try (Call web_cookie_build "sid" "xyz" "/" 3600 1 1 "Lax")))
    (If (Not (EqS (Str ck_v) "sid=xyz; Path=/; Max-Age=3600; HttpOnly; Secure; SameSite=Lax")) (Ret (Fail "bad cookie build")))
    (If (IsOk (Call web_cookie_build "bad;name" "v" "/" 10 1 1 "Lax")) (Ret (Fail "accepted semicolon cookie")))

    ; 5. CSRF issue, verify, mismatch, replay
    (Set tok_v (Try (Call web_csrf_issue "super-secret" "sess-1")))
    (Set tok (Str tok_v))
    (If (IsOk (Call web_csrf_verify "super-secret" "sess-2" tok 60)) (Ret (Fail "accepted wrong session")))
    (If (IsOk (Call web_csrf_verify "super-secret" "sess-1" "bad.1.sig" 60)) (Ret (Fail "accepted forged token")))
    (Set spent (M))
    (Try (Call web_csrf_verify_once "super-secret" "sess-1" tok 60 spent))
    (If (IsOk (Call web_csrf_verify_once "super-secret" "sess-1" tok 60 spent)) (Ret (Fail "accepted replayed token")))

    (Ret (Ok 1)))

(Set r (Call run_tests))
(If (Not (IsOk r)) (Do (P (Cat "W3_ERR: " (ResultError r) "\n")) (Ret 1)))
(P "W3_UNIT_OK\n")
(Ret 0)
"#,
    )
    .unwrap();

    assert!(Command::new(llirc)
        .args([
            src.to_str().unwrap(),
            "--cap=all",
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
        "w3_unit failed: stdout={stdout}, stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(stdout.contains("W3_UNIT_OK"));

    let _ = fs::remove_dir_all(&out_dir);
}

#[test]
fn test_w3_server_cookies_form_and_csrf_e2e() {
    let port = free_port();
    let llirc = env!("CARGO_BIN_EXE_llirc");
    let out_dir = PathBuf::from(format!("target/test_web_w3_srv_{}", std::process::id()));
    let _ = fs::remove_dir_all(&out_dir);
    fs::create_dir_all(&out_dir).unwrap();
    let abs_out = fs::canonicalize(&out_dir).unwrap();
    let ext = if cfg!(windows) { ".exe" } else { "" };

    let src = abs_out.join("w3_srv.llir");
    let bin = abs_out.join(format!("w3_srv{ext}"));
    fs::write(
        &src,
        format!(
            r#"(Import "std/web/http.llir")
(Import "std/web/form.llir")
(Import "std/web/cookie.llir")
(Import "std/web/security.llir")

(Set csrf_secret "test-csrf-secret")

(Fn handle_login () -> Result
    (Try (Call web_set_cookie "sid" "sess-42" "/" 3600 1 1 "Strict"))
    (Try (Call web_set_cookie "prefs" "compact" "/" 3600 0 1 "Lax"))
    (Set tok_v (Try (Call web_csrf_issue csrf_secret "sess-42")))
    (Set tok (Str tok_v))
    (Call http_json_val 200 (M "csrf" tok))
    (Ret (Ok 1)))

(Fn handle_submit () -> Result
    (Set sid (Call web_cookie_get (Call http_header "Cookie") "sid"))
    (Set form (Try (Call web_form_parse (Call http_body) (Call http_header "Content-Type"))))
    (Set tok_v (Try (Call web_form_required form "csrf")))
    (Set tok (Str tok_v))
    (Try (Call web_csrf_verify csrf_secret sid tok 60))
    (Set msg_v (Try (Call web_form_required form "msg")))
    (Set msg (Str msg_v))
    (Call http_json_val 200 (M "ok" 1 "msg" msg))
    (Ret (Ok 1)))

(Serve "127.0.0.1" {port}
    (Route "GET" "/login"
        (Set res (Call handle_login))
        (If (Not (IsOk res)) (Call http_json_err 500 (ResultError res))))
    (Route "POST" "/submit"
        (Set res (Call handle_submit))
        (If (Not (IsOk res)) (Call http_json_err 400 (ResultError res)))))
"#
        ),
    )
    .unwrap();

    assert!(Command::new(llirc)
        .args([
            src.to_str().unwrap(),
            "--cap=all",
            "-o",
            bin.to_str().unwrap()
        ])
        .status()
        .unwrap()
        .success());

    let mut child = Command::new(&bin).spawn().expect("launch w3_srv");

    let login_resp = send_http(
        port,
        "GET /login HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
    );
    assert!(
        login_resp.contains(
            "Set-Cookie: sid=sess-42; Path=/; Max-Age=3600; HttpOnly; Secure; SameSite=Strict"
        ) && login_resp
            .contains("Set-Cookie: prefs=compact; Path=/; Max-Age=3600; Secure; SameSite=Lax"),
        "expected distinct Set-Cookie headers: {login_resp}"
    );
    let body_start = login_resp.find("\r\n\r\n").unwrap() + 4;
    let body_json = &login_resp[body_start..];
    let tok_key = "\"csrf\":\"";
    let t_start = body_json.find(tok_key).unwrap() + tok_key.len();
    let t_end = body_json[t_start..].find('"').unwrap() + t_start;
    let tok = &body_json[t_start..t_end];

    let ok_body = format!("csrf={tok}&msg=Hello+W3");
    let ok_req = format!(
        "POST /submit HTTP/1.1\r\nHost: 127.0.0.1\r\nCookie: sid=sess-42\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        ok_body.len(),
        ok_body
    );
    let ok_resp = send_http(port, &ok_req);
    assert!(
        ok_resp.contains("HTTP/1.1 200") && ok_resp.contains("Hello W3"),
        "unexpected ok_resp: {ok_resp}"
    );

    let bad_body = "csrf=tampered.1.abc&msg=Hello";
    let bad_req = format!(
        "POST /submit HTTP/1.1\r\nHost: 127.0.0.1\r\nCookie: sid=sess-42\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        bad_body.len(),
        bad_body
    );
    let bad_resp = send_http(port, &bad_req);
    assert!(
        bad_resp.contains("HTTP/1.1 400"),
        "tampered csrf must return 400: {bad_resp}"
    );

    let _ = child.kill();
    let _ = child.wait();
    let _ = fs::remove_dir_all(&out_dir);
}

#[test]
fn test_w3_linear_utf8_form_decode_csrf_capacity_and_cookie_octets() {
    let llirc = env!("CARGO_BIN_EXE_llirc");
    let out_dir = PathBuf::from(format!("target/test_web_w3_hard_{}", std::process::id()));
    let _ = fs::remove_dir_all(&out_dir);
    fs::create_dir_all(&out_dir).unwrap();

    let src = out_dir.join("w3_hard.llir");
    let ext = if cfg!(windows) { ".exe" } else { "" };
    let bin = out_dir.join(format!("w3_hard{ext}"));

    fs::write(
        &src,
        r#"(Import "std/web/form.llir")
(Import "std/web/cookie.llir")
(Import "std/web/security.llir")
(Import "std/web/html.llir")

(Fn run () -> Result
    ; 1. Percent-encoded UTF-8 (rocket emoji + accented e)
    (Set u_res (Call web_url_decode "caf%C3%A9%20%F0%9F%9A%80"))
    (If (Not (IsOk u_res)) (Ret (Fail "utf8 decode failed")))
    (If (Not (EqS (Str (ResultValue u_res)) "café 🚀")) (Ret (Fail "utf8 mismatch")))

    ; 2. Invalid UTF-8 rejected
    (If (IsOk (Call web_url_decode "%FF%FE")) (Ret (Fail "invalid utf8 allowed")))

    ; 3. 64 KiB linear form decode (body <= 65536)
    (Set big "")
    (Set chunk "abcdefghij%20klmnop")
    (For i 0 3000
        (Set big (Cat big chunk)))
    (Set f_res (Call web_form_parse (Cat "k=" big) "application/x-www-form-urlencoded"))
    (If (Not (IsOk f_res)) (Ret (Fail "large linear form failed")))

    ; 4. Cookie octet validation rejects control bytes, spaces, commas
    (If (IsOk (Call web_cookie_build "sid" "a b" "/" 60 1 1 "Lax")) (Ret (Fail "space in cookie val allowed")))
    (If (IsOk (Call web_cookie_build "sid" "a,b" "/" 60 1 1 "Lax")) (Ret (Fail "comma in cookie val allowed")))

    ; 5. CSRF replay map fails closed at capacity (1024)
    (Set spent (M))
    (For i 0 1024
        (MSet spent (Cat "n" (Str i)) 1))
    (Set tok_v (Try (Call web_csrf_issue "sec" "sess-1")))
    (Set tok (Str tok_v))
    (If (IsOk (Call web_csrf_verify_once "sec" "sess-1" tok 300 spent))
        (Ret (Fail "expected csrf fail closed at capacity")))

    ; 6. Safe structured HTML element escapes text
    (Set el (Call web_el "p" (M "data-id" "1\"2") "<script>x</script>"))
    (If (Not (EqS el "<p data-id=\"1&quot;2\">&lt;script&gt;x&lt;/script&gt;</p>"))
        (Ret (Fail (Cat "bad web_el: " el))))

    (Ret (Ok 1)))
(Set r (Call run))
(If (Not (IsOk r)) (Do (P (Cat "HARD_ERR: " (ResultError r) "\n")) (Ret 1)))
(P "WEB_HARDENING_OK\n")
(Ret 0)
"#,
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
    let out = Command::new(&bin).output().unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success() && stdout.contains("WEB_HARDENING_OK"),
        "hardening test failed: stdout={stdout}, stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    let _ = fs::remove_dir_all(&out_dir);
}
