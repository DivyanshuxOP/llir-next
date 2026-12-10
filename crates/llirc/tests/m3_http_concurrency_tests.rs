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
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    stream.write_all(req.as_bytes()).unwrap();
    let mut buf = String::new();
    let _ = stream.read_to_string(&mut buf);
    buf
}

#[test]
fn test_m3_std_http_server_wrappers_end_to_end() {
    let port = free_port();
    let dir = PathBuf::from(format!("target/test_m3_http_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    let app = dir.join("server.llir");
    let exe = dir.join(if cfg!(windows) {
        "server.exe"
    } else {
        "server"
    });
    fs::write(
        &app,
        format!(
            r#"(Import "std/http.llir")

(Serve "127.0.0.1" {port}
    (Route "GET" "/echo"
        (Set m (Call http_method))
        (Set p (Call http_path))
        (Set q (Call http_query "q"))
        (Set h (Call http_header "x-test"))
        (Call http_json_val 200 (M "method" m "path" p "q" q "hdr" h)))
    (Route "POST" "/json"
        (Set parsed (Call http_body_json))
        (If (Not (IsOk parsed))
            (Call http_bad_request (ResultError parsed))
            (Call http_json_val 200 (M "ok" 1 "body" (ResultValue parsed)))))
    (Route "GET" "/unauth"
        (Call http_unauthorized "nope"))
    (Route "GET" "/boom"
        (Call http_internal_err "fail"))
    (Route "*" "/*"
        (Call http_not_found "missing")))
"#
        ),
    )
    .unwrap();

    let build = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .args([
            app.to_str().unwrap(),
            "--cap=net",
            "-o",
            exe.to_str().unwrap(),
        ])
        .output()
        .expect("compile m3 http server");
    assert!(
        build.status.success(),
        "build failed: {}",
        String::from_utf8_lossy(&build.stderr)
    );

    let mut child = Command::new(&exe).spawn().expect("spawn m3 http server");

    let r1 = send_http(
        port,
        "GET /echo?q=hi HTTP/1.1\r\nHost: localhost\r\nX-Test: val1\r\nConnection: close\r\n\r\n",
    );
    assert!(r1.contains("200 OK"), "r1={r1}");
    assert!(r1.contains("\"method\":\"GET\""), "r1={r1}");
    assert!(r1.contains("\"q\":\"hi\""), "r1={r1}");
    assert!(r1.contains("\"hdr\":\"val1\""), "r1={r1}");

    let r2 = send_http(
        port,
        "POST /json HTTP/1.1\r\nHost: localhost\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
    );
    assert!(r2.contains("400 Bad Request"), "r2={r2}");
    assert!(r2.contains("empty request body"), "r2={r2}");

    let body = "{\"a\":7}";
    let r3 = send_http(
        port,
        &format!(
            "POST /json HTTP/1.1\r\nHost: localhost\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        ),
    );
    assert!(r3.contains("200 OK"), "r3={r3}");
    assert!(r3.contains("\"ok\":1"), "r3={r3}");

    let r4 = send_http(
        port,
        "GET /unauth HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    );
    assert!(r4.contains("401 Unauthorized"), "r4={r4}");

    let r5 = send_http(
        port,
        "GET /boom HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    );
    assert!(r5.contains("500 Internal Server Error"), "r5={r5}");

    let _ = child.kill();
    let _ = child.wait();
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_m3_concurrency_and_ffi_standalone_c_asan_ubsan() {
    let dir = PathBuf::from(format!("target/test_m3_asan_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    let lib_name = if cfg!(windows) {
        "ucrtbase.dll"
    } else {
        "libc.so.6"
    };
    let src = format!(
        r#"(Import "std/sync.llir")
(Import "std/channel.llir")
(Import "std/task.llir")
(Import "std/ffi.llir")

(Fn run_ffi () -> Result
    (Set lib (Try (Call ffi_open "{lib_name}")))
    (Set fn_strlen (Try (Call ffi_sym lib "strlen")))
    (Set slen_dyn (Try (Call ffi_call1 fn_strlen "m3_asan")))
    (Set slen (Int slen_dyn))
    (Call ffi_close lib)
    (If (!= slen 7) (Ret (Fail "strlen mismatch")))
    (Ret (Ok 1)))

(Set mu (Call sync_mutex_new))
(Set ch_res (Call chan_new 4))
(If (Not (IsOk ch_res)) (Ret 1))
(Set ch (ResultValue ch_res))
(Set total 0)

(T
    (Call sync_lock mu)
    (Set total (+ total 10))
    (Call sync_unlock mu)
    (Set r1 (Call chan_send ch "msg1"))
    (If (Not (IsOk r1)) (P "send_err\n")))

(T
    (Call sync_lock mu)
    (Set total (+ total 20))
    (Call sync_unlock mu)
    (Set r2 (Call chan_send ch "msg2"))
    (If (Not (IsOk r2)) (P "send_err\n")))

(Call task_wait_all)
(Set v1_res (Call chan_recv ch))
(If (Not (IsOk v1_res)) (Ret 2))
(Set v2_res (Call chan_recv ch))
(If (Not (IsOk v2_res)) (Ret 3))
(Call chan_close ch)
(Call chan_drop ch)
(Call sync_mutex_drop mu)
(If (!= total 30) (Ret 4))

(Set ffi_res (Call run_ffi))
(If (Not (IsOk ffi_res))
    (Do
        (P (Str (ResultError ffi_res)))
        (Ret 5)))
(P "M3_ASAN_OK\n")
(Ret 0)
"#
    );

    let llir_path = dir.join("m3_asan.llir");
    let c_path = dir.join("m3_asan.c");
    let exe_path = dir.join(if cfg!(windows) {
        "m3_asan.exe"
    } else {
        "m3_asan"
    });
    fs::write(&llir_path, &src).unwrap();

    let emit = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .args([
            llir_path.to_str().unwrap(),
            "-c",
            "-o",
            c_path.to_str().unwrap(),
        ])
        .output()
        .expect("emit standalone C");
    assert!(
        emit.status.success(),
        "llirc -c failed: {}",
        String::from_utf8_lossy(&emit.stderr)
    );

    let compiler = if cfg!(windows) { "clang" } else { "gcc" };
    let mut cmd = Command::new(compiler);
    cmd.args([
        "-std=c11",
        "-Wall",
        "-Wextra",
        "-Wno-unused-function",
        "-Werror",
        "-O1",
        "-g",
        "-fsanitize=address,undefined",
        c_path.to_str().unwrap(),
        "-o",
        exe_path.to_str().unwrap(),
    ]);
    if cfg!(windows) {
        cmd.args(["-lws2_32", "-luser32", "-lgdi32"]);
    } else {
        cmd.args(["-lpthread", "-ldl"]);
    }
    let cc = cmd.output().expect("compile standalone C with ASan+UBSan");
    assert!(
        cc.status.success(),
        "C compile failed: {}",
        String::from_utf8_lossy(&cc.stderr)
    );

    let run = Command::new(&exe_path).output().expect("run ASan binary");
    let stdout = String::from_utf8_lossy(&run.stdout);
    let stderr = String::from_utf8_lossy(&run.stderr);
    let _ = fs::remove_dir_all(&dir);
    assert!(
        run.status.success(),
        "ASan run failed: stdout={stdout}, stderr={stderr}"
    );
    assert!(stdout.contains("M3_ASAN_OK"), "stdout={stdout}");
}
