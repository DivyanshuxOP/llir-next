use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::Command;
use std::thread;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
}

fn ws_sha1(data: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0];
    let mut msg = data.to_vec();
    let bit_len = (data.len() as u64) * 8;
    msg.push(0x80);
    while msg.len() % 64 != 56 {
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
    for (i, &hi) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&hi.to_be_bytes());
    }
    out
}

fn ws_b64(input: &[u8]) -> String {
    const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::new();
    for c in input.chunks(3) {
        let b0 = c[0] as usize;
        let b1 = if c.len() > 1 { c[1] as usize } else { 0 };
        let b2 = if c.len() > 2 { c[2] as usize } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        s.push(T[(n >> 18) & 63] as char);
        s.push(T[(n >> 12) & 63] as char);
        s.push(if c.len() > 1 {
            T[(n >> 6) & 63] as char
        } else {
            '='
        });
        s.push(if c.len() > 2 { T[n & 63] as char } else { '=' });
    }
    s
}

#[test]
fn test_discord_capability_and_unused_result_checks() {
    let llirc = env!("CARGO_BIN_EXE_llirc");
    let out_dir = PathBuf::from(format!("target/test_discord_cap_{}", std::process::id()));
    let _ = fs::remove_dir_all(&out_dir);
    fs::create_dir_all(&out_dir).unwrap();

    let src = out_dir.join("cap_check.llir");
    fs::write(
        &src,
        r#"(Import "std/discord.llir")
(Fn main_fn () -> Result
    (Set c (Call discord_client "tok"))
    (Try (Call discord_send_message c "123" "hi"))
    (Ret (Ok 0)))
(Set r (Call main_fn))
(Ret 0)
"#,
    )
    .unwrap();

    let denied = Command::new(llirc)
        .args(["check", src.to_str().unwrap(), "--cap=none"])
        .output()
        .expect("run llirc check --cap=none");
    assert!(!denied.status.success(), "--cap=none must reject net ops");

    let allowed = Command::new(llirc)
        .args(["check", src.to_str().unwrap(), "--cap=net"])
        .output()
        .expect("run llirc check --cap=net");
    assert!(
        allowed.status.success(),
        "--cap=net must allow std/discord.llir: stderr={}",
        String::from_utf8_lossy(&allowed.stderr)
    );

    let unused = out_dir.join("unused_res.llir");
    fs::write(
        &unused,
        r#"(Import "std/discord.llir")
(Fn bad () -> Result
    (Set c (Call discord_client "tok"))
    (Call discord_send_message c "123" "hi")
    (Ret (Ok 0)))
"#,
    )
    .unwrap();
    let unused_chk = Command::new(llirc)
        .args(["check", unused.to_str().unwrap(), "--cap=net"])
        .output()
        .expect("run unused Result check");
    assert!(
        !unused_chk.status.success(),
        "unused Discord Result must be rejected"
    );

    let _ = fs::remove_dir_all(&out_dir);
}

#[test]
fn test_discord_rest_webhook_and_gateway_bot_e2e() {
    let api_listener = TcpListener::bind("127.0.0.1:0").expect("bind mock discord rest");
    let api_port = api_listener.local_addr().unwrap().port();

    let gw_listener = TcpListener::bind("127.0.0.1:0").expect("bind mock discord gw");
    let gw_port = gw_listener.local_addr().unwrap().port();

    let api_srv = thread::spawn(move || {
        // Expect 2 requests: reply from discord_bot, plus webhook/embed checks
        for idx in 0..3 {
            let (mut stream, _) = api_listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut req_line = String::new();
            reader.read_line(&mut req_line).unwrap();
            let mut content_len = 0usize;
            let mut auth_ok = false;
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap() == 0 || line == "\r\n" {
                    break;
                }
                let lower = line.to_ascii_lowercase();
                if let Some(rest) = lower.strip_prefix("content-length:") {
                    content_len = rest.trim().parse().unwrap_or(0);
                }
                if lower.starts_with("authorization: bot test-bot-token") {
                    auth_ok = true;
                }
            }
            let mut body = vec![0u8; content_len];
            if content_len > 0 {
                reader.read_exact(&mut body).unwrap();
            }
            let body_str = String::from_utf8_lossy(&body);
            if idx == 0 {
                assert!(req_line.starts_with("POST /channels/999/messages"));
                assert!(auth_ok, "missing Bot auth header");
                assert!(body_str.contains("Pong from LLIR!"));
                assert!(body_str.contains("message_reference"));
            } else if idx == 1 {
                assert!(req_line.starts_with("POST /channels/999/messages"));
                assert!(body_str.contains("embeds"));
            } else {
                assert!(req_line.starts_with("POST /webhooks/1/abc"));
                assert!(body_str.contains("LLIRHook"));
            }
            let resp_body = r#"{"id":"555","content":"ok"}"#;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                resp_body.len(),
                resp_body
            );
            let _ = stream.write_all(resp.as_bytes());
        }
    });

    let gw_srv = thread::spawn(move || {
        let (mut stream, _) = gw_listener.accept().unwrap();
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let mut client_key = String::new();
        loop {
            let mut line = String::new();
            if reader.read_line(&mut line).unwrap() == 0 || line == "\r\n" {
                break;
            }
            if line.to_ascii_lowercase().starts_with("sec-websocket-key:") {
                client_key = line.split_once(':').unwrap().1.trim().to_owned();
            }
        }
        let accept = ws_b64(&ws_sha1(
            format!("{client_key}258EAFA5-E914-47DA-95CA-C5AB0DC85B11").as_bytes(),
        ));
        let hs = format!(
            "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
        );
        stream.write_all(hs.as_bytes()).unwrap();

        let send_text = |s: &mut std::net::TcpStream, msg: &str| {
            let b = msg.as_bytes();
            let mut f = vec![0x81u8];
            if b.len() < 126 {
                f.push(b.len() as u8);
            } else {
                f.push(126);
                f.extend_from_slice(&(b.len() as u16).to_be_bytes());
            }
            f.extend_from_slice(b);
            s.write_all(&f).unwrap();
        };

        // 1. Send Hello (op=10)
        send_text(&mut stream, r#"{"op":10,"d":{"heartbeat_interval":45000}}"#);

        // 2. Read Identify (op=2) from bot
        let mut hdr = [0u8; 2];
        reader.read_exact(&mut hdr).unwrap();
        let mut len = (hdr[1] & 0x7f) as usize;
        if len == 126 {
            let mut ext = [0u8; 2];
            reader.read_exact(&mut ext).unwrap();
            len = u16::from_be_bytes(ext) as usize;
        }
        let mut mask = [0u8; 4];
        reader.read_exact(&mut mask).unwrap();
        let mut data = vec![0u8; len];
        reader.read_exact(&mut data).unwrap();
        for (i, b) in data.iter_mut().enumerate() {
            *b ^= mask[i % 4];
        }
        let id_str = String::from_utf8_lossy(&data);
        assert!(id_str.contains("\"op\":2"), "expected op=2: {id_str}");
        assert!(id_str.contains("test-bot-token"), "missing token: {id_str}");

        // 3. Send MESSAGE_CREATE (!ping)
        send_text(
            &mut stream,
            r#"{"op":0,"s":1,"t":"MESSAGE_CREATE","d":{"id":"42","channel_id":"999","content":"!ping","author":{"id":"7","bot":false}}}"#,
        );
        let _ = stream.write_all(&[0x88, 0x00]);
    });

    let root = repo_root();
    let llirc = env!("CARGO_BIN_EXE_llirc");
    let out_dir = PathBuf::from(format!("target/test_discord_e2e_{}", std::process::id()));
    let _ = fs::remove_dir_all(&out_dir);
    fs::create_dir_all(&out_dir).unwrap();
    let abs_out = fs::canonicalize(&out_dir).unwrap();
    let ext = if cfg!(windows) { ".exe" } else { "" };

    let bot_src = root.join("examples/discord_bot.llir");
    let bot_bin = abs_out.join(format!("discord_bot{ext}"));
    let build_bot = Command::new(llirc)
        .args([
            bot_src.to_str().unwrap(),
            "--cap=net",
            "-o",
            bot_bin.to_str().unwrap(),
        ])
        .status()
        .unwrap();
    assert!(build_bot.success());

    let bot_out = Command::new(&bot_bin)
        .env("DISCORD_TOKEN", "test-bot-token")
        .env("DISCORD_API_BASE", format!("http://127.0.0.1:{api_port}"))
        .env("DISCORD_GATEWAY_URL", format!("ws://127.0.0.1:{gw_port}/"))
        .env("DISCORD_MAX_EVENTS", "2")
        .output()
        .unwrap();
    let bot_stdout = String::from_utf8_lossy(&bot_out.stdout);
    assert!(
        bot_out.status.success(),
        "discord_bot failed: stdout={bot_stdout}, stderr={}",
        String::from_utf8_lossy(&bot_out.stderr)
    );
    assert!(bot_stdout.contains("DISCORD_BOT_OK events=2"));

    // Also test embed + webhook helpers
    let rest_src = abs_out.join("rest_extra.llir");
    let rest_bin = abs_out.join(format!("rest_extra{ext}"));
    fs::write(
        &rest_src,
        format!(
            r#"(Import "std/discord.llir")
(Fn run () -> Result
    (Set c (Call discord_client_with_base "test-bot-token" "http://127.0.0.1:{api_port}"))
    (Try (Call discord_send_embed c "999" "Status" "All good" 5763719))
    (Try (Call discord_webhook_send "http://127.0.0.1:{api_port}/webhooks/1/abc" "Hello!" "LLIRHook"))
    (Ret (Ok 1)))
(Set r (Call run))
(If (Not (IsOk r)) (Do (P (ResultError r)) (Ret 1)))
(P "DISCORD_REST_OK\n")
(Ret 0)
"#
        ),
    )
    .unwrap();
    assert!(Command::new(llirc)
        .args([
            rest_src.to_str().unwrap(),
            "--cap=net",
            "-o",
            rest_bin.to_str().unwrap(),
        ])
        .status()
        .unwrap()
        .success());
    let rest_out = Command::new(&rest_bin).output().unwrap();
    assert!(rest_out.status.success());
    assert!(String::from_utf8_lossy(&rest_out.stdout).contains("DISCORD_REST_OK"));

    api_srv.join().unwrap();
    gw_srv.join().unwrap();
    let _ = fs::remove_dir_all(&out_dir);
}

#[test]
fn test_discord_phase1_intents_routes_resume_and_429_retry() {
    let api_listener = TcpListener::bind("127.0.0.1:0").expect("bind mock 429 rest");
    let api_port = api_listener.local_addr().unwrap().port();

    let gw_listener = TcpListener::bind("127.0.0.1:0").expect("bind mock resume gw");
    let gw_port = gw_listener.local_addr().unwrap().port();

    let api_srv = thread::spawn(move || {
        for attempt in 0..2 {
            let (mut stream, _) = api_listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut req_line = String::new();
            reader.read_line(&mut req_line).unwrap();
            let mut content_len = 0usize;
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap() == 0 || line == "\r\n" {
                    break;
                }
                if let Some(rest) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    content_len = rest.trim().parse().unwrap_or(0);
                }
            }
            if content_len > 0 {
                let mut body = vec![0u8; content_len];
                reader.read_exact(&mut body).unwrap();
            }
            let (status, body) = if attempt == 0 {
                ("429 Too Many Requests", r#"{"retry_after":0.05}"#)
            } else {
                ("200 OK", r#"{"id":"777","content":"retried"}"#)
            };
            let resp = format!(
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(resp.as_bytes());
        }
    });

    let gw_srv = thread::spawn(move || {
        let (mut stream, _) = gw_listener.accept().unwrap();
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let mut client_key = String::new();
        loop {
            let mut line = String::new();
            if reader.read_line(&mut line).unwrap() == 0 || line == "\r\n" {
                break;
            }
            if line.to_ascii_lowercase().starts_with("sec-websocket-key:") {
                client_key = line.split_once(':').unwrap().1.trim().to_owned();
            }
        }
        let accept = ws_b64(&ws_sha1(
            format!("{client_key}258EAFA5-E914-47DA-95CA-C5AB0DC85B11").as_bytes(),
        ));
        let hs = format!(
            "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
        );
        stream.write_all(hs.as_bytes()).unwrap();

        let ready_msg = br#"{"op":0,"s":7,"t":"READY","d":{"session_id":"sess-abc","resume_gateway_url":"wss://resume.discord.gg"}}"#;
        let mut f = vec![0x81u8, ready_msg.len() as u8];
        f.extend_from_slice(ready_msg);
        stream.write_all(&f).unwrap();

        let mut hdr = [0u8; 2];
        reader.read_exact(&mut hdr).unwrap();
        let mut len = (hdr[1] & 0x7f) as usize;
        if len == 126 {
            let mut ext = [0u8; 2];
            reader.read_exact(&mut ext).unwrap();
            len = u16::from_be_bytes(ext) as usize;
        }
        let mut mask = [0u8; 4];
        reader.read_exact(&mut mask).unwrap();
        let mut data = vec![0u8; len];
        reader.read_exact(&mut data).unwrap();
        for (i, b) in data.iter_mut().enumerate() {
            *b ^= mask[i % 4];
        }
        let res_str = String::from_utf8_lossy(&data);
        assert!(res_str.contains("\"op\":6"), "expected op=6: {res_str}");
        assert!(
            res_str.contains("sess-abc"),
            "missing session_id: {res_str}"
        );
        let _ = stream.write_all(&[0x88, 0x00]);
    });

    let llirc = env!("CARGO_BIN_EXE_llirc");
    let out_dir = PathBuf::from(format!("target/test_discord_p1_{}", std::process::id()));
    let _ = fs::remove_dir_all(&out_dir);
    fs::create_dir_all(&out_dir).unwrap();
    let abs_out = fs::canonicalize(&out_dir).unwrap();
    let ext = if cfg!(windows) { ".exe" } else { "" };

    let src = abs_out.join("phase1.llir");
    let bin = abs_out.join(format!("phase1{ext}"));
    fs::write(
        &src,
        format!(
            r#"(Import "std/discord.llir")
(Fn run () -> Result
    (If (!= (Call discord_intents_default) 4609) (Ret (Fail "bad default intents")))
    (If (!= (Call discord_intents_with_content) 37377) (Ret (Fail "bad content intents")))
    (If (Not (EqS (Call discord_route_app_commands "11") "/applications/11/commands")) (Ret (Fail "bad route")))

    ; Lazy JGet event loop check (500 iterations)
    (Set raw "{{\"op\":0,\"s\":9,\"t\":\"MESSAGE_CREATE\",\"d\":{{\"id\":\"1\",\"channel_id\":\"2\",\"content\":\"hi\",\"author\":{{\"bot\":false}}}}}}")
    (Set i 0)
    (While (< i 500)
        (If (!= (Call discord_event_op raw) 0) (Ret (Fail "bad op")))
        (If (Not (EqS (Call discord_message_content raw) "hi")) (Ret (Fail "bad content")))
        (Set i (+ i 1)))

    ; 429 retry-after check
    (Set c (Call discord_client_with_base "tok" "http://127.0.0.1:{api_port}"))
    (Set msg_v (Try (Call discord_send_message c "100" "after-429")))
    (Set msg (Str msg_v))
    (If (Not (Has msg "777")) (Ret (Fail "429 retry failed")))

    ; Gateway READY + Resume op=6 check
    (Set ws_v (Try (Call discord_gateway_connect "ws://127.0.0.1:{gw_port}/")))
    (Set ws (Int ws_v))
    (Set ev_v (Try (Call discord_gateway_poll ws 3000)))
    (Set ev (Str ev_v))
    (If (Not (EqS (Call discord_event_type ev) (Call discord_ev_ready))) (Ret (Fail "expected READY")))
    (Set sid (Call discord_ready_session_id ev))
    (Set seq (Call discord_event_seq ev))
    (Try (Call discord_gateway_resume ws "tok" sid seq))
    (Call discord_gateway_close ws)
    (Ret (Ok 1)))
(Set r (Call run))
(If (Not (IsOk r)) (Do (P (Cat "P1_ERR: " (ResultError r) "\n")) (Ret 1)))
(P "DISCORD_PHASE1_OK\n")
(Ret 0)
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
    let out = Command::new(&bin).output().unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "phase1 failed: stdout={stdout}, stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(stdout.contains("DISCORD_PHASE1_OK"));

    api_srv.join().unwrap();
    gw_srv.join().unwrap();
    let _ = fs::remove_dir_all(&out_dir);
}

#[test]
fn test_discord_phase2_embed_builder_and_extended_rest() {
    let api_listener = TcpListener::bind("127.0.0.1:0").expect("bind mock phase2 rest");
    let api_port = api_listener.local_addr().unwrap().port();

    let api_srv = thread::spawn(move || {
        for idx in 0..5 {
            let (mut stream, _) = api_listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut req_line = String::new();
            reader.read_line(&mut req_line).unwrap();
            let mut content_len = 0usize;
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap() == 0 || line == "\r\n" {
                    break;
                }
                if let Some(rest) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    content_len = rest.trim().parse().unwrap_or(0);
                }
            }
            let mut body = vec![0u8; content_len];
            if content_len > 0 {
                reader.read_exact(&mut body).unwrap();
            }
            let body_str = String::from_utf8_lossy(&body);
            match idx {
                0 => {
                    assert!(req_line.starts_with("POST /channels/50/messages"));
                    assert!(body_str.contains("Server Status"));
                    assert!(body_str.contains("Uptime"));
                    assert!(body_str.contains("LLIR Bot"));
                    assert!(body_str.contains("https://example.com/thumb.png"));
                }
                1 => assert!(req_line.starts_with("POST /channels/50/typing")),
                2 => assert!(req_line.starts_with("PUT /channels/50/messages/99/reactions/ok/@me")),
                3 => assert!(req_line.starts_with("GET /channels/50/messages?limit=25")),
                4 => {
                    assert!(req_line.starts_with("POST /channels/50/messages/99/threads"));
                    assert!(body_str.contains("Discussion"));
                }
                _ => unreachable!(),
            }
            let resp_body = r#"{"ok":true}"#;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                resp_body.len(),
                resp_body
            );
            let _ = stream.write_all(resp.as_bytes());
        }
    });

    let llirc = env!("CARGO_BIN_EXE_llirc");
    let out_dir = PathBuf::from(format!("target/test_discord_p2_{}", std::process::id()));
    let _ = fs::remove_dir_all(&out_dir);
    fs::create_dir_all(&out_dir).unwrap();
    let abs_out = fs::canonicalize(&out_dir).unwrap();
    let ext = if cfg!(windows) { ".exe" } else { "" };

    let src = abs_out.join("phase2.llir");
    let bin = abs_out.join(format!("phase2{ext}"));
    fs::write(
        &src,
        format!(
            r#"(Import "std/discord.llir")
(Fn run () -> Result
    (Set c (Call discord_client_with_base "tok" "http://127.0.0.1:{api_port}"))
    (Set e (Call discord_embed_new "Server Status" "All systems operational" 5763719))
    (Set e (Call discord_embed_add_field e "Uptime" "99.9%" 1))
    (Set e (Call discord_embed_set_footer e "LLIR Bot" ""))
    (Set e (Call discord_embed_set_thumbnail e "https://example.com/thumb.png"))
    (Set e (Call discord_embed_set_author e "Core" "https://example.com" ""))
    (Try (Call discord_send_embed_obj c "50" e))
    (Try (Call discord_trigger_typing c "50"))
    (Try (Call discord_add_reaction c "50" "99" "ok"))
    (Try (Call discord_list_messages c "50" 25))
    (Try (Call discord_create_thread c "50" "99" "Discussion" 60))
    (Ret (Ok 1)))
(Set r (Call run))
(If (Not (IsOk r)) (Do (P (Cat "P2_ERR: " (ResultError r) "\n")) (Ret 1)))
(P "DISCORD_PHASE2_OK\n")
(Ret 0)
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
    let out = Command::new(&bin).output().unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "phase2 failed: stdout={stdout}, stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(stdout.contains("DISCORD_PHASE2_OK"));

    api_srv.join().unwrap();
    let _ = fs::remove_dir_all(&out_dir);
}

#[test]
fn test_discord_phase3_slash_commands_and_interactions() {
    let api_listener = TcpListener::bind("127.0.0.1:0").expect("bind mock phase3 rest");
    let api_port = api_listener.local_addr().unwrap().port();

    let api_srv = thread::spawn(move || {
        for idx in 0..4 {
            let (mut stream, _) = api_listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut req_line = String::new();
            reader.read_line(&mut req_line).unwrap();
            let mut content_len = 0usize;
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap() == 0 || line == "\r\n" {
                    break;
                }
                if let Some(rest) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    content_len = rest.trim().parse().unwrap_or(0);
                }
            }
            let mut body = vec![0u8; content_len];
            if content_len > 0 {
                reader.read_exact(&mut body).unwrap();
            }
            let body_str = String::from_utf8_lossy(&body);
            match idx {
                0 => {
                    assert!(req_line.starts_with("PUT /applications/111/guilds/222/commands"));
                    assert!(body_str.contains("greet"));
                    assert!(body_str.contains("target"));
                }
                1 => {
                    assert!(req_line.starts_with("POST /interactions/901/tok-xyz/callback"));
                    assert!(body_str.contains("\"type\":4"));
                    assert!(body_str.contains("\"flags\":64"));
                    assert!(body_str.contains("Hello Alice!"));
                }
                2 => {
                    assert!(req_line.starts_with("POST /interactions/901/tok-xyz/callback"));
                    assert!(body_str.contains("\"type\":5"));
                }
                3 => {
                    assert!(req_line.starts_with("POST /webhooks/111/tok-xyz"));
                    assert!(body_str.contains("Followup"));
                }
                _ => unreachable!(),
            }
            let resp_body = r#"{"ok":true}"#;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                resp_body.len(),
                resp_body
            );
            let _ = stream.write_all(resp.as_bytes());
        }
    });

    let llirc = env!("CARGO_BIN_EXE_llirc");
    let out_dir = PathBuf::from(format!("target/test_discord_p3_{}", std::process::id()));
    let _ = fs::remove_dir_all(&out_dir);
    fs::create_dir_all(&out_dir).unwrap();
    let abs_out = fs::canonicalize(&out_dir).unwrap();
    let ext = if cfg!(windows) { ".exe" } else { "" };

    let src = abs_out.join("phase3.llir");
    let bin = abs_out.join(format!("phase3{ext}"));
    fs::write(
        &src,
        format!(
            r#"(Import "std/discord.llir")
(Fn run () -> Result
    (Set c (Call discord_client_with_base "tok" "http://127.0.0.1:{api_port}"))
    (Set cmd (Call discord_cmd_new "greet" "Greet a user"))
    (Set cmd (Call discord_cmd_add_option cmd "target" "Name to greet" (Call discord_opt_string) 1))
    (Try (Call discord_sync_guild_commands c "111" "222" (V cmd)))

    (Set inter "{{\"op\":0,\"t\":\"INTERACTION_CREATE\",\"d\":{{\"id\":\"901\",\"token\":\"tok-xyz\",\"type\":2,\"channel_id\":\"50\",\"member\":{{\"user\":{{\"id\":\"777\"}}}},\"data\":{{\"name\":\"greet\",\"options\":[{{\"name\":\"target\",\"value\":\"Alice\"}}]}}}}}}")
    (If (!= (Call discord_is_chat_input inter) 1) (Ret (Fail "expected chat input")))
    (If (!= (Call discord_is_button inter) 0) (Ret (Fail "unexpected button")))
    (If (Not (EqS (Call discord_interaction_command_name inter) "greet")) (Ret (Fail "bad cmd name")))
    (If (Not (EqS (Call discord_interaction_user_id inter) "777")) (Ret (Fail "bad user id")))
    (Set target_name (Call discord_interaction_option inter "target"))
    (If (Not (EqS target_name "Alice")) (Ret (Fail "bad option")))

    (Set iid (Call discord_interaction_id inter))
    (Set itok (Call discord_interaction_token inter))
    (Try (Call discord_interaction_reply c iid itok (Cat "Hello " target_name "!") 1))
    (Try (Call discord_interaction_defer c iid itok 0))
    (Try (Call discord_interaction_followup c "111" itok "Followup" 1))
    (Ret (Ok 1)))
(Set r (Call run))
(If (Not (IsOk r)) (Do (P (Cat "P3_ERR: " (ResultError r) "\n")) (Ret 1)))
(P "DISCORD_PHASE3_OK\n")
(Ret 0)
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
    let out = Command::new(&bin).output().unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "phase3 failed: stdout={stdout}, stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(stdout.contains("DISCORD_PHASE3_OK"));

    api_srv.join().unwrap();
    let _ = fs::remove_dir_all(&out_dir);
}

#[test]
fn test_discord_phase4_5_components_modals_and_prefix_commands() {
    let api_listener = TcpListener::bind("127.0.0.1:0").expect("bind mock phase4 rest");
    let api_port = api_listener.local_addr().unwrap().port();

    let gw_listener = TcpListener::bind("127.0.0.1:0").expect("bind mock collector gw");
    let gw_port = gw_listener.local_addr().unwrap().port();

    let api_srv = thread::spawn(move || {
        for idx in 0..3 {
            let (mut stream, _) = api_listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut req_line = String::new();
            reader.read_line(&mut req_line).unwrap();
            let mut content_len = 0usize;
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap() == 0 || line == "\r\n" {
                    break;
                }
                if let Some(rest) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    content_len = rest.trim().parse().unwrap_or(0);
                }
            }
            let mut body = vec![0u8; content_len];
            if content_len > 0 {
                reader.read_exact(&mut body).unwrap();
            }
            let body_str = String::from_utf8_lossy(&body);
            match idx {
                0 => {
                    assert!(req_line.starts_with("POST /channels/50/messages"));
                    assert!(body_str.contains("Confirm"));
                    assert!(body_str.contains("confirm_btn"));
                }
                1 => {
                    assert!(req_line.starts_with("POST /interactions/801/tok-btn/callback"));
                    assert!(body_str.contains("\"type\":7"));
                    assert!(body_str.contains("Confirmed!"));
                }
                2 => {
                    assert!(req_line.starts_with("POST /interactions/801/tok-btn/callback"));
                    assert!(body_str.contains("\"type\":9"));
                    assert!(body_str.contains("feedback_modal"));
                }
                _ => unreachable!(),
            }
            let resp_body = r#"{"ok":true}"#;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                resp_body.len(),
                resp_body
            );
            let _ = stream.write_all(resp.as_bytes());
        }
    });

    let gw_srv = thread::spawn(move || {
        let (mut stream, _) = gw_listener.accept().unwrap();
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let mut client_key = String::new();
        loop {
            let mut line = String::new();
            if reader.read_line(&mut line).unwrap() == 0 || line == "\r\n" {
                break;
            }
            if line.to_ascii_lowercase().starts_with("sec-websocket-key:") {
                client_key = line.split_once(':').unwrap().1.trim().to_owned();
            }
        }
        let accept = ws_b64(&ws_sha1(
            format!("{client_key}258EAFA5-E914-47DA-95CA-C5AB0DC85B11").as_bytes(),
        ));
        let hs = format!(
            "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
        );
        stream.write_all(hs.as_bytes()).unwrap();

        let btn_ev = br#"{"op":0,"t":"INTERACTION_CREATE","d":{"id":"801","token":"tok-btn","type":3,"data":{"component_type":2,"custom_id":"confirm_btn"}}}"#;
        let mut f = vec![0x81u8, 126];
        f.extend_from_slice(&(btn_ev.len() as u16).to_be_bytes());
        f.extend_from_slice(btn_ev);
        stream.write_all(&f).unwrap();
        let _ = stream.write_all(&[0x88, 0x00]);
    });

    let llirc = env!("CARGO_BIN_EXE_llirc");
    let out_dir = PathBuf::from(format!("target/test_discord_p45_{}", std::process::id()));
    let _ = fs::remove_dir_all(&out_dir);
    fs::create_dir_all(&out_dir).unwrap();
    let abs_out = fs::canonicalize(&out_dir).unwrap();
    let ext = if cfg!(windows) { ".exe" } else { "" };

    let src = abs_out.join("phase45.llir");
    let bin = abs_out.join(format!("phase45{ext}"));
    fs::write(
        &src,
        format!(
            r#"(Import "std/discord.llir")
(Fn run () -> Result
    (Set c (Call discord_client_with_base "tok" "http://127.0.0.1:{api_port}"))

    ; Phase 4: Builders + send_components
    (Set b1 (Call discord_button "Confirm" "confirm_btn" (Call discord_btn_success) 0))
    (Set opt1 (Call discord_select_option "Fast" "fast" "Low latency"))
    (Set sel (Call discord_string_select "mode_sel" "Choose mode" (V opt1)))
    (Set row1 (Call discord_action_row (V b1)))
    (Set row2 (Call discord_action_row (V sel)))
    (Try (Call discord_send_components c "50" "Pick one:" (V row1 row2)))

    ; Scoped collector over Gateway
    (Set ws_v (Try (Call discord_gateway_connect "ws://127.0.0.1:{gw_port}/")))
    (Set ws (Int ws_v))
    (Set ev_v (Try (Call discord_await_component ws "confirm_btn" 3000)))
    (Set ev (Str ev_v))
    (If (!= (Call discord_is_button ev) 1) (Ret (Fail "expected button")))
    (If (Not (EqS (Call discord_component_custom_id ev) "confirm_btn")) (Ret (Fail "bad cid")))
    (Call discord_gateway_close ws)

    (Set iid (Call discord_interaction_id ev))
    (Set itok (Call discord_interaction_token ev))
    (Try (Call discord_interaction_update c iid itok "Confirmed!" (V)))

    (Set ti (Call discord_text_input "reason" "Reason" 1 "Enter reason" 1))
    (Set mrow (Call discord_action_row (V ti)))
    (Try (Call discord_interaction_send_modal c iid itok "feedback_modal" "Feedback" (V mrow)))

    ; Select menu parsing
    (Set sel_ev "{{\"op\":0,\"t\":\"INTERACTION_CREATE\",\"d\":{{\"id\":\"802\",\"token\":\"t2\",\"type\":3,\"data\":{{\"component_type\":3,\"custom_id\":\"mode_sel\",\"values\":[\"fast\"]}}}}}}")
    (If (!= (Call discord_is_select_menu sel_ev) 1) (Ret (Fail "expected select")))
    (If (Not (EqS (Call discord_component_value sel_ev 0) "fast")) (Ret (Fail "bad select value")))

    ; Phase 5: Prefix commands & cooldowns
    (If (!= (Call discord_has_prefix "!ban @user spam" "!") 1) (Ret (Fail "prefix miss")))
    (If (Not (EqS (Call discord_parse_command_name "!ban @user spam" "!") "ban")) (Ret (Fail "cmd name")))
    (If (Not (EqS (Call discord_parse_command_args "!ban @user spam" "!") "@user spam")) (Ret (Fail "cmd args")))
    (If (Not (EqS (Call discord_parse_command_args "!ping" "!") "")) (Ret (Fail "empty args")))

    (Set cds (M))
    (If (!= (Call discord_cooldown_check cds "u1:ban" 5000) 1) (Ret (Fail "first cd pass")))
    (If (!= (Call discord_cooldown_check cds "u1:ban" 5000) 0) (Ret (Fail "second cd block")))

    (Ret (Ok 1)))
(Set r (Call run))
(If (Not (IsOk r)) (Do (P (Cat "P45_ERR: " (ResultError r) "\n")) (Ret 1)))
(P "DISCORD_PHASE45_OK\n")
(Ret 0)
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
    let out = Command::new(&bin).output().unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "phase45 failed: stdout={stdout}, stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(stdout.contains("DISCORD_PHASE45_OK"));

    api_srv.join().unwrap();
    gw_srv.join().unwrap();
    let _ = fs::remove_dir_all(&out_dir);
}
