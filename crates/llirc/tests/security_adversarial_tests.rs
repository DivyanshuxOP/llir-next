use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::Command;
use std::thread;

#[test]
fn test_step10_adversarial_web_and_discord_security() {
    let llirc = env!("CARGO_BIN_EXE_llirc");
    let out_dir = PathBuf::from(format!("target/test_sec_adv_{}", std::process::id()));
    let _ = fs::remove_dir_all(&out_dir);
    fs::create_dir_all(&out_dir).unwrap();

    let src = out_dir.join("adv_sec.llir");
    let ext = if cfg!(windows) { ".exe" } else { "" };
    let bin = out_dir.join(format!("adv_sec{ext}"));

    fs::write(
        &src,
        r##"(Import "std/web/html.llir")
(Import "std/web/form.llir")
(Import "std/web/cookie.llir")
(Import "std/web/security.llir")
(Import "std/web/static.llir")
(Import "std/discord.llir")

(Fn run () -> Result
    ; --- Web Adversarial Checks ---
    ; 1. XSS URL schemes & protocol-relative URLs blocked
    (If (Not (EqS (Call web_safe_url "javascript:alert(1)") "#")) (Ret (Fail "js url allowed")))
    (If (Not (EqS (Call web_safe_url "DATA:text/html,<script>alert(1)</script>") "#")) (Ret (Fail "data url allowed")))
    (If (Not (EqS (Call web_safe_url "//evil.example/steal") "#")) (Ret (Fail "protocol-relative url allowed")))
    (If (Not (EqS (Call web_safe_url "https://ok.example/a\r\nb") "#")) (Ret (Fail "crlf url allowed")))

    ; 2. Event handler attributes & dangerous tags blocked
    (If (> (Len (Call web_attr "onclick" "alert(1)")) 0) (Ret (Fail "onclick allowed")))
    (If (> (Len (Call web_attr "ONLOAD" "alert(1)")) 0) (Ret (Fail "ONLOAD allowed")))
    (If (> (Len (Call web_tag "script" "" "alert(1)")) 0) (Ret (Fail "script tag allowed")))
    (If (> (Len (Call web_tag "iframe" "" "")) 0) (Ret (Fail "iframe tag allowed")))

    ; 3. Form parser boundary & UTF-8 adversarial inputs
    ; Exact 65536 body accepted; 65537 rejected
    (Set s64 "a")
    (For i 0 16
        (Set s64 (Cat s64 s64)))
    ; s64 is 65536 bytes; "k=" + 65534 bytes = 65536
    (Set v65534 (Sub s64 0 65534))
    (Set ok64 (Call web_form_parse (Cat "k=" v65534) "application/x-www-form-urlencoded"))
    (If (Not (IsOk ok64)) (Ret (Fail "65536 form body should pass")))
    (Set over64 (Call web_form_parse (Cat "k=" (Sub s64 0 65535)) "application/x-www-form-urlencoded"))
    (If (IsOk over64) (Ret (Fail "65537 form body must fail")))

    ; Overlong / surrogate / >U+10FFFF UTF-8 & NUL / truncated escapes rejected
    (If (IsOk (Call web_url_decode "%00")) (Ret (Fail "NUL escape allowed")))
    (If (IsOk (Call web_url_decode "%A")) (Ret (Fail "truncated escape allowed")))
    (If (IsOk (Call web_url_decode "%ZZ")) (Ret (Fail "invalid hex allowed")))
    (If (IsOk (Call web_url_decode "%C0%AF")) (Ret (Fail "overlong UTF-8 allowed")))
    (If (IsOk (Call web_url_decode "%ED%A0%80")) (Ret (Fail "UTF-16 surrogate allowed")))
    (If (IsOk (Call web_url_decode "%F4%90%80%80")) (Ret (Fail "out-of-range UTF-8 allowed")))

    ; Duplicate field & 129 fields rejected
    (If (IsOk (Call web_form_parse "a=1&a=2" "application/x-www-form-urlencoded"))
        (Ret (Fail "duplicate form field allowed")))
    (Set many "")
    (For i 0 129
        (If (> i 0) (Set many (Cat many "&")))
        (Set many (Cat many "k" (Str i) "=1")))
    (If (IsOk (Call web_form_parse many "application/x-www-form-urlencoded"))
        (Ret (Fail "129 form fields allowed")))

    ; 4. Cookie control bytes / delimiter injection rejected
    (If (!= (Call web_cookie_val_safe "abc;def") 0) (Ret (Fail "semicolon in cookie allowed")))
    (If (!= (Call web_cookie_val_safe "abc\rdef") 0) (Ret (Fail "CR in cookie allowed")))
    (If (!= (Call web_cookie_val_safe "abc\ndef") 0) (Ret (Fail "LF in cookie allowed")))
    (If (!= (Call web_cookie_val_safe "abc\tdef") 0) (Ret (Fail "TAB in cookie allowed")))
    (If (!= (Call web_cookie_path_safe "/ok;x=1") 0) (Ret (Fail "semicolon in cookie path allowed")))

    ; 5. Static path traversal & dotfile rejection
    (If (IsOk (Call web_static_clean_path "/static/../secret.txt" "/static/")) (Ret (Fail "dotdot allowed")))
    (If (IsOk (Call web_static_clean_path "/static/a\\b.css" "/static/")) (Ret (Fail "backslash allowed")))
    (If (IsOk (Call web_static_clean_path "/static/%2e%2e/x" "/static/")) (Ret (Fail "percent in path allowed")))
    (If (IsOk (Call web_static_clean_path "/static/.env" "/static/")) (Ret (Fail "dotfile allowed")))
    (If (IsOk (Call web_static_clean_path "/static/sub/.git/config" "/static/")) (Ret (Fail "nested dotfile allowed")))

    ; 6. CSRF wrong secret / wrong session / replay
    (Set tok_v (Try (Call web_csrf_issue "secret-a" "sess-1")))
    (Set tok (Str tok_v))
    (If (IsOk (Call web_csrf_verify "secret-b" "sess-1" tok 300)) (Ret (Fail "wrong secret passed")))
    (If (IsOk (Call web_csrf_verify "secret-a" "sess-2" tok 300)) (Ret (Fail "wrong session passed")))
    (Set spent (M))
    (Try (Call web_csrf_verify_once "secret-a" "sess-1" tok 300 spent))
    (If (IsOk (Call web_csrf_verify_once "secret-a" "sess-1" tok 300 spent)) (Ret (Fail "csrf replay passed")))

    ; --- Discord Adversarial Checks ---
    (Set pc (Call discord_client "tok"))
    (MSet pc "base_url" "https://evil.example/api")
    (If (IsOk (Call discord_get_me pc)) (Ret (Fail "untrusted discord base allowed")))
    (If (IsOk (Call discord_webhook_send_verified "https://evil.example/webhooks/1/a" "hi" ""))
        (Ret (Fail "untrusted webhook allowed")))
    (If (IsOk (Call discord_send_embed pc "12345" "ok" s64 0))
        (Ret (Fail "oversized embed description allowed")))
    (If (!= (Call discord_gateway_should_resume 4014) -1)
        (Ret (Fail "4014 disallowed intents must be fatal")))

    (Ret (Ok 1)))
(Set r (Call run))
(If (Not (IsOk r)) (Do (P (Cat "ADV_ERR: " (ResultError r) "\n")) (Ret 1)))
(P "STEP10_ADVERSARIAL_OK\n")
(Ret 0)
"##,
    )
    .unwrap();

    assert!(Command::new(llirc)
        .args([
            src.to_str().unwrap(),
            "--cap=net,fs",
            "-o",
            bin.to_str().unwrap()
        ])
        .status()
        .unwrap()
        .success());
    let out = Command::new(&bin).output().unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success() && stdout.contains("STEP10_ADVERSARIAL_OK"),
        "adversarial test failed: stdout={stdout}, stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    let _ = fs::remove_dir_all(&out_dir);
}

#[test]
fn test_sqlite_fs_root_containment_and_ws_fragmented_reassembly() {
    let llirc = env!("CARGO_BIN_EXE_llirc");
    let out_dir = PathBuf::from(format!("target/test_sec_sql_ws_{}", std::process::id()));
    let _ = fs::remove_dir_all(&out_dir);
    let fs_root = out_dir.join("root");
    fs::create_dir_all(&fs_root).unwrap();
    let abs_root = fs::canonicalize(&fs_root).unwrap();
    let abs_out = fs::canonicalize(&out_dir).unwrap();

    // 1. SQLite LLIR_FS_ROOT containment + busy_timeout pragma
    let sql_src = abs_out.join("sql_root.llir");
    let ext = if cfg!(windows) { ".exe" } else { "" };
    let sql_bin = abs_out.join(format!("sql_root{ext}"));
    fs::write(
        &sql_src,
        r#"(ErrClr)
(SQLExec "../escape.db" "CREATE TABLE t (x INT)")
(If (== (Len (Err)) 0) (Do (P "EXPECTED_ESCAPE_FAIL\n") (Ret 1)))
(ErrClr)
(SQLExec "inside.db" "CREATE TABLE t (x INT)")
(If (> (Len (Err)) 0) (Do (P (Cat "INSIDE_FAIL: " (Err) "\n")) (Ret 1)))
(P "SQL_ROOT_OK\n")
(Ret 0)
"#,
    )
    .unwrap();
    assert!(Command::new(llirc)
        .args([
            sql_src.to_str().unwrap(),
            "--cap=sqlite,fs",
            "-o",
            sql_bin.to_str().unwrap()
        ])
        .status()
        .unwrap()
        .success());
    let sql_out = Command::new(&sql_bin)
        .current_dir(&abs_root)
        .env("LLIR_FS_ROOT", abs_root.to_str().unwrap())
        .env("LLIR_SQLITE_BUSY_TIMEOUT_MS", "4500")
        .output()
        .unwrap();
    assert!(
        sql_out.status.success()
            && String::from_utf8_lossy(&sql_out.stdout).contains("SQL_ROOT_OK"),
        "sql_root failed: stdout={}, stderr={}",
        String::from_utf8_lossy(&sql_out.stdout),
        String::from_utf8_lossy(&sql_out.stderr)
    );

    // 2. WebSocket fragmented message reassembly (FIN=0 text -> FIN=1 continuation)
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let ws_port = listener.local_addr().unwrap().port();
    let ws_srv = thread::spawn(move || {
        let (mut s, _) = listener.accept().unwrap();
        let mut buf = [0u8; 4096];
        let n = s.read(&mut buf).unwrap_or(0);
        let req = String::from_utf8_lossy(&buf[..n]);
        let key = req
            .lines()
            .find_map(|l| {
                let (k, v) = l.split_once(':')?;
                if k.eq_ignore_ascii_case("Sec-WebSocket-Key") {
                    Some(v.trim().to_string())
                } else {
                    None
                }
            })
            .unwrap();
        // Compute Sec-WebSocket-Accept via minimal SHA-1 not needed if we use llirc's own WS client? Wait: WSConnect validates Sec-WebSocket-Accept!
        let accept = ws_accept_key(&key);
        let hs = format!(
            "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
        );
        s.write_all(hs.as_bytes()).unwrap();
        // Fragment 1: FIN=0, op=1 (text), len=6, "hello "
        s.write_all(&[0x01, 0x06]).unwrap();
        s.write_all(b"hello ").unwrap();
        // Fragment 2: FIN=1, op=0 (continuation), len=5, "world"
        s.write_all(&[0x80, 0x05]).unwrap();
        s.write_all(b"world").unwrap();
        // Close frame
        s.write_all(&[0x88, 0x00]).unwrap();
    });

    let ws_src = out_dir.join("ws_frag.llir");
    let ws_bin = out_dir.join(format!("ws_frag{ext}"));
    fs::write(
        &ws_src,
        format!(
            r#"(Set ws (WSConnect "ws://127.0.0.1:{ws_port}/"))
(If (< ws 0) (Ret 1))
(Set msg (WSRecv ws))
(WSClose ws)
(If (Not (EqS msg "hello world")) (Do (P (Cat "BAD_MSG: " msg "\n")) (Ret 1)))
(P "WS_FRAG_OK\n")
(Ret 0)
"#
        ),
    )
    .unwrap();
    assert!(Command::new(llirc)
        .args([
            ws_src.to_str().unwrap(),
            "--cap=net",
            "-o",
            ws_bin.to_str().unwrap()
        ])
        .status()
        .unwrap()
        .success());
    let ws_out = Command::new(&ws_bin).output().unwrap();
    ws_srv.join().unwrap();
    assert!(
        ws_out.status.success() && String::from_utf8_lossy(&ws_out.stdout).contains("WS_FRAG_OK"),
        "ws_frag failed: stdout={}, stderr={}",
        String::from_utf8_lossy(&ws_out.stdout),
        String::from_utf8_lossy(&ws_out.stderr)
    );
    let _ = fs::remove_dir_all(&out_dir);
}

fn ws_accept_key(client_key: &str) -> String {
    let mut input = client_key.as_bytes().to_vec();
    input.extend_from_slice(b"258EAFA5-E914-47DA-95CA-C5AB0DC85B11");
    let digest = sha1_bytes(&input);
    b64_encode(&digest)
}

fn sha1_bytes(data: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0];
    let bit_len = (data.len() as u64) * 8;
    let mut msg = data.to_vec();
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in msg.as_chunks::<64>().0 {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A827999),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDC),
                _ => (b ^ c ^ d, 0xCA62C1D6),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
    }
    let mut out = [0u8; 20];
    for (i, &v) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&v.to_be_bytes());
    }
    out
}

fn b64_encode(bytes: &[u8]) -> String {
    const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as usize;
        let b1 = if chunk.len() > 1 {
            chunk[1] as usize
        } else {
            0
        };
        let b2 = if chunk.len() > 2 {
            chunk[2] as usize
        } else {
            0
        };
        out.push(T[b0 >> 2] as char);
        out.push(T[((b0 & 3) << 4) | (b1 >> 4)] as char);
        out.push(if chunk.len() > 1 {
            T[((b1 & 0xF) << 2) | (b2 >> 6)] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            T[b2 & 0x3F] as char
        } else {
            '='
        });
    }
    out
}
