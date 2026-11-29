use llir_syntax::parser::parse;
use llirc::codegen::Compiler;
use std::io::{Read, Write};
use std::net::TcpStream;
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
        (MSet cfg "host" "dzai")
        (If (Not (EqS (MGet cfg "host") "dzai")) (Ret 4))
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

    assert_eq!(output.status.code(), Some(7), "Expected exit code 47 % 10 == 7");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("Hello LLIR 2026"));
    assert!(stdout.contains("title=Mushoku"));
}

#[test]
fn test_v02_http_router_e2e() {
    let src = r#"
        (S)
        (B last "127.0.0.1" 19091)
        (L last)
        (A last client)
        (ReadReq client)
        (If (And (EqS (ReqMethod) "GET") (EqS (ReqPath) "/health"))
            (Resp client 200 "application/json" "{\"status\":\"ok\",\"v\":\"0.2\"}")
            (Resp client 404 "text/plain" "not found"))
        (C last)
        (Ret 0)
    "#;

    let prog = parse(src).expect("Failed to parse HTTP router");
    let out_exe = Path::new("target/test_v02_http_router.exe");
    Compiler::compile_to_binary(&prog, out_exe).expect("Failed to compile HTTP router");

    let mut child = Command::new(out_exe)
        .spawn()
        .expect("Failed to spawn HTTP router");

    // Wait briefly for socket bind/listen
    let mut response = String::new();
    for _ in 0..20 {
        if let Ok(mut stream) = TcpStream::connect("127.0.0.1:19091") {
            let _ = stream.write_all(b"GET /health?verbose=1 HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n");
            let _ = stream.read_to_string(&mut response);
            break;
        }
        thread::sleep(Duration::from_millis(50));
    }

    let status = child.wait().expect("Failed waiting on HTTP router");
    let _ = std::fs::remove_file(out_exe);

    assert!(status.success(), "HTTP router process exited abnormally");
    assert!(response.contains("200 OK"), "Unexpected HTTP response: {}", response);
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

    let run = Command::new(exe_path).output().expect("Failed to run sanitizer binary");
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
    assert!(c_code.contains("llir_scratch_reset()"), "While loop must reset scratch arena");

    let out_exe = Path::new("target/test_v02_loop_reset.exe");
    Compiler::compile_to_binary(&prog, out_exe).expect("Failed to compile loop reset test");
    let run = Command::new(out_exe).output().expect("Failed to run loop reset binary");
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

        (Set g (Call make_greeting "  dzai  " 3))
        (If (Not (EqS g "hi dzai:3")) (Ret 2))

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
    let run = Command::new(exe_path).output().expect("Failed running ASan parity test");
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
fn test_v02_serve_routes_params_headers_and_auth() {
    let src = r#"
        (Fn require_auth ()
            (If (Not (EqS (ReqHeader "x-api-key") "secret-key"))
                (Do
                    (Resp 401 "application/json" "{\"error\":\"unauthorized\"}")
                    (Ret 0)))
            (Ret 1))

        (Serve "127.0.0.1" 19092
            (Route "GET" "/health"
                (Resp 200 "application/json" (JEnc (M "status" "ok"))))
            (Route "POST" "/notes/{id}"
                (If (Not (Call require_auth)) (Ret))
                (Set body (JDec (ReqBody)))
                (Resp 200 "application/json"
                    (JEnc (M "id" (Param "id") "tag" (ReqQuery "tag") "msg" (JGet body "msg"))))))
    "#;

    let prog = parse(src).expect("Failed to parse Serve server");
    let out_exe = Path::new("target/test_v02_serve_e2e.exe");
    Compiler::compile_to_binary(&prog, out_exe).expect("Failed to compile Serve server");

    struct ChildGuard(std::process::Child);
    impl Drop for ChildGuard {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    let child = ChildGuard(Command::new(out_exe).spawn().expect("Failed spawning Serve"));

    let send_req = |raw: &str| -> String {
        for _ in 0..25 {
            if let Ok(mut s) = TcpStream::connect("127.0.0.1:19092") {
                let _ = s.write_all(raw.as_bytes());
                let mut resp = String::new();
                let _ = s.read_to_string(&mut resp);
                return resp;
            }
            thread::sleep(Duration::from_millis(40));
        }
        String::new()
    };

    let r_health = send_req("GET /health HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n");
    assert!(r_health.contains("200 OK") && r_health.contains("\"status\":\"ok\""), "r_health={}", r_health);

    let r_unauth = send_req("POST /notes/42?tag=work HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 15\r\n\r\n{\"msg\":\"hello\"}");
    assert!(r_unauth.contains("401 Unauthorized"), "r_unauth={}", r_unauth);

    let r_ok = send_req("POST /notes/42?tag=work HTTP/1.1\r\nHost: 127.0.0.1\r\nX-API-Key: secret-key\r\nContent-Length: 15\r\n\r\n{\"msg\":\"hello\"}");
    assert!(
        r_ok.contains("200 OK") && r_ok.contains("\"id\":\"42\"") && r_ok.contains("\"tag\":\"work\"") && r_ok.contains("\"msg\":\"hello\""),
        "r_ok={}", r_ok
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
    let sql_run = Command::new(sql_exe).output().expect("Failed running SQL binary");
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
    assert!(meta.len() > 0 && meta.len() < 100_000, "UI exe unexpected size: {}", meta.len());
    let _ = std::fs::remove_file(ui_exe);
}

#[test]
fn test_v02_new_examples_compile_cleanly() {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let examples_dir = manifest_dir.parent().unwrap().parent().unwrap().join("examples");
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
        let out_bin = Path::new("target").join(format!("test_ex_{}.exe", name.trim_end_matches(".llir")));
        Compiler::compile_to_binary_spanned(
            &prog,
            Some(&spans),
            &out_bin,
            llirc::codegen::OptLevel::FastCompile,
            false,
        )
        .unwrap_or_else(|e| panic!("Failed compiling {}: {}", name, e));
        assert!(out_bin.exists(), "Missing compiled example {}", out_bin.display());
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
    let out = Command::new(&exe).output().expect("Failed running imp_test");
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
    // Two routes reuse the same local name `rows` with DIFFERENT types (Dyn vs Str),
    // proving route scope isolation + concurrent worker handling + in-process HTTP client.
    let srv_src = r#"
        (Serve "127.0.0.1" 19095
            (Route "GET" "/dyn"
                (Set rows (JDec "[10,20]"))
                (Resp 200 "application/json" (JEnc (M "len" (VLen rows)))))
            (Route "GET" "/str"
                (Set rows "plain-str-ok")
                (Resp 200 "text/plain" rows))
            (Route "GET" "/slow"
                (Sleep 180)
                (Resp 200 "text/plain" "slow-done")))
    "#;
    let srv_prog = parse(srv_src).expect("Failed parsing concurrent Serve");
    let srv_exe = Path::new("target/test_v03_concurrent_serve.exe");
    Compiler::compile_to_binary(&srv_prog, srv_exe).expect("Failed compiling concurrent Serve");

    struct ChildGuard(std::process::Child);
    impl Drop for ChildGuard {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    let _child = ChildGuard(Command::new(srv_exe).spawn().expect("spawn concurrent serve"));

    // Wait for bind
    for _ in 0..30 {
        if TcpStream::connect("127.0.0.1:19095").is_ok() {
            break;
        }
        thread::sleep(Duration::from_millis(30));
    }

    // Fire slow + 8 concurrent fast requests
    let slow_h = thread::spawn(|| {
        let mut s = TcpStream::connect("127.0.0.1:19095").unwrap();
        let _ = s.write_all(b"GET /slow HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n");
        let mut resp = String::new();
        let _ = s.read_to_string(&mut resp);
        resp
    });
    let mut fast_handles = Vec::new();
    for idx in 0..8 {
        fast_handles.push(thread::spawn(move || {
            let mut s = TcpStream::connect("127.0.0.1:19095").unwrap();
            let req = if idx % 2 == 0 {
                "GET /dyn HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n"
            } else {
                "GET /str HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n"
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
    let cli_src = r#"
        (Set body (Http "GET" "http://127.0.0.1:19095/dyn" "" (M "X-Test" "1")))
        (If (!= (HttpStatus) 200) (Ret 1))
        (If (Not (Has body "\"len\":2")) (Ret 2))
        (P "INPROC_HTTP_OK\n")
        (Ret 0)
    "#;
    let cli_prog = parse(cli_src).unwrap();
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
        while msg.len() % 64 != 56 { msg.push(0); }
        msg.extend_from_slice(&bit_len.to_be_bytes());
        for chunk in msg.chunks(64) {
            let mut w = [0u32; 80];
            for i in 0..16 { w[i] = u32::from_be_bytes(chunk[i*4..i*4+4].try_into().unwrap()); }
            for i in 16..80 { w[i] = (w[i-3]^w[i-8]^w[i-14]^w[i-16]).rotate_left(1); }
            let (mut a,mut b,mut c,mut d,mut e) = (h[0],h[1],h[2],h[3],h[4]);
            for i in 0..80 {
                let (f,k) = match i {
                    0..=19  => (( b &  c)|((!b)& d), 0x5A827999u32),
                    20..=39 => (  b ^  c ^ d,         0x6ED9EBA1u32),
                    40..=59 => (( b &  c)|( b & d)|( c & d), 0x8F1BBCDCu32),
                    _       => (  b ^  c ^ d,         0xCA62C1D6u32),
                };
                let tmp = a.rotate_left(5).wrapping_add(f).wrapping_add(e).wrapping_add(k).wrapping_add(w[i]);
                e=d; d=c; c=b.rotate_left(30); b=a; a=tmp;
            }
            h[0]=h[0].wrapping_add(a); h[1]=h[1].wrapping_add(b);
            h[2]=h[2].wrapping_add(c); h[3]=h[3].wrapping_add(d); h[4]=h[4].wrapping_add(e);
        }
        let mut out = [0u8;20];
        for i in 0..5 { out[i*4..i*4+4].copy_from_slice(&h[i].to_be_bytes()); }
        out
    }
    fn ws_b64(data: &[u8]) -> String {
        const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut s = String::new();
        for c in data.chunks(3) {
            let (a,b,cc) = (c[0] as usize, c.get(1).copied().unwrap_or(0) as usize, c.get(2).copied().unwrap_or(0) as usize);
            let n = (a<<16)|(b<<8)|cc;
            s.push(T[(n>>18)&63] as char); s.push(T[(n>>12)&63] as char);
            s.push(if c.len()>1 { T[(n>>6)&63] as char } else { '=' });
            s.push(if c.len()>2 { T[n&63] as char }      else { '=' });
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
                client_key = line.splitn(2, ':').nth(1).unwrap_or("").trim().to_owned();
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
    });

    let ws_src = format!(
        r#"
        (Set ws (WSConnect "ws://127.0.0.1:{}/ws"))
        (If (< ws 0) (Ret 1))
        (WSSend ws "hello-ws")
        (Set msg (WSRecv ws))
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
    let out = Command::new(exe).output().expect("Failed running Rx/CSV test");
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
    let tls_src = r#"
        (Set cert (Env "LLIR_TLS_CERT" "cert.pem"))
        (Set key (Env "LLIR_TLS_KEY" "key.pem"))
        (ServeTLS "127.0.0.1" 19096 cert key
            (Route "GET" "/tls"
                (Resp 200 "application/json" "{\"tls\":1}")))
    "#;
    let tls_prog = parse(tls_src).expect("Failed parsing ServeTLS");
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
                    thread::sleep(Duration::from_millis(250));
                    let c_out = Command::new("curl")
                        .args(["-sk", "https://127.0.0.1:19096/tls"])
                        .output();
                    let _ = child.kill();
                    let _ = child.wait();
                    if let Ok(co) = c_out {
                        let body = String::from_utf8_lossy(&co.stdout);
                        assert!(body.contains("\"tls\":1"), "ServeTLS HTTPS body={}", body);
                    }
                }
            }
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
    let _ = std::fs::remove_file(tls_exe);
}
