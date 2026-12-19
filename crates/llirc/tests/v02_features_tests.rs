use llir_syntax::parser::parse;
use llirc::codegen::Compiler;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::Command;
use std::thread;
use std::time::Duration;

#[test]
fn test_v02_dynamic_strings_vectors_maps_and_json() {
    let src = r#"
        (Set s (Cat "Hello " "LLIR " (Str 2026)))
        (If (And (EqS s "Hello LLIR 2026") (Has s "LLIR"))
            (P (Cat s "\n"))
            (Ret 1))

        (Vec nums)
        (Push nums 10)
        (Push nums 20)
        (VSet nums 0 99)
        (If (!= (VLen nums) 2) (Ret 2))
        (If (!= (VGet nums 0) 99) (Ret 3))

        (Map cfg)
        (MSet cfg "host" "test-host")
        (If (Not (EqS (MGet cfg "host") "test-host")) (Ret 4))
        (MDel cfg "host")
        (If (!= (Len (MGet cfg "host")) 0) (Ret 5))

        (Set payload "{\"data\":{\"Media\":{\"title\":\"Mushoku\"}}}")
        (Set title (JGet payload "data.Media.title"))
        (If (Not (EqS title "Mushoku")) (Ret 6))

        (P (Cat "title=" title "\n"))
        (Ret (% 47 10))
    "#;

    let prog = parse(src).expect("Failed to parse v0.2 program");
    let out_exe = Path::new("target/test_v02_stdlib.exe");
    Compiler::compile_to_binary(&prog, out_exe).expect("Failed to compile v0.2 program");

    let output = Command::new(out_exe)
        .output()
        .expect("Failed to run compiled v0.2 binary");
    let _ = std::fs::remove_file(out_exe);

    assert_eq!(
        output.status.code(),
        Some(7),
        "Expected exit code 47 % 10 == 7"
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("Hello LLIR 2026"));
    assert!(stdout.contains("title=Mushoku"));
}

#[test]
fn test_v02_http_router_e2e() {
    let port_listener = TcpListener::bind("127.0.0.1:0").expect("reserve HTTP router port");
    let port = port_listener.local_addr().unwrap().port();
    drop(port_listener);
    let src = format!(
        r#"
        (S)
        (B last "127.0.0.1" {})
        (L last)
        (A last client)
        (ReadReq client)
        (If (And (EqS (ReqMethod) "GET") (EqS (ReqPath) "/health"))
            (Resp client 200 "application/json" "{{\"status\":\"ok\",\"v\":\"0.2\"}}")
            (Resp client 404 "text/plain" "not found"))
        (C last)
        (Ret 0)
    "#,
        port
    );

    let prog = parse(&src).expect("Failed to parse HTTP router");
    let out_exe = Path::new("target/test_v02_http_router.exe");
    Compiler::compile_to_binary(&prog, out_exe).expect("Failed to compile HTTP router");

    let mut child = Command::new(out_exe)
        .spawn()
        .expect("Failed to spawn HTTP router");

    // This server handles one request, then exits. Send the actual request
    // during readiness so a wrong-port listener cannot make child.wait hang.
    let mut response = String::new();
    let addr = format!("127.0.0.1:{port}");
    for _ in 0..40 {
        if let Ok(mut stream) = TcpStream::connect(&addr) {
            stream
                .set_read_timeout(Some(Duration::from_secs(2)))
                .expect("set HTTP router response timeout");
            let _ = stream.write_all(b"GET /health?verbose=1 HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n");
            let _ = stream.read_to_string(&mut response);
            if !response.is_empty() {
                break;
            }
        }
        thread::sleep(Duration::from_millis(50));
    }

    if response.is_empty() {
        let _ = child.kill();
    }
    let status = child.wait().expect("Failed waiting on HTTP router");
    let _ = std::fs::remove_file(out_exe);

    assert!(status.success(), "HTTP router process exited abnormally");
    assert!(
        response.contains("200 OK"),
        "Unexpected HTTP response: {}",
        response
    );
    assert!(
        response.contains("{\"status\":\"ok\",\"v\":\"0.2\"}"),
        "Missing JSON payload in response: {}",
        response
    );
}

#[test]
fn test_v02_emitted_c_passes_clang_asan_ubsan() {
    let src = r#"
        (Set s (Cat "alpha-" (Str 123)))
        (Vec v)
        (Push v 10)
        (Push v 20)
        (Map m)
        (MSet m "k" (JGet "{\"k\":\"val\"}" "k"))
        (If (And (EqS (MGet m "k") "val") (== (VGet v 1) 20))
            (Ret 0)
            (Ret 1))
    "#;

    let prog = parse(src).unwrap();
    let c_code = Compiler::emit_native_c(&prog).unwrap();
    let _ = std::fs::create_dir_all("target");
    let c_path = Path::new("target/test_v02_san.c");
    let exe_path = Path::new("target/test_v02_san.exe");
    std::fs::write(c_path, c_code).unwrap();

    let compiler = if cfg!(windows) { "clang" } else { "gcc" };
    let mut cmd = Command::new(compiler);
    cmd.args([
        "-std=c11",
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
        cmd.arg("-lpthread");
    }

    let build = cmd.output().expect("Failed to invoke sanitizer compiler");
    assert!(
        build.status.success(),
        "Sanitizer compile failed: {}",
        String::from_utf8_lossy(&build.stderr)
    );

    let run = Command::new(exe_path)
        .output()
        .expect("Failed to run sanitizer binary");
    let _ = std::fs::remove_file(c_path);
    let _ = std::fs::remove_file(exe_path);

    assert!(
        run.status.success(),
        "Sanitizer run failed (ASan/UBSan caught an error): {}",
        String::from_utf8_lossy(&run.stderr)
    );
}

#[test]
fn test_v02_loop_scratch_reset_no_leak() {
    let src = r#"
        (Set i 0)
        (Set s "init")
        (While (< i 5000)
            (Set s (Cat "item-" (Str i)))
            (Set i (+ i 1)))
        (If (EqS s "item-4999") (Ret 0) (Ret 1))
    "#;
    let prog = parse(src).unwrap();
    let c_code = Compiler::emit_native_c(&prog).unwrap();
    assert!(
        c_code.contains("llir_scratch_reset()"),
        "While loop must reset scratch arena"
    );

    let out_exe = Path::new("target/test_v02_loop_reset.exe");
    Compiler::compile_to_binary(&prog, out_exe).expect("Failed to compile loop reset test");
    let run = Command::new(out_exe)
        .output()
        .expect("Failed to run loop reset binary");
    let _ = std::fs::remove_file(out_exe);
    assert!(run.status.success(), "Loop string overwrite test failed");
}

#[test]
fn test_v02_typed_fn_floats_strings_time_json_and_collections() {
    let src = r#"
        (Fn make_greeting (name count)
            (Ret (Cat "hi " (Trim name) ":" (Str count))))

        (Fn calc_ratio (a b)
            (Ret (Round (/ a b) 2)))

        (Fn fail_if_zero (x)
            (If (== x 0) (Ret 1))
            (Ret 0))

        (If (!= (Call fail_if_zero 5) 0) (Ret 1))

        (Set g (Call make_greeting "  test-host  " 3))
        (If (Not (EqS g "hi test-host:3")) (Ret 2))

        (Set ratio (Call calc_ratio 7.0 2.0))
        (If (Not (EqS (Str ratio) "3.5")) (Ret 3))

        (Set txt (Rep (Lower "  Hello-LLIR! ") "llir" "world"))
        (Set sub (Sub (Trim txt) 6 5))
        (If (Not (EqS sub "world")) (Ret 4))
        (If (Not (And (Starts sub "wo") (Ends sub "ld"))) (Ret 5))
        (If (!= (Idx "abcdef" "de") 3) (Ret 6))
        (If (Not (EqS (UrlEnc "a b!") "a%20b%21")) (Ret 7))

        (Set csv "one,two,three")
        (Set parts (Split csv ","))
        (If (!= (VLen parts) 3) (Ret 8))
        (If (Not (EqS (Join parts "|") "one|two|three")) (Ret 9))
        (Set ws (Words "  alpha   beta\tgamma "))
        (If (!= (VLen ws) 3) (Ret 10))

        (Set obj (M "k" "v" "n" 42 "arr" (V 10 20 30)))
        (If (!= (MHas obj "k") 1) (Ret 11))
        (If (!= (VLen (MKeys obj)) 3) (Ret 12))
        (Set js (JEnc obj))
        (Set dec (JDec js))
        (If (!= (Int (JGet dec "n")) 42) (Ret 13))
        (If (!= (Int (JGet dec "arr.1")) 20) (Ret 14))
        (Set total 0)
        (Each el (JPath dec "arr")
            (Set total (+ total (Int el))))
        (If (!= total 60) (Ret 15))

        (Set ep (TParse "2026-11-29T00:00:00Z"))
        (Set ist (TFmt ep "%Y-%m-%d %H:%M" "IST"))
        (If (Not (EqS ist "2026-11-29 05:30")) (Ret 16))
        (If (< (Epoch) 1700000000) (Ret 17))
        (If (Not (EqS (Env "LLIR_MISSING_ENV_XYZ" "ok") "ok")) (Ret 18))

        (Set tier (If (> (Int "10") 5) "high" "low"))
        (If (Not (EqS tier "high")) (Ret 19))

        (P "V02_ALL_FEATURES_OK\n")
        (Ret 0)
    "#;

    let prog = parse(src).expect("Failed to parse comprehensive v0.2 program");
    let c_code = Compiler::emit_native_c(&prog).expect("Failed to emit C");
    let _ = std::fs::create_dir_all("target");
    let c_path = Path::new("target/test_v02_full_san.c");
    let exe_path = Path::new("target/test_v02_full_san.exe");
    std::fs::write(c_path, c_code).unwrap();

    let compiler = if cfg!(windows) { "clang" } else { "gcc" };
    let mut cmd = Command::new(compiler);
    cmd.args([
        "-std=c11",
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
    let build = cmd.output().expect("Failed compiling ASan parity test");
    assert!(
        build.status.success(),
        "ASan build failed: {}",
        String::from_utf8_lossy(&build.stderr)
    );
    let run = Command::new(exe_path)
        .output()
        .expect("Failed running ASan parity test");
    let _ = std::fs::remove_file(c_path);
    let _ = std::fs::remove_file(exe_path);
    assert!(
        run.status.success(),
        "ASan run failed ({:?}): {}",
        run.status.code(),
        String::from_utf8_lossy(&run.stderr)
    );
    assert!(String::from_utf8_lossy(&run.stdout).contains("V02_ALL_FEATURES_OK"));
}

#[test]
fn test_v02_json_string_encoder_escapes_controls_and_preserves_utf8() {
    let src = r#"
        (Set decoded (JDec "{\"s\":\"plain\\u0001line\\n\\t\\\\\\\"é🙂\"}"))
        (Set encoded (JEnc decoded))
        (If (Not (EqS encoded "{\"s\":\"plain\\u0001line\\n\\t\\\\\\\"é🙂\"}")) (Ret 1))
        (P "JSON_STRING_ENCODING_OK\n")
        (Ret 0)
    "#;

    let prog = parse(src).expect("Failed to parse JSON string encoder test");
    let out_exe = Path::new("target/test_v02_json_string_encoding.exe");
    Compiler::compile_to_binary(&prog, out_exe)
        .expect("Failed to compile JSON string encoder test");

    let output = Command::new(out_exe)
        .output()
        .expect("Failed to run JSON string encoder test");
    let _ = std::fs::remove_file(out_exe);

    assert!(
        output.status.success(),
        "JSON string escaping/UTF-8 test failed with {:?}: {}",
        output.status.code(),
        String::from_utf8_lossy(&output.stdout)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("JSON_STRING_ENCODING_OK"));
}

#[test]
fn test_v02_serve_routes_params_headers_and_auth() {
    let src = r#"
        (Fn require_auth ()
            (If (Not (EqS (ReqHeader "x-api-key") "secret-key"))
                (Do
                    (Resp 401 "application/json" "{\"error\":\"unauthorized\"}")
                    (Ret 0)))
            (Ret 1))

        (Serve "127.0.0.1" PORT
            (Route "GET" "/health"
                (Resp 200 "application/json" (JEnc (M "status" "ok"))))
            (Route "POST" "/notes/{id}"
                (If (Not (Call require_auth)) (Ret))
                (Set body (JDec (ReqBody)))
                (Resp 200 "application/json"
                    (JEnc (M "id" (Param "id") "tag" (ReqQuery "tag") "msg" (JGet body "msg"))))))
    "#;

    let port_listener = TcpListener::bind("127.0.0.1:0").expect("reserve ephemeral Serve port");
    let port = port_listener.local_addr().unwrap().port();
    drop(port_listener);
    let src = src.replace("PORT", &port.to_string());
    let prog = parse(&src).expect("Failed to parse Serve server");
    let out_exe = Path::new("target/test_v02_serve_e2e.exe");
    Compiler::compile_to_binary(&prog, out_exe).expect("Failed to compile Serve server");

    struct ChildGuard(std::process::Child);
    impl Drop for ChildGuard {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    let child = ChildGuard(
        Command::new(out_exe)
            .spawn()
            .expect("Failed spawning Serve"),
    );

    let send_req = |raw: &str| -> String {
        for _ in 0..25 {
            if let Ok(mut s) = TcpStream::connect(format!("127.0.0.1:{}", port)) {
                let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
                if s.write_all(raw.as_bytes()).is_err() {
                    thread::sleep(Duration::from_millis(40));
                    continue;
                }
                let mut resp = String::new();
                let _ = s.read_to_string(&mut resp);
                if !resp.is_empty() {
                    return resp;
                }
            }
            thread::sleep(Duration::from_millis(40));
        }
        String::new()
    };

    let r_health = send_req("GET /health HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n");
    assert!(
        r_health.contains("200 OK") && r_health.contains("\"status\":\"ok\""),
        "r_health={}",
        r_health
    );

    let r_unauth = send_req("POST /notes/42?tag=work HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 15\r\n\r\n{\"msg\":\"hello\"}");
    assert!(
        r_unauth.contains("401 Unauthorized"),
        "r_unauth={}",
        r_unauth
    );

    let r_ok = send_req("POST /notes/42?tag=work HTTP/1.1\r\nHost: 127.0.0.1\r\nX-API-Key: secret-key\r\nContent-Length: 15\r\n\r\n{\"msg\":\"hello\"}");
    assert!(
        r_ok.contains("200 OK")
            && r_ok.contains("\"id\":\"42\"")
            && r_ok.contains("\"tag\":\"work\"")
            && r_ok.contains("\"msg\":\"hello\""),
        "r_ok={}",
        r_ok
    );

    let r_404 = send_req("GET /unknown HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n");
    assert!(r_404.contains("404 Not Found"), "r_404={}", r_404);

    drop(child);
    let _ = std::fs::remove_file(out_exe);
}

#[test]
fn test_v02_sqlite_params_and_native_win32_ui_compile() {
    // 1. Parameterized SQLite injection safety e2e (uses sqlite3.exe on Windows or libsqlite3.so on Linux)
    let db_path = std::env::temp_dir().join(format!("llir_sql_test_{}.db", std::process::id()));
    let _ = std::fs::remove_file(&db_path);
    let db_str = db_path.to_str().unwrap().replace('\\', "/");

    let sql_src = format!(
        r#"
        (SQLExec "{db}" "CREATE TABLE IF NOT EXISTS notes(id INTEGER PRIMARY KEY AUTOINCREMENT, body TEXT, prio INT)")
        (SQLExec "{db}" "INSERT INTO notes(body, prio) VALUES(?, ?)" "O'Reilly; DROP TABLE notes;--" 7)
        (Set nid (SQLId))
        (Set rows (JDec (SQL "{db}" "SELECT id, body, prio FROM notes WHERE id = ?" nid)))
        (If (!= (VLen (JPath (SQL "{db}" "SELECT id, body, prio FROM notes WHERE id = ?" nid) "")) 1) (Ret 1))
        (If (!= (Int (JGet rows "0.prio")) 7) (Ret 2))
        (If (Not (Has (JGet rows "0.body") "O'Reilly")) (Ret 3))
        (P "SQL_PARAM_OK\n")
        (Ret 0)
        "#,
        db = db_str
    );

    let sql_prog = parse(&sql_src).expect("Failed to parse SQL program");
    let sql_exe = Path::new("target/test_v02_sql_e2e.exe");
    Compiler::compile_to_binary(&sql_prog, sql_exe).expect("Failed to compile SQL program");
    let sql_run = Command::new(sql_exe)
        .output()
        .expect("Failed running SQL binary");
    let _ = std::fs::remove_file(sql_exe);
    let _ = std::fs::remove_file(&db_path);
    assert!(
        sql_run.status.success(),
        "SQL test failed ({:?}): {}",
        sql_run.status.code(),
        String::from_utf8_lossy(&sql_run.stdout)
    );
    assert!(String::from_utf8_lossy(&sql_run.stdout).contains("SQL_PARAM_OK"));

    // 2. Native Win32 Desktop Widgets compilation check (Electron Alternative)
    let ui_src = r#"
        (Set clicks 0)
        (Win "LLIR Desktop Widgets" 480 340
            (UILabel status_lbl "Ready" 16 14 440 22)
            (UIInput name_in "LLIR" 16 44 330 26)
            (UICheck fast_chk "Fast mode" 1 16 78 140 22)
            (UIButton "Greet" 358 44 98 26
                (Set clicks (+ clicks 1))
                (Set who (UIGet name_in))
                (UISet status_lbl (Cat "Hello " who " (#" (Str clicks) ") checked=" (Str (UIChecked fast_chk))))
                (UIAdd log_list (UIGet status_lbl)))
            (UIButton "Clear" 358 78 98 24
                (UIClear log_list)
                (UISet status_lbl "Cleared")
                (UIEnable name_in 1))
            (UIText notes_txt "Multiline notes" 16 108 440 80)
            (UIList log_list 16 196 440 110))
    "#;
    let ui_prog = parse(ui_src).expect("Failed to parse Win32 UI widgets program");
    let ui_exe = Path::new("target/test_v02_win32_ui.exe");
    Compiler::compile_to_binary_opts(&ui_prog, ui_exe, llirc::codegen::OptLevel::Release, true)
        .expect("Failed to compile Win32 UI widgets binary");
    let meta = std::fs::metadata(ui_exe).expect("Missing compiled UI binary");
    assert!(
        meta.len() > 0 && meta.len() < 100_000,
        "UI exe unexpected size: {}",
        meta.len()
    );
    let _ = std::fs::remove_file(ui_exe);
}

#[test]
fn test_v02_new_examples_compile_cleanly() {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let examples_dir = manifest_dir
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("examples");
    for name in [
        "cron_job.llir",
        "webhook_relay.llir",
        "sqlite_dashboard.llir",
        "port_scanner.llir",
        "gpu_compute.llir",
    ] {
        let src_path = examples_dir.join(name);
        let src = std::fs::read_to_string(&src_path)
            .unwrap_or_else(|e| panic!("Failed reading {}: {}", src_path.display(), e));
        let (prog, spans) = llir_syntax::parser::parse_with_spans(&src)
            .unwrap_or_else(|e| panic!("Failed parsing {}: {}", name, e));
        let out_bin =
            Path::new("target").join(format!("test_ex_{}.exe", name.trim_end_matches(".llir")));
        Compiler::compile_to_binary_spanned(
            &prog,
            Some(&spans),
            &out_bin,
            llirc::codegen::OptLevel::FastCompile,
            false,
        )
        .unwrap_or_else(|e| panic!("Failed compiling {}: {}", name, e));
        assert!(
            out_bin.exists(),
            "Missing compiled example {}",
            out_bin.display()
        );
        let _ = std::fs::remove_file(out_bin);
    }
}

#[test]
fn test_v03_import_break_continue_files_and_crypto() {
    let dir = std::env::temp_dir().join(format!("llir_imp_test_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    std::fs::write(
        dir.join("helper.llir"),
        r#"(Fn sum_odd_skip (n)
            (Set acc 0)
            (For i 0 n
                (If (== (% i 2) 0) (Continue))
                (If (> i 7) (Break))
                (Set acc (+ acc i)))
            (Ret acc))"#,
    )
    .unwrap();

    let sub_dir = dir.join("sub").to_str().unwrap().replace('\\', "/");
    let main_path = dir.join("main.llir");
    std::fs::write(
        &main_path,
        format!(
            r#"
            (Import "helper.llir")
            (Set s (Call sum_odd_skip 20))
            (If (!= s 16) (Ret 1))

            (Mkdir "{sub}")
            (FW "{sub}/a.txt" "hello ")
            (FA "{sub}/a.txt" "world")
            (If (!= (FE "{sub}/a.txt") 1) (Ret 2))
            (If (Not (EqS (FR "{sub}/a.txt") "hello world")) (Ret 3))
            (Set entries (Dir "{sub}"))
            (If (Not (EqS (Str (VGet entries 0)) "a.txt")) (Ret 4))

            (Set h1 (SHA256 "abc"))
            (If (Not (EqS h1 "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")) (Ret 5))
            (Set h2 (HMAC "key" "The quick brown fox jumps over the lazy dog"))
            (If (Not (EqS h2 "f7bc83f430538424b13298e6aa6fb143ef4d59a14946175997479dbc2d1a3cd8")) (Ret 6))
            (P "V03_CORE_OK\n")
            (Ret 0)
            "#,
            sub = sub_dir
        ),
    )
    .unwrap();

    let (prog, spans) =
        llir_syntax::parser::parse_file_with_spans(&main_path).expect("Import parse failed");
    let exe = dir.join("imp_test.exe");
    Compiler::compile_to_binary_spanned(
        &prog,
        Some(&spans),
        &exe,
        llirc::codegen::OptLevel::FastCompile,
        false,
    )
    .expect("Import compile failed");
    let out = Command::new(&exe)
        .output()
        .expect("Failed running imp_test");
    assert!(
        out.status.success(),
        "V03 core failed ({:?}): {}",
        out.status.code(),
        String::from_utf8_lossy(&out.stdout)
    );
    assert!(String::from_utf8_lossy(&out.stdout).contains("V03_CORE_OK"));

    // Circular import check
    std::fs::write(dir.join("cyc_a.llir"), "(Import \"cyc_b.llir\")").unwrap();
    std::fs::write(dir.join("cyc_b.llir"), "(Import \"cyc_a.llir\")").unwrap();
    let cyc_err = llir_syntax::parser::parse_file_with_spans(&dir.join("cyc_a.llir"))
        .unwrap_err()
        .to_string();
    assert!(cyc_err.contains("Circular Import"), "got: {}", cyc_err);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_v03_concurrent_serve_route_isolation_and_inproc_http() {
    let port_listener = TcpListener::bind("127.0.0.1:0").expect("reserve concurrent Serve port");
    let port = port_listener.local_addr().unwrap().port();
    drop(port_listener);
    // Two routes reuse the same local name `rows` with DIFFERENT types (Dyn vs Str),
    // proving route scope isolation + concurrent worker handling + in-process HTTP client.
    let srv_src = format!(
        r#"
        (Serve "127.0.0.1" {}
            (Route "GET" "/dyn"
                (Set rows (JDec "[10,20]"))
                (Resp 200 "application/json" (JEnc (M "len" (VLen rows)))))
            (Route "GET" "/str"
                (Set rows "plain-str-ok")
                (Resp 200 "text/plain" rows))
            (Route "GET" "/slow"
                (Sleep 180)
                (Resp 200 "text/plain" "slow-done")))
    "#,
        port
    );
    let srv_prog = parse(&srv_src).expect("Failed parsing concurrent Serve");
    let srv_exe = Path::new("target/test_v03_concurrent_serve.exe");
    Compiler::compile_to_binary(&srv_prog, srv_exe).expect("Failed compiling concurrent Serve");

    struct ChildGuard(std::process::Child);
    impl Drop for ChildGuard {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    let _child = ChildGuard(
        Command::new(srv_exe)
            .spawn()
            .expect("spawn concurrent serve"),
    );

    // Confirm a full route response before launching concurrent callers.
    let addr = format!("127.0.0.1:{port}");
    let mut ready = false;
    for _ in 0..100 {
        if let Ok(mut s) = TcpStream::connect(&addr) {
            s.set_read_timeout(Some(Duration::from_millis(500))).ok();
            if s.write_all(b"GET /str HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n")
                .is_ok()
            {
                let mut response = String::new();
                if s.read_to_string(&mut response).is_ok() && response.contains("plain-str-ok") {
                    ready = true;
                    break;
                }
            }
        }
        thread::sleep(Duration::from_millis(30));
    }
    assert!(ready, "concurrent Serve failed readiness on {addr}");

    // Fire slow + 8 concurrent fast requests
    let slow_addr = addr.clone();
    let slow_h = thread::spawn(move || {
        let mut s = TcpStream::connect(&slow_addr).unwrap();
        let _ = s.write_all(b"GET /slow HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n");
        let mut resp = String::new();
        let _ = s.read_to_string(&mut resp);
        resp
    });
    let mut fast_handles = Vec::new();
    for idx in 0..8 {
        let fast_addr = addr.clone();
        fast_handles.push(thread::spawn(move || {
            let mut s = TcpStream::connect(&fast_addr).unwrap();
            let req = if idx % 2 == 0 {
                "GET /dyn HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n"
            } else {
                "GET /str HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n"
            };
            let _ = s.write_all(req.as_bytes());
            let mut resp = String::new();
            let _ = s.read_to_string(&mut resp);
            (idx, resp)
        }));
    }
    for h in fast_handles {
        let (idx, r) = h.join().unwrap();
        if idx % 2 == 0 {
            assert!(r.contains("\"len\":2"), "dyn resp={}", r);
        } else {
            assert!(r.contains("plain-str-ok"), "str resp={}", r);
        }
    }
    assert!(slow_h.join().unwrap().contains("slow-done"));

    // Also test LLIR in-process HTTP client against the live server
    let cli_src = format!(
        r#"
        (Set body (Http "GET" "http://127.0.0.1:{port}/dyn" "" (M "X-Test" "1")))
        (If (!= (HttpStatus) 200) (Ret 1))
        (If (Not (Has body "\"len\":2")) (Ret 2))
        (P "INPROC_HTTP_OK\n")
        (Ret 0)
    "#
    );
    let cli_prog = parse(&cli_src).unwrap();
    let cli_exe = Path::new("target/test_v03_http_client.exe");
    Compiler::compile_to_binary(&cli_prog, cli_exe).unwrap();
    let cli_out = Command::new(cli_exe).output().unwrap();
    let _ = std::fs::remove_file(cli_exe);
    assert!(
        cli_out.status.success(),
        "inproc http client failed: {}",
        String::from_utf8_lossy(&cli_out.stdout)
    );

    drop(_child);
    let _ = std::fs::remove_file(srv_exe);
}

#[test]
fn test_v03_websocket_client_e2e() {
    use std::io::BufRead;
    use std::net::TcpListener;

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();

    // SHA-1 + Base64 helpers for RFC 6455 accept computation in the mock server.
    fn ws_sha1(input: &[u8]) -> [u8; 20] {
        let mut h: [u32; 5] = [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0];
        let bit_len = (input.len() as u64) * 8;
        let mut msg = input.to_vec();
        msg.push(0x80);
        while msg.len() % 64 != 56 {
            msg.push(0);
        }
        msg.extend_from_slice(&bit_len.to_be_bytes());
        for chunk in msg.chunks(64) {
            let mut w = [0u32; 80];
            for i in 0..16 {
                w[i] = u32::from_be_bytes(chunk[i * 4..i * 4 + 4].try_into().unwrap());
            }
            for i in 16..80 {
                w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
            }
            let (mut a, mut b, mut c, mut d, mut e) = (h[0], h[1], h[2], h[3], h[4]);
            for (i, word) in w.iter().enumerate() {
                let (f, k) = match i {
                    0..=19 => ((b & c) | ((!b) & d), 0x5A827999u32),
                    20..=39 => (b ^ c ^ d, 0x6ED9EBA1u32),
                    40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDCu32),
                    _ => (b ^ c ^ d, 0xCA62C1D6u32),
                };
                let tmp = a
                    .rotate_left(5)
                    .wrapping_add(f)
                    .wrapping_add(e)
                    .wrapping_add(k)
                    .wrapping_add(*word);
                e = d;
                d = c;
                c = b.rotate_left(30);
                b = a;
                a = tmp;
            }
            h[0] = h[0].wrapping_add(a);
            h[1] = h[1].wrapping_add(b);
            h[2] = h[2].wrapping_add(c);
            h[3] = h[3].wrapping_add(d);
            h[4] = h[4].wrapping_add(e);
        }
        let mut out = [0u8; 20];
        for i in 0..5 {
            out[i * 4..i * 4 + 4].copy_from_slice(&h[i].to_be_bytes());
        }
        out
    }
    fn ws_b64(data: &[u8]) -> String {
        const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut s = String::new();
        for c in data.chunks(3) {
            let (a, b, cc) = (
                c[0] as usize,
                c.get(1).copied().unwrap_or(0) as usize,
                c.get(2).copied().unwrap_or(0) as usize,
            );
            let n = (a << 16) | (b << 8) | cc;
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

    let srv = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut reader = std::io::BufReader::new(stream.try_clone().unwrap());
        // Read all request headers and capture Sec-WebSocket-Key
        let mut client_key = String::new();
        loop {
            let mut line = String::new();
            if reader.read_line(&mut line).unwrap() == 0 || line == "\r\n" {
                break;
            }
            if line.to_ascii_lowercase().starts_with("sec-websocket-key:") {
                client_key = line
                    .split_once(':')
                    .map(|x| x.1)
                    .unwrap_or("")
                    .trim()
                    .to_owned();
            }
        }
        // Compute RFC 6455 Sec-WebSocket-Accept from the actual nonce
        let guid = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
        let accept_input = format!("{}{}", client_key, guid);
        let accept = ws_b64(&ws_sha1(accept_input.as_bytes()));
        let handshake = format!(
            "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {}\r\n\r\n",
            accept
        );
        let _ = stream.write_all(handshake.as_bytes());
        // Read masked client frame
        let mut hdr = [0u8; 2];
        reader.read_exact(&mut hdr).unwrap();
        let len = (hdr[1] & 0x7f) as usize;
        let mut mask = [0u8; 4];
        reader.read_exact(&mut mask).unwrap();
        let mut data = vec![0u8; len];
        reader.read_exact(&mut data).unwrap();
        for (i, b) in data.iter_mut().enumerate() {
            *b ^= mask[i % 4];
        }
        let reply = format!("echo:{}", String::from_utf8_lossy(&data));
        let rb = reply.as_bytes();
        let mut frame = vec![0x81u8, rb.len() as u8];
        frame.extend_from_slice(rb);
        let _ = stream.write_all(&frame);
        let _ = stream.write_all(&[0x88, 0x00]); // empty WebSocket CLOSE frame
    });

    let ws_src = format!(
        r#"
        (Set ws (WSConnect "ws://127.0.0.1:{}/ws"))
        (If (< ws 0) (Ret 1))
        (WSSend ws "hello-ws")
        (If (Not (== (WSPoll ws 2000) 1)) (Ret 3))
        (Set msg (WSRecv ws))
        (If (Not (== (WSPoll ws 2000) 1)) (Ret 4))
        (Set close_msg (WSRecv ws))
        (If (Not (EqS close_msg "")) (Ret 5))
        (If (Not (WSEof ws)) (Ret 6))
        (WSClose ws)
        (If (Not (EqS msg "echo:hello-ws")) (Ret 2))
        (P "WS_OK\n")
        (Ret 0)
        "#,
        port
    );
    let prog = parse(&ws_src).unwrap();
    let exe = Path::new("target/test_v03_ws.exe");
    Compiler::compile_to_binary(&prog, exe).unwrap();
    let out = Command::new(exe).output().unwrap();
    let _ = std::fs::remove_file(exe);
    srv.join().unwrap();
    assert!(
        out.status.success(),
        "WS test failed ({:?}): stdout={}",
        out.status.code(),
        String::from_utf8_lossy(&out.stdout)
    );
    assert!(String::from_utf8_lossy(&out.stdout).contains("WS_OK"));

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut reader = std::io::BufReader::new(stream.try_clone().unwrap());
        let mut client_key = String::new();
        loop {
            let mut line = String::new();
            if reader.read_line(&mut line).unwrap() == 0 || line == "\r\n" {
                break;
            }
            if line.to_ascii_lowercase().starts_with("sec-websocket-key:") {
                client_key = line
                    .split_once(':')
                    .map(|x| x.1)
                    .unwrap_or("")
                    .trim()
                    .to_owned();
            }
        }
        let accept_input = format!("{}258EAFA5-E914-47DA-95CA-C5AB0DC85B11", client_key);
        let accept = ws_b64(&ws_sha1(accept_input.as_bytes()));
        let handshake = format!(
            "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {}\r\n\r\n",
            accept
        );
        stream.write_all(handshake.as_bytes()).unwrap();
        // A 16 MiB PING is invalid: control frames are limited to 125 bytes.
        // Send only its header so a client that allocates/reads before validating
        // the control-frame limit blocks until this peer closes the connection.
        stream
            .write_all(&[0x89, 0x7f, 0, 0, 0, 0, 1, 0, 0, 0])
            .unwrap();
        thread::sleep(Duration::from_millis(100));
    });
    let program = parse(&format!(
        r#"
        (Set ws (WSConnect "ws://127.0.0.1:{port}/ws"))
        (If (< ws 0) (Ret 1))
        (If (Not (== (WSPoll ws 2000) 1)) (Ret 2))
        (Set msg (WSRecv ws))
        (If (Not (EqS (Err) "WebSocket control frame exceeds 125 bytes")) (Ret 3))
        (WSClose ws)
        (P "WS_CONTROL_REJECTED\\n")
        (Ret 0)
        "#
    ))
    .unwrap();
    let exe = Path::new("target/test_v10_ws_control_limit.exe");
    Compiler::compile_to_binary(&program, exe).unwrap();
    let output = Command::new(exe).output().unwrap();
    let _ = std::fs::remove_file(exe);
    server.join().unwrap();
    assert!(
        output.status.success(),
        "oversized WebSocket control frame was not rejected: exit={:?}, stdout={}, stderr={}",
        output.status.code(),
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("WS_CONTROL_REJECTED"));

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let close_port = listener.local_addr().unwrap().port();
    let close_server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut reader = std::io::BufReader::new(stream.try_clone().unwrap());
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
        let accept_input = format!("{}258EAFA5-E914-47DA-95CA-C5AB0DC85B11", client_key);
        let accept = ws_b64(&ws_sha1(accept_input.as_bytes()));
        let handshake = format!(
            "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {}\r\n\r\n",
            accept
        );
        stream.write_all(handshake.as_bytes()).unwrap();
        stream.write_all(&[0x88, 0x02, 0x0f, 0xa4]).unwrap(); // Close code 4004
    });
    let close_src = parse(&format!(
        r#"
        (Set ws (WSConnect "ws://127.0.0.1:{close_port}/gateway"))
        (If (< ws 0) (Ret 1))
        (If (Not (== (WSPoll ws 2000) 1)) (Ret 2))
        (If (Not (EqS (WSRecv ws) "")) (Ret 3))
        (Set close_code (WSCloseCode ws))
        (WSClose ws)
        (If (!= close_code 4004) (Ret 4))
        (P "WS_CLOSE_CODE_OK\\n")
        (Ret 0)
        "#
    ))
    .unwrap();
    let close_exe = Path::new("target/test_v10_ws_close_code.exe");
    Compiler::compile_to_binary(&close_src, close_exe).unwrap();
    let close_out = Command::new(close_exe).output().unwrap();
    let _ = std::fs::remove_file(close_exe);
    close_server.join().unwrap();
    assert!(
        close_out.status.success()
            && String::from_utf8_lossy(&close_out.stdout).contains("WS_CLOSE_CODE_OK"),
        "WebSocket close code was not retained: exit={:?}, stdout={}, stderr={}",
        close_out.status.code(),
        String::from_utf8_lossy(&close_out.stdout),
        String::from_utf8_lossy(&close_out.stderr)
    );
}

#[cfg(target_os = "linux")]
#[test]
fn test_v08_wss_poll_reports_openssl_pending_frame() {
    use std::fs;
    use std::net::TcpListener;

    let dir = std::env::temp_dir().join(format!("llir_v08_wss_pending_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let cert = dir.join("cert.pem");
    let key = dir.join("key.pem");
    let ready = dir.join("ready");
    let gen = Command::new("openssl")
        .args([
            "req",
            "-x509",
            "-newkey",
            "rsa:2048",
            "-nodes",
            "-keyout",
            key.to_str().unwrap(),
            "-out",
            cert.to_str().unwrap(),
            "-days",
            "1",
            "-subj",
            "/CN=localhost",
            "-addext",
            "subjectAltName=DNS:localhost",
        ])
        .output()
        .expect("generate WSS test certificate");
    assert!(gen.status.success(), "openssl cert generation failed");

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    let script = r#"
import base64, hashlib, socket, ssl, sys
port, cert, key, ready = int(sys.argv[1]), sys.argv[2], sys.argv[3], sys.argv[4]
ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
ctx.load_cert_chain(cert, key)
srv = socket.socket()
srv.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
srv.bind(('127.0.0.1', port)); srv.listen(1); srv.settimeout(8)
open(ready, 'w').close()
raw, _ = srv.accept(); raw.settimeout(8)
conn = ctx.wrap_socket(raw, server_side=True)
request = bytearray()
while b'\r\n\r\n' not in request:
    part = conn.recv(4096)
    if not part: raise RuntimeError('handshake request closed')
    request.extend(part)
key_line = next(line for line in request.decode('latin1').split('\r\n') if line.lower().startswith('sec-websocket-key:'))
nonce = key_line.split(':', 1)[1].strip()
accept = base64.b64encode(hashlib.sha1((nonce + '258EAFA5-E914-47DA-95CA-C5AB0DC85B11').encode()).digest()).decode()
conn.sendall(('HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: ' + accept + '\r\n\r\n').encode())
def exact(n):
    out = bytearray()
    while len(out) < n:
        part = conn.recv(n - len(out))
        if not part: raise RuntimeError('client frame closed')
        out.extend(part)
    return bytes(out)
hdr = exact(2); length = hdr[1] & 127
if length == 126: length = int.from_bytes(exact(2), 'big')
elif length == 127: length = int.from_bytes(exact(8), 'big')
mask = exact(4) if hdr[1] & 128 else b''
payload = exact(length)
if mask: payload = bytes(b ^ mask[i & 3] for i, b in enumerate(payload))
if payload != b'go': raise RuntimeError('unexpected client payload')
# One send call puts both frames in a single TLS application-data record.
conn.sendall(b'\x81\x03one\x81\x03two')
def recv_client_text():
    hdr = exact(2); n = hdr[1] & 127
    if n == 126: n = int.from_bytes(exact(2), 'big')
    elif n == 127: n = int.from_bytes(exact(8), 'big')
    mask = exact(4) if hdr[1] & 128 else b''
    data = exact(n)
    if mask: data = bytes(b ^ mask[i & 3] for i, b in enumerate(data))
    return data
if recv_client_text() != b'ack': raise RuntimeError('first client ack missing')
if recv_client_text() != b'done': raise RuntimeError('second client ack missing')
conn.close(); srv.close()
"#;
    let server_dir = dir.clone();
    let server_cert = cert.clone();
    let server_key = key.clone();
    let server_ready = ready.clone();
    let server = thread::spawn(move || {
        Command::new("python3")
            .arg("-u")
            .arg("-c")
            .arg(script)
            .args([
                port.to_string(),
                server_cert.to_string_lossy().into_owned(),
                server_key.to_string_lossy().into_owned(),
                server_ready.to_string_lossy().into_owned(),
            ])
            .output()
            .expect("run WSS test server")
    });
    let ready_path = server_dir.join("ready");
    for _ in 0..100 {
        if ready_path.exists() {
            break;
        }
        thread::sleep(Duration::from_millis(25));
    }
    assert!(ready_path.exists(), "WSS test server did not become ready");

    let src = format!(
        r#"
        (Set ws (WSConnect "wss://localhost:{port}/ws"))
        (If (< ws 0) (Ret 1))
        (WSSend ws "go")
        (If (Not (== (WSPoll ws 2000) 1)) (Ret 2))
        (Set first (WSRecv ws))
        (If (Not (EqS first "one")) (Ret 3))
        (WSSend ws "ack")
        (If (Not (== (WSPoll ws 0) 1)) (Ret 4))
        (Set second (WSRecv ws))
        (If (Not (EqS second "two")) (Ret 5))
        (WSSend ws "done")
        (WSClose ws)
        (P "WSS_PENDING_OK\\n")
        (Ret 0)
        "#
    );
    let prog = parse(&src).expect("parse WSS polling program");
    let exe = dir.join("wss_poll");
    Compiler::compile_to_binary(&prog, &exe).expect("compile WSS polling program");
    let out = Command::new(&exe)
        .env("SSL_CERT_FILE", &cert)
        .output()
        .expect("run WSS polling program");
    let server_out = server.join().expect("join WSS test server");
    assert!(
        server_out.status.success(),
        "WSS server failed: {}",
        String::from_utf8_lossy(&server_out.stderr)
    );
    assert!(
        out.status.success(),
        "WSS client failed ({:?}): stdout={} stderr={}",
        out.status.code(),
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(String::from_utf8_lossy(&out.stdout).contains("WSS_PENDING_OK"));
    let _ = fs::remove_dir_all(dir);
}

#[cfg(target_os = "linux")]
#[test]
fn test_v10_wss_rejects_trusted_certificate_for_wrong_host() {
    use std::fs;
    use std::net::TcpListener;

    let dir = std::env::temp_dir().join(format!("llir_v10_wss_wrong_host_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let cert = dir.join("cert.pem");
    let key = dir.join("key.pem");
    let ready = dir.join("ready");
    let gen = Command::new("openssl")
        .args([
            "req",
            "-x509",
            "-newkey",
            "rsa:2048",
            "-nodes",
            "-keyout",
            key.to_str().unwrap(),
            "-out",
            cert.to_str().unwrap(),
            "-days",
            "1",
            "-subj",
            "/CN=localhost",
            "-addext",
            "subjectAltName=DNS:localhost",
        ])
        .output()
        .expect("generate WSS wrong-host certificate");
    assert!(gen.status.success(), "openssl cert generation failed");

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    let server_script = r#"
import socket, ssl, sys
port, cert, key, ready = int(sys.argv[1]), sys.argv[2], sys.argv[3], sys.argv[4]
ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
ctx.load_cert_chain(cert, key)
srv = socket.socket()
srv.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
srv.bind(('127.0.0.1', port)); srv.listen(1); srv.settimeout(8)
open(ready, 'w').close()
raw, _ = srv.accept(); raw.settimeout(8)
try:
    conn = ctx.wrap_socket(raw, server_side=True)
except ssl.SSLError:
    srv.close()
    sys.exit(0)
conn.close(); srv.close()
sys.exit('client accepted a certificate for the wrong host')
"#;
    let server_dir = dir.clone();
    let server_cert = cert.clone();
    let server_key = key.clone();
    let server_ready = ready.clone();
    let server = thread::spawn(move || {
        Command::new("python3")
            .arg("-u")
            .arg("-c")
            .arg(server_script)
            .args([
                port.to_string(),
                server_cert.to_string_lossy().into_owned(),
                server_key.to_string_lossy().into_owned(),
                server_ready.to_string_lossy().into_owned(),
            ])
            .output()
            .expect("run WSS wrong-host test server")
    });
    let ready_path = server_dir.join("ready");
    for _ in 0..100 {
        if ready_path.exists() {
            break;
        }
        thread::sleep(Duration::from_millis(25));
    }
    assert!(ready_path.exists(), "WSS test server did not become ready");

    let src = format!(
        r#"
        (Set ws (WSConnect "wss://127.0.0.1:{port}/ws"))
        (If (>= ws 0) (Ret 1))
        (P "WSS_WRONG_HOST_REJECTED\\n")
        (Ret 0)
        "#
    );
    let prog = parse(&src).expect("parse WSS wrong-host program");
    let exe = dir.join("wss_wrong_host");
    Compiler::compile_to_binary(&prog, &exe).expect("compile WSS wrong-host program");
    let out = Command::new(&exe)
        .env("SSL_CERT_FILE", &cert)
        .output()
        .expect("run WSS wrong-host program");
    let server_out = server.join().expect("join WSS wrong-host server");
    assert!(
        server_out.status.success(),
        "WSS wrong-host server failed: {}",
        String::from_utf8_lossy(&server_out.stderr)
    );
    assert!(
        out.status.success(),
        "WSS accepted wrong-host certificate ({:?}): stdout={} stderr={}",
        out.status.code(),
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(String::from_utf8_lossy(&out.stdout).contains("WSS_WRONG_HOST_REJECTED"));
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn test_v03_gpu_acceleration_opencl_and_fallback() {
    let src = r#"
        (Set avail (GPUAvailable))
        (Set info (GPUInfo))
        (P (Cat "GPU_INFO=" info "\n"))

        (Set a (V 1.0 2.0 3.0 4.0))
        (Set b (V 10.0 20.0 30.0 40.0))
        (Set added (GPUAdd a b))
        (Set muled (GPUMul a b))
        (Set dot (GPUDot a b))
        (Set mm (GPUMatMul a b 2 2 2))

        (If (!= (Round (Flt (VGet added 2))) 33) (Ret 1))
        (If (!= (Round (Flt (VGet muled 1))) 40) (Ret 2))
        (If (!= (Round dot) 300) (Ret 3))
        ; MatMul [[1,2],[3,4]] * [[10,20],[30,40]] = [[70,100],[150,220]]
        (If (!= (Round (Flt (VGet mm 0))) 70) (Ret 4))
        (If (!= (Round (Flt (VGet mm 3))) 220) (Ret 5))
        (If (Not (Has (JEnc mm) "150")) (Ret 8))
        ; Reuse a packed result as both inputs, ignoring the unused tail.
        (Set chained (GPUMatMul mm mm 1 2 1))
        (If (!= (Int (VGet chained 0)) 14900) (Ret 11))
        ; Mixed vectors still convert the requested numeric strings.
        (Set mixed (GPUMatMul (V "2.5" 99) (V 4 99) 1 1 1))
        (If (!= (Int (VGet mixed 0)) 10) (Ret 12))
        ; Cross the 64-column tile boundary and exercise the scalar tail.
        (Set wide (V))
        (For col 0 67 (Push wide (+ col 1)))
        (For col 0 67 (Push wide col))
        (For col 0 67 (Push wide -2))
        (Set wide_out (GPUMatMul (V 0.5 -2.0 1.5) wide 1 3 67))
        (Set packed_wide_out (GPUMatMul (V 1 -2 3) wide 1 3 67))
        (For col 0 67
            (If (!= (Int (* 2.0 (Flt (VGet wide_out col)))) (- -5 (* 3 col))) (Ret 13))
            (If (!= (Int (VGet packed_wide_out col)) (- -5 col)) (Ret 14)))
        (VSet mm 1 16777217)
        (If (!= (Int (VGet mm 1)) 16777217) (Ret 9))
        (Push added "materialized")
        (If (Not (Has (JEnc added) "\"materialized\"")) (Ret 10))

        (If (== avail 1)
            (Do
                (Set krn "__kernel void dbl(__global const float* a, __global float* out, uint n) { uint i = get_global_id(0); if (i < n) out[i] = a[i] * 2.5f; }")
                (Set ko (GPUKernel krn "dbl" (V 2.0 4.0 6.0)))
                (If (!= (Round (Flt (VGet ko 0))) 5) (Ret 6))
                (If (!= (Round (Flt (VGet ko 2))) 15) (Ret 7))))

        (P "GPU_OK\n")
        (Ret 0)
    "#;
    let prog = parse(src).expect("Failed parsing GPU test");
    let exe = Path::new("target/test_v03_gpu.exe");
    Compiler::compile_to_binary(&prog, exe).expect("Failed compiling GPU test");
    let out = Command::new(exe).output().expect("Failed running GPU test");
    let _ = std::fs::remove_file(exe);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "GPU test failed ({:?}): {}",
        out.status.code(),
        stdout
    );
    assert!(stdout.contains("GPU_OK"), "stdout={}", stdout);
}

#[test]
fn test_v03_regex_csv_and_serve_tls_e2e() {
    let src = r#"
        (If (!= (RxMatch "^user-[0-9]+$" "user-42") 1) (Ret 1))
        (If (!= (RxMatch "^user-[0-9]+$" "admin-42") 0) (Ret 2))
        (Set caps (RxFind "(foo|bar)-(\\d+)" "pre bar-99 post"))
        (If (!= (VLen caps) 3) (Ret 3))
        (If (Not (EqS (Str (VGet caps 0)) "bar-99")) (Ret 4))
        (If (Not (EqS (Str (VGet caps 1)) "bar")) (Ret 5))
        (If (Not (EqS (Str (VGet caps 2)) "99")) (Ret 6))
        (Set rpl (RxRep "(\\w+)=(\\d+)" "a=1 b=2" "$1:$2"))
        (If (Not (EqS rpl "a:1 b:2")) (Ret 7))

        (Set rows (CSVDec "name,note\n\"Alice, B.\",\"hi \"\"llir\"\"\"\nBob,ok\n"))
        (If (!= (VLen rows) 3) (Ret 8))
        (Set enc (CSVEnc rows))
        (If (Not (Has enc "\"Alice, B.\"")) (Ret 9))
        (If (Not (Has (GPUInfo) "vulkan_devices")) (Ret 10))
        (P "RX_CSV_OK\n")
        (Ret 0)
    "#;
    let prog = parse(src).expect("Failed parsing Rx/CSV test");
    let exe = Path::new("target/test_v03_rx_csv.exe");
    Compiler::compile_to_binary(&prog, exe).expect("Failed compiling Rx/CSV test");
    let out = Command::new(exe)
        .output()
        .expect("Failed running Rx/CSV test");
    let _ = std::fs::remove_file(exe);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "Rx/CSV test failed ({:?}): {}",
        out.status.code(),
        stdout
    );
    assert!(stdout.contains("RX_CSV_OK"));

    // Verify ServeTLS compiles cleanly and on Linux with libssl + openssl works live end-to-end
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("reserve TLS test port");
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    let tls_src = r#"
        (Set cert (Env "LLIR_TLS_CERT" "cert.pem"))
        (Set key (Env "LLIR_TLS_KEY" "key.pem"))
        (ServeTLS "127.0.0.1" TLS_TEST_PORT cert key
            (Route "GET" "/tls"
                (Resp 200 "application/json" "{\"tls\":1}")))
    "#;
    let tls_prog = parse(&tls_src.replace("TLS_TEST_PORT", &port.to_string()))
        .expect("Failed parsing ServeTLS");
    let tls_exe = Path::new("target/test_v03_serve_tls.exe");
    Compiler::compile_to_binary(&tls_prog, tls_exe).expect("Failed compiling ServeTLS");
    assert!(tls_exe.exists());

    if cfg!(not(windows)) {
        let has_ssl = Path::new("/lib/x86_64-linux-gnu/libssl.so.3").exists()
            || Path::new("/usr/lib/x86_64-linux-gnu/libssl.so.3").exists();
        if has_ssl {
            let dir = std::env::temp_dir().join(format!("llir_tls_{}", std::process::id()));
            let _ = std::fs::create_dir_all(&dir);
            let cert_p = dir.join("cert.pem");
            let key_p = dir.join("key.pem");
            let gen = Command::new("openssl")
                .args([
                    "req",
                    "-x509",
                    "-newkey",
                    "rsa:2048",
                    "-nodes",
                    "-keyout",
                    key_p.to_str().unwrap(),
                    "-out",
                    cert_p.to_str().unwrap(),
                    "-days",
                    "1",
                    "-subj",
                    "/CN=127.0.0.1",
                ])
                .output();
            if let Ok(g) = gen {
                if g.status.success() {
                    let mut child = Command::new(tls_exe)
                        .env("LLIR_TLS_CERT", &cert_p)
                        .env("LLIR_TLS_KEY", &key_p)
                        .spawn()
                        .expect("spawn ServeTLS");
                    let address = format!("127.0.0.1:{port}");
                    let deadline = std::time::Instant::now() + Duration::from_secs(5);
                    while TcpStream::connect(&address).is_err()
                        && std::time::Instant::now() < deadline
                        && child.try_wait().expect("check ServeTLS child").is_none()
                    {
                        thread::sleep(Duration::from_millis(25));
                    }
                    let c_out = Command::new("curl")
                        .args(["-ksS", "--noproxy", "*", "--max-time", "5"])
                        .arg(format!("https://{address}/tls"))
                        .output();
                    let _ = child.kill();
                    let _ = child.wait();
                    if let Ok(co) = c_out {
                        let body = String::from_utf8_lossy(&co.stdout);
                        assert!(
                            co.status.success() && body.contains("\"tls\":1"),
                            "ServeTLS HTTPS status={} body={} stderr={}",
                            co.status,
                            body,
                            String::from_utf8_lossy(&co.stderr)
                        );
                    }
                }
            }
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
    let _ = std::fs::remove_file(tls_exe);
}

#[test]
fn test_tls_minimum_version_fails_closed_when_provider_lacks_ctx_ctrl() {
    let runtime = include_str!("../src/rt/rt_ws.c");
    assert!(
        runtime.contains("g_llir_ssl.ctx_ctrl && g_llir_ssl.ssl_new"),
        "TLS client initialization must require SSL_CTX_ctrl"
    );
    assert!(
        runtime.contains("if (min_tls_ok)"),
        "TLS client context must not become usable when the TLS 1.2 minimum fails"
    );
    assert!(
        runtime.contains("!g_llir_ssl.ctx_ctrl || !g_llir_ssl.ctx_use_chain"),
        "TLS server setup must fail when SSL_CTX_ctrl is unavailable"
    );
    assert!(
        !runtime.contains("if (g_llir_ssl.ctx_ctrl &&"),
        "TLS minimum enforcement must not be conditional on symbol availability"
    );
}

#[cfg(windows)]
#[test]
fn test_v10_guarded_curl_source_policy_is_fail_closed() {
    let rt = include_str!("../src/rt/rt_http_client.c");
    assert!(rt.contains("GetSystemDirectoryA(system_dir, MAX_PATH)"));
    assert!(rt.contains("tool = trusted_curl;"));
    assert!(rt.contains("attrs & FILE_ATTRIBUTE_REPARSE_POINT"));
    assert!(rt.contains("argv[argc++] = \"--disable\""));
    assert!(rt.contains("argv[argc++] = \"--noproxy\""));
    assert!(rt.contains("argv[argc++] = \"--resolve\""));
    assert!(rt.contains("if (!strchr(up.host, ':'))"));
    assert!(rt.contains("\"%s:%d:[%s]\""));
    assert!(
        !rt.contains("argv[argc++] = \"--location\""),
        "guarded requests must not follow redirects"
    );
}

#[test]
fn test_v10_websocket_random_failure_is_closed_before_network_io() {
    let prog = parse("(Ret 0)").expect("parse RNG harness program");
    let mut c_code = Compiler::emit_native_c(&prog).expect("emit RNG harness C");
    c_code.insert_str(0, "#define LLIR_TEST_FAIL_CSPRNG 1\n");
    let harness = r#"
static int llir_test_ws_writes = 0;
static int llir_test_ws_write(LLIR_SSL* ssl, const void* data, int len) {
    (void)ssl; (void)data;
    llir_test_ws_writes++;
    return len;
}
static void llir_test_v10_csprng_fail_closed(void) {
    unsigned char bytes[16];
    memset(bytes, 0xA5, sizeof(bytes));
    if (llir_csprng_bytes(bytes, sizeof(bytes)) != 0 ||
        strcmp(llir_err_get(), "OS cryptographic random generator unavailable") != 0) exit(20);
    for (size_t i = 0; i < sizeof(bytes); i++) if (bytes[i] != 0) exit(21);
    llir_err_clr();
    LlirWsConn conn = {0};
    conn.ssl = (LLIR_SSL*)1;
    conn.sock = -1;
    g_llir_ssl.ssl_write = llir_test_ws_write;
    if (llir_ws_send_frame(&conn, 1, (const unsigned char*)"x", 1) != -1 ||
        llir_test_ws_writes != 0 ||
        strcmp(llir_err_get(), "OS cryptographic random generator unavailable") != 0) exit(22);
}
"#;
    let marker = "int main(int argc, char** argv) {\n";
    let pos = c_code.find(marker).expect("generated native C main");
    c_code.insert_str(pos, harness);
    let main_pos = c_code.find(marker).expect("generated native C main") + marker.len();
    c_code.insert_str(main_pos, "    llir_test_v10_csprng_fail_closed();\n");

    let rt = include_str!("../src/rt/rt_ws.c");
    let ws_connect = rt
        .split("LLIR_FN int llir_ws_connect(const char* url) {")
        .nth(1)
        .expect("WebSocket connect implementation");
    let nonce_fail = ws_connect
        .find("if (!llir_csprng_bytes(nonce_raw, sizeof(nonce_raw))) return -1;")
        .expect("WebSocket connect must fail on RNG failure");
    let net_init = ws_connect
        .find("llir_net_init();")
        .expect("WebSocket connect network initialization");
    let dns_resolve = ws_connect
        .find("getaddrinfo(up.host, port_s, &hints, &res)")
        .expect("WebSocket DNS resolution");
    assert!(nonce_fail < net_init && nonce_fail < dns_resolve);

    let _ = std::fs::create_dir_all("target");
    let c_path = Path::new("target/test_v10_csprng_failure.c");
    let exe_path = if cfg!(windows) {
        Path::new("target/test_v10_csprng_failure.exe")
    } else {
        Path::new("target/test_v10_csprng_failure")
    };
    std::fs::write(c_path, c_code).expect("write RNG failure harness");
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
    let build = cmd.output().expect("compile RNG failure harness");
    let _ = std::fs::remove_file(c_path);
    assert!(
        build.status.success(),
        "RNG failure harness build failed:\n{}",
        String::from_utf8_lossy(&build.stderr)
    );
    let run = Command::new(exe_path)
        .output()
        .expect("run RNG failure harness");
    let _ = std::fs::remove_file(exe_path);
    assert!(
        run.status.success(),
        "RNG failure was not closed safely: {}",
        String::from_utf8_lossy(&run.stderr)
    );
}

#[test]
fn vlen_words_streaming_matches_materialized_words() {
    let src = r#"
(Set s1 "")
(Set s2 "   \t\r\n  ")
(Set s3 "  alpha  beta\tgamma\r\ndelta ")
(Set w1 (Words s1))
(Set w2 (Words s2))
(Set w3 (Words s3))
(P (Cat
    (Str (VLen (Words s1))) ":" (Str (VLen w1)) ","
    (Str (VLen (Words s2))) ":" (Str (VLen w2)) ","
    (Str (VLen (Words s3))) ":" (Str (VLen w3))))
"#;
    let prog = parse(src).expect("parse vlen_words test");
    let exe = std::env::temp_dir().join(format!(
        "llir_vlen_words_{}{}",
        std::process::id(),
        std::env::consts::EXE_SUFFIX
    ));
    Compiler::compile_to_binary(&prog, &exe).expect("compile vlen_words test");
    let out = Command::new(&exe).output().expect("run vlen_words test");
    let _ = std::fs::remove_file(&exe);
    assert!(out.status.success());
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "0:0,0:0,4:4");
}
