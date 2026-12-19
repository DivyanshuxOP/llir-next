use llir_syntax::parser::parse;
use llirc::codegen::Compiler;
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

struct ChildGuard(Child);
impl Drop for ChildGuard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn send_http(port: u16, req: &str) -> String {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect");
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .expect("set timeout");
    stream.write_all(req.as_bytes()).expect("write");
    let mut buf = Vec::new();
    let mut tmp = [0u8; 4096];
    loop {
        match stream.read(&mut tmp) {
            Ok(0) => break,
            Ok(n) => buf.extend_from_slice(&tmp[..n]),
            Err(_) => break,
        }
    }
    String::from_utf8_lossy(&buf).to_string()
}

#[test]
fn test_ev_fast_path_codegen_and_mixed_route_execution() {
    let port = {
        let l = TcpListener::bind("127.0.0.1:0").expect("bind ephemeral port");
        l.local_addr().unwrap().port()
    };
    let source = format!(
        r#"
        (Fn greet ((who Str)) -> Str
            (Ret (Cat "hi-" who)))
        (Serve "127.0.0.1" {port}
            (Route "GET" "/fast"
                (RespHeader "X-Req-Id" (ReqHeader "X-Req-Id"))
                (Resp 200 "text/plain" (Call greet "fast")))
            (Route "GET" "/items/{{id}}"
                (Resp 200 "application/json" (JEnc (M "id" (Param "id")))))
            (Route "GET" "/slow"
                (Sleep 2)
                (Resp 200 "text/plain" "slow-ok")))
    "#
    );
    let program = parse(&source).expect("parse mixed serve");
    let c = Compiler::emit_native_c(&program).expect("emit mixed serve C");
    assert!(c.contains("llir_serve_fast_1"));
    assert!(c.contains("llir_sock_serve_set_fast_handler(llir_serve_fast_1)"));
    assert!(c.contains("return 0;"));
    let fast_start = c.find("static int llir_serve_fast_1").unwrap();
    let fast_end = c[fast_start..].find("\n}\n\n").unwrap() + fast_start;
    assert!(
        c[fast_start..fast_end].contains("llir_sock_resp_header("),
        "RespHeader route must remain in the inline fast handler"
    );

    let c_path = Path::new("target/test_ev_fast_path.c");
    let exe_path = if cfg!(windows) {
        Path::new("target/test_ev_fast_path.exe")
    } else {
        Path::new("target/test_ev_fast_path")
    };
    fs::write(c_path, &c).expect("write C");

    let cc = if cfg!(windows) { "clang" } else { "gcc" };
    let mut cmd = Command::new(cc);
    cmd.args([
        "-std=c11",
        "-Wall",
        "-Wextra",
        "-Werror",
        "-Wno-unused-function",
        "-Wno-unused-but-set-variable",
        "-Wno-parentheses-equality",
        "-O1",
        c_path.to_str().unwrap(),
        "-o",
        exe_path.to_str().unwrap(),
    ]);
    if cfg!(windows) {
        cmd.args(["-lws2_32", "-luser32", "-lgdi32"]);
    } else {
        cmd.args(["-lpthread", "-ldl"]);
    }
    let build = cmd.output().expect("compile fast path server");
    assert!(
        build.status.success(),
        "C compile failed:\n{}",
        String::from_utf8_lossy(&build.stderr)
    );

    let child = Command::new(exe_path)
        .env("LLIR_METRICS", "1")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn server");
    let _guard = ChildGuard(child);

    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if TcpStream::connect(("127.0.0.1", port)).is_ok() {
            break;
        }
        assert!(Instant::now() < deadline, "server failed to listen");
        thread::sleep(Duration::from_millis(25));
    }

    let r_fast = send_http(
        port,
        "GET /fast HTTP/1.1\r\nHost: localhost\r\nX-Req-Id: fast-id\r\nConnection: close\r\n\r\n",
    );
    assert!(
        r_fast.contains("200 OK")
            && r_fast.contains("X-Req-Id: fast-id")
            && r_fast.ends_with("hi-fast"),
        "{r_fast}"
    );

    let r_param = send_http(
        port,
        "GET /items/42 HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    );
    assert!(
        r_param.contains("200 OK") && r_param.contains("\"id\":\"42\""),
        "{r_param}"
    );

    let r_slow = send_http(
        port,
        "GET /slow HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    );
    assert!(
        r_slow.contains("200 OK") && r_slow.ends_with("slow-ok"),
        "{r_slow}"
    );

    let r_404 = send_http(
        port,
        "GET /missing HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    );
    assert!(r_404.contains("404"), "{r_404}");

    let r_metrics = send_http(
        port,
        "GET /_metrics HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    );
    assert!(
        r_metrics.contains("200 OK") && r_metrics.contains("\"requests_total\":4"),
        "{r_metrics}"
    );

    drop(_guard);
    let _ = fs::remove_file(c_path);
    let _ = fs::remove_file(exe_path);
}
