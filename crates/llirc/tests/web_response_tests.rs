use llir_syntax::parser::parse;
use llirc::codegen::{Capabilities, Compiler};
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Child, Command};
use std::time::Duration;

struct ChildGuard(Child);

impl Drop for ChildGuard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn start_server(source: &str, name: &str, envs: &[(&str, &str)]) -> (u16, ChildGuard, PathBuf) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("reserve test port");
    let port = listener.local_addr().unwrap().port();
    drop(listener);

    let program = parse(&source.replace("PORT", &port.to_string())).expect("parse test server");
    let exe = PathBuf::from(format!(
        "target/web_{name}{}",
        if cfg!(windows) { ".exe" } else { "" }
    ));
    fs::create_dir_all("target").expect("create target directory");
    Compiler::compile_to_binary(&program, &exe).expect("compile test server");

    let mut command = Command::new(&exe);
    for (key, value) in envs {
        command.env(key, value);
    }
    let mut child = command.spawn().expect("start test server");
    let addr = format!("127.0.0.1:{port}");
    for _ in 0..200 {
        if TcpStream::connect(&addr).is_ok() {
            return (port, ChildGuard(child), exe);
        }
        if let Some(status) = child.try_wait().expect("check server startup") {
            panic!("server exited before listening: {status}");
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    let _ = child.kill();
    let _ = child.wait();
    panic!("server did not begin listening");
}

#[test]
fn response_header_opcode_has_net_capability_and_type_checks() {
    let valid = parse(r#"(Serve "127.0.0.1" 0 (Route "GET" "/" (RespHeader "X" "y") (Resp 200 "text/plain" "ok")))"#).unwrap();
    let denied = Compiler::emit_native_c_with_caps(&valid, None, Capabilities::none())
        .expect_err("RespHeader requires net capability");
    assert!(denied
        .to_string()
        .contains("Capability 'net' is disabled by --cap"));

    let bad_arity = parse(
        r#"(Serve "127.0.0.1" 0 (Route "GET" "/" (RespHeader "X") (Resp 200 "text/plain" "ok")))"#,
    )
    .unwrap();
    let arity_error =
        Compiler::emit_native_c(&bad_arity).expect_err("bad RespHeader arity rejected");
    assert!(arity_error
        .to_string()
        .contains("expects (RespHeader name value)"));

    let bad_type = parse(r#"(Serve "127.0.0.1" 0 (Route "GET" "/" (RespHeader 1 "y") (Resp 200 "text/plain" "ok")))"#).unwrap();
    let type_error =
        Compiler::emit_native_c(&bad_type).expect_err("non-string header name rejected");
    assert!(type_error
        .to_string()
        .contains("name and value must be Str"));
}

fn read_response(reader: &mut BufReader<&mut TcpStream>) -> Vec<u8> {
    let mut response = Vec::new();
    loop {
        let mut line = Vec::new();
        reader
            .read_until(b'\n', &mut line)
            .expect("read response header");
        assert!(!line.is_empty(), "connection ended before response headers");
        let done = line == b"\r\n";
        response.extend_from_slice(&line);
        if done {
            break;
        }
    }
    let header_end = response.len();
    let header_text = String::from_utf8_lossy(&response);
    let body_len = header_text
        .lines()
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.eq_ignore_ascii_case("content-length")
                .then(|| value.trim().parse::<usize>().ok())
                .flatten()
        })
        .expect("response has Content-Length");
    response.resize(header_end + body_len, 0);
    reader
        .read_exact(&mut response[header_end..])
        .expect("read response body");
    response
}

#[test]
fn response_headers_are_validated_repeated_and_request_scoped() {
    let oversized_header_value = "x".repeat(5000);
    let aggregate_header_value = "y".repeat(4096);
    let routes = r#"
        (Serve "127.0.0.1" PORT
            (Route "GET" "/cookies"
                (Set x (Call http_resp_header "X-Trace" "ok"))
                (Set c1 (Call http_resp_header "Set-Cookie" "a=1; HttpOnly"))
                (Set c2 (Call http_resp_header "Set-Cookie" "b=2; SameSite=Lax"))
                (Resp 200 "text/plain" "ok"))
            (Route "GET" "/plain"
                (Resp 200 "text/plain" "plain"))
            (Route "GET" "/reject"
                (Set bad_name (RespHeader "Bad Name" "x"))
                (Set bad_value (RespHeader "X-Evil" "safe\r\nInjected: yes"))
                (Set reserved (RespHeader "Content-Length" "999"))
                (Resp 200 "text/plain" (Cat (Str bad_name) ":" (Str bad_value) ":" (Str reserved))))
            (Route "GET" "/limit"
                (Set last 1)
                (For i 0 33 (Set last (RespHeader (Cat "X-" (Str i)) "v")))
                (Resp 200 "text/plain" (Str last)))
            (Route "GET" "/oversize"
                (Resp 200 "text/plain" (Str (RespHeader "X-Large" "LARGE_HEADER_VALUE"))))
            (Route "GET" "/aggregate"
                (Set first (RespHeader "X-A" "AGGREGATE_HEADER_VALUE"))
                (Set second (RespHeader "X-B" "AGGREGATE_HEADER_VALUE"))
                (Resp 200 "text/plain" (Cat (Str first) ":" (Str second))))
            (Route "GET" "/file"
                (Set cache (RespHeader "Cache-Control" "public, max-age=60"))
                (RespFile "sample.bin")))
    "#;
    let source = format!(
        "{}\n{}",
        include_str!("../../../std/http.llir"),
        routes
            .replace("LARGE_HEADER_VALUE", &oversized_header_value)
            .replace("AGGREGATE_HEADER_VALUE", &aggregate_header_value)
    );
    let fs_root = std::env::temp_dir().join(format!("llir_web_headers_{}", std::process::id()));
    let _ = fs::remove_dir_all(&fs_root);
    fs::create_dir_all(&fs_root).expect("create response file root");
    fs::write(fs_root.join("sample.bin"), [b'A', 0, b'B']).expect("create binary asset");
    let root_value = fs_root.to_string_lossy().into_owned();
    let (port, _child, exe) = start_server(
        &source,
        "response_headers",
        &[("LLIR_FS_ROOT", root_value.as_str())],
    );
    let addr = format!("127.0.0.1:{port}");
    let mut stream = TcpStream::connect(&addr).expect("connect keep-alive test");
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .expect("set read timeout");
    let mut reader = BufReader::new(&mut stream);

    reader
        .get_mut()
        .write_all(b"GET /cookies HTTP/1.1\r\nHost: localhost\r\nConnection: keep-alive\r\n\r\n")
        .unwrap();
    let first = read_response(&mut reader);
    assert!(first.starts_with(b"HTTP/1.1 200 OK\r\n"));
    assert!(first
        .windows(b"X-Trace: ok\r\n".len())
        .any(|w| w == b"X-Trace: ok\r\n"));
    assert_eq!(
        first
            .windows(b"Set-Cookie:".len())
            .filter(|w| *w == b"Set-Cookie:")
            .count(),
        2,
        "each Set-Cookie must remain its own header"
    );
    let first_cookie = first
        .windows(b"Set-Cookie: a=1; HttpOnly\r\n".len())
        .position(|w| w == b"Set-Cookie: a=1; HttpOnly\r\n")
        .expect("first cookie is present");
    let second_cookie = first
        .windows(b"Set-Cookie: b=2; SameSite=Lax\r\n".len())
        .position(|w| w == b"Set-Cookie: b=2; SameSite=Lax\r\n")
        .expect("second cookie is present");
    assert!(
        first_cookie < second_cookie,
        "custom header order is preserved"
    );

    reader
        .get_mut()
        .write_all(b"GET /plain HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
        .unwrap();
    let second = read_response(&mut reader);
    assert!(second.starts_with(b"HTTP/1.1 200 OK\r\n"));
    assert!(!second.windows(b"X-Trace:".len()).any(|w| w == b"X-Trace:"));
    assert!(!second
        .windows(b"Set-Cookie:".len())
        .any(|w| w == b"Set-Cookie:"));

    let reject = request_close(port, "/reject");
    assert!(reject.starts_with(b"HTTP/1.1 200 OK\r\n"));
    assert!(!reject
        .windows(b"Injected: yes".len())
        .any(|w| w == b"Injected: yes"));
    assert!(
        reject.ends_with(b"0:0:0"),
        "rejected headers return 0: {reject:?}"
    );

    let limited = request_close(port, "/limit");
    assert!(limited.starts_with(b"HTTP/1.1 200 OK\r\n"));
    let accepted_custom_headers = (0..33)
        .filter(|i| {
            let header = format!("\r\nX-{i}:");
            limited
                .windows(header.len())
                .any(|window| window == header.as_bytes())
        })
        .count();
    assert_eq!(accepted_custom_headers, 32, "header count is bounded");
    assert!(
        limited.ends_with(b"0"),
        "the 33rd header is rejected: {limited:?}"
    );
    let oversize = request_close(port, "/oversize");
    assert!(
        oversize.ends_with(b"0"),
        "oversize value is rejected: {oversize:?}"
    );
    let aggregate = request_close(port, "/aggregate");
    assert!(
        aggregate.ends_with(b"1:0"),
        "aggregate byte limit is enforced: tail={:?}",
        &aggregate[aggregate.len().saturating_sub(20)..]
    );
    let file = request_close(port, "/file");
    assert!(file
        .windows(b"Cache-Control: public, max-age=60\r\n".len())
        .any(|w| w == b"Cache-Control: public, max-age=60\r\n"));
    let body_start = file.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
    assert_eq!(&file[body_start..], &[b'A', 0, b'B']);
    let _ = fs::remove_file(exe);
    let _ = fs::remove_dir_all(fs_root);
}

fn request_close(port: u16, path: &str) -> Vec<u8> {
    let mut stream = TcpStream::connect(format!("127.0.0.1:{port}")).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .expect("set read timeout");
    write!(
        stream,
        "GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    let mut response = Vec::new();
    stream.read_to_end(&mut response).expect("read response");
    response
}

#[test]
fn standalone_c_response_header_builds_with_strict_sanitizers_and_runs() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("reserve standalone port");
    let port = listener.local_addr().unwrap().port();
    drop(listener);

    let source = format!(
        r#"(Serve "127.0.0.1" {port}
            (Route "GET" "/" 
                (RespHeader "X-Standalone" "ok")
                (Resp 200 "text/plain" "standalone")))"#
    );
    let program = parse(&source).expect("parse standalone response-header server");
    let c_path = PathBuf::from("target/web_response_header_standalone.c");
    let exe_path = PathBuf::from(format!(
        "target/web_response_header_standalone{}",
        if cfg!(windows) { ".exe" } else { "" }
    ));
    fs::create_dir_all("target").expect("create target directory");
    fs::write(
        &c_path,
        Compiler::emit_native_c(&program).expect("emit standalone C"),
    )
    .expect("write standalone C");

    let compiler = if cfg!(windows) { "clang" } else { "gcc" };
    let mut command = Command::new(compiler);
    command.args([
        "-std=c11",
        "-Wall",
        "-Wextra",
        "-Werror",
        "-Wno-unused-function",
        "-O1",
        "-g",
        "-fsanitize=address,undefined",
    ]);
    command.arg(&c_path).arg("-o").arg(&exe_path);
    if cfg!(windows) {
        command.args(["-lws2_32", "-luser32", "-lgdi32"]);
    } else {
        command.args(["-lpthread", "-ldl"]);
    }
    let build = command.output().expect("run strict standalone C compiler");
    assert!(
        build.status.success(),
        "strict standalone C build failed:\n{}",
        String::from_utf8_lossy(&build.stderr)
    );

    let child = start_server_binary(&exe_path, port);
    let response = request_close(port, "/");
    assert!(response.starts_with(b"HTTP/1.1 200 OK\r\n"));
    assert!(response
        .windows(b"X-Standalone: ok\r\n".len())
        .any(|window| window == b"X-Standalone: ok\r\n"));
    drop(child);
    let _ = fs::remove_file(exe_path);
    let _ = fs::remove_file(c_path);
}

fn start_server_binary(exe: &PathBuf, port: u16) -> ChildGuard {
    let mut child = Command::new(exe).spawn().expect("start standalone server");
    let addr = format!("127.0.0.1:{port}");
    for _ in 0..200 {
        if TcpStream::connect(&addr).is_ok() {
            return ChildGuard(child);
        }
        if let Some(status) = child.try_wait().expect("check standalone startup") {
            panic!("standalone server exited before listening: {status}");
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    let _ = child.kill();
    let _ = child.wait();
    panic!("standalone server did not begin listening");
}
