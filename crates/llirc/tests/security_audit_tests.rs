use llir_syntax::parser::parse;
use llirc::codegen::Compiler;
use std::fs;
use std::path::Path;

// ============================================================================
// Baseline Safe Boundary Tests (Currently Passing)
// ============================================================================

#[test]
fn test_lexer_rejects_unterminated_string_and_i32_overflow() {
    assert!(parse("(P \"unterminated)").is_err());
    assert!(parse("(Ret 2147483648)").is_err());
    assert!(parse("(Ret -2147483649)").is_err());
}

#[test]
fn test_print_const_string_uses_safe_percent_s_format() {
    let prog = parse("(P \"%s%n%x\")").unwrap();
    let c_code = Compiler::emit_native_c(&prog).expect("C emission failed");
    assert!(
        c_code.contains("printf(\"%s\", \"%s%n%x\")"),
        "ConstStr print should never pass user string directly as printf format string"
    );
}

#[test]
fn test_empty_program_emits_valid_c() {
    let prog = parse("").unwrap();
    let c_code = Compiler::emit_native_c(&prog).expect("Empty program failed");
    assert!(c_code.contains("int main("));
}

// ============================================================================
// Security & Stability Audit Tests (Pending Hardening)
// ============================================================================

#[test]
fn test_malformed_binary_op_arity_returns_err_instead_of_panic() {
    for src in ["(P (+))", "(P (+ 1))", "(Set x (-))", "(If (== 1) (Ret 0))"] {
        let prog = parse(src).unwrap();
        let res = Compiler::emit_native_c(&prog);
        assert!(
            res.is_err(),
            "Malformed expression `{}` should return Err, not panic or emit invalid C",
            src
        );
    }
}

#[test]
fn test_malformed_get_and_call_arity_returns_err_instead_of_panic() {
    for src in ["(P (Get arr))", "(P (Get))", "(P (Call))"] {
        let prog = parse(src).unwrap();
        let res = Compiler::emit_native_c(&prog);
        assert!(
            res.is_err(),
            "Malformed expression `{}` should return Err, not panic",
            src
        );
    }
}

#[test]
fn test_malformed_statement_arity_is_rejected() {
    for src in ["(Set x)", "(Arr a)", "(Put a 0)", "(Exec)", "(KVSet \"k\")", "(FW \"p\")"] {
        let prog = parse(src).unwrap();
        let res = Compiler::emit_native_c(&prog);
        assert!(
            res.is_err(),
            "Malformed statement `{}` should return CompileError instead of silently dropping",
            src
        );
    }
}

#[test]
fn test_deeply_nested_parens_returns_error_instead_of_stack_overflow() {
    let depth = 20_000;
    let mut src = "(".repeat(depth);
    src.push('0');
    src.push_str(&")".repeat(depth));
    let res = parse(&src);
    assert!(res.is_err(), "Deeply nested input should fail with ParseError, not stack overflow");
}

#[test]
fn test_rejects_c_code_injection_in_identifiers() {
    let malicious_inputs = [
        "(Set x=0,y[1] 1)",
        "(Fn bad(){};int\u{0009}x () (Ret 0))",
        "(P (Call system 0))",
        "(Set int 5)",
        "(Set _cmd 5)",
    ];
    for src in malicious_inputs {
        let rejected = match parse(src) {
            Err(_) => true,
            Ok(prog) => Compiler::emit_native_c(&prog).is_err(),
        };
        assert!(
            rejected,
            "Invalid or reserved identifier in `{}` must be rejected at compile time",
            src
        );
    }
}

#[test]
fn test_rejects_c_code_injection_in_bind_ip() {
    let src = r#"(S)(B last "127.0.0.1\");abort();//" 8080)"#;
    let prog = parse(src).unwrap();
    let res = Compiler::emit_native_c(&prog);
    assert!(
        res.is_err(),
        "Bind should validate IP address format and reject unescaped C injection payloads"
    );
}

#[test]
fn test_http_avoids_shell_command_injection() {
    let prog = parse(r#"(Http "GET" "http://127.0.0.1/$(echo_test)")"#).unwrap();
    let c_code = Compiler::emit_native_c(&prog).expect("Should either reject or emit non-shell exec");
    assert!(
        !c_code.contains("system("),
        "Http must not pass URL/payload strings to shell via system()"
    );
}

#[test]
fn test_string_opcodes_reject_integer_operands() {
    for src in [
        "(Set x 42)(Exec x)",
        "(Set x 42)(Http \"GET\" x)",
        "(FR 123)",
        "(FW \"target/audit_fw.txt\" 123)",
        "(Msg 1 2)",
        "(KVSet 123 \"val\")",
        "(KVGet 123)",
    ] {
        let prog = parse(src).unwrap();
        let res = Compiler::emit_native_c(&prog);
        assert!(
            res.is_err(),
            "String-expecting opcode in `{}` must reject integer operand at compile time",
            src
        );
    }
}

#[test]
fn test_socket_write_rejects_integer_payload() {
    let prog = parse("(S)(W last 42)").unwrap();
    let res = Compiler::emit_native_c(&prog);
    assert!(
        res.is_err(),
        "Socket Write must not cast an integer expression to (char*)"
    );
}

#[test]
fn test_kv_rejects_path_traversal_and_overlong_keys() {
    let long_key = "a".repeat(300);
    let long_src = format!("(KVSet \"{}\" \"v\")", long_key);
    for src in [
        "(KVSet \"../../etc/passwd\" \"x\")",
        "(KVSet \"sub/../../escape\" \"x\")",
        "(KVGet \"..\\\\..\\\\secret\")",
        long_src.as_str(),
    ] {
        let prog = parse(src).unwrap();
        let res = Compiler::emit_native_c(&prog);
        assert!(
            res.is_err(),
            "KV operation `{}` with traversal/overlong key must be rejected",
            src
        );
    }
}

#[test]
fn test_arr_rejects_non_positive_and_excessive_sizes() {
    for src in ["(Arr a 0)", "(Arr a -5)", "(Arr a 100000000)"] {
        let prog = parse(src).unwrap();
        let res = Compiler::emit_native_c(&prog);
        assert!(
            res.is_err(),
            "Array declaration `{}` with invalid/excessive size must be rejected",
            src
        );
    }
}

#[test]
fn test_arr_dynamic_size_compiles_cleanly_or_is_rejected() {
    let prog = parse("(Set n 4)(Arr a n)(Put a 0 42)(Ret (Get a 0))").unwrap();
    let out_exe = Path::new("target/test_audit_dyn_arr.exe");
    let res = Compiler::compile_to_binary(&prog, out_exe);
    let _ = fs::remove_file(out_exe);
    assert!(
        res.is_ok(),
        "Dynamic array size must compile cleanly (e.g. via heap allocation with cleanup) or be cleanly handled: {:?}",
        res.err()
    );
}

#[test]
fn test_put_get_out_of_bounds_is_trapped() {
    let prog = parse("(Arr a 4)(Put a 100 999)(Ret 0)").unwrap();
    let out_exe = Path::new("target/test_audit_oob.exe");
    if Compiler::compile_to_binary(&prog, out_exe).is_ok() {
        let output = std::process::Command::new(out_exe).output().unwrap();
        let _ = fs::remove_file(out_exe);
        assert!(
            !output.status.success(),
            "Out-of-bounds Put must abort/fail safely rather than silently corrupting stack memory"
        );
    }
}

#[test]
fn test_division_by_zero_and_int_min_overflow_are_guarded() {
    let prog = parse("(Set a 10)(Set b 0)(P (/ a b))(Ret 0)").unwrap();
    let c_code = Compiler::emit_native_c(&prog).unwrap();
    assert!(
        !c_code.contains("(a / b)"),
        "Raw unguarded `(a / b)` triggers C UB / SIGFPE on divisor 0 or INT_MIN / -1"
    );
}

#[test]
fn test_int32_min_literal_emitted_safely_for_c() {
    let prog = parse("(P -2147483648)(Ret 0)").unwrap();
    let c_code = Compiler::emit_native_c(&prog).unwrap();
    assert!(
        !c_code.contains("-2147483648"),
        "INT32_MIN should be emitted as (-2147483647 - 1) so C preserves int type for %d"
    );
}

#[test]
fn test_nested_thread_compiles_and_releases_thread_resources() {
    let prog = parse("(If 1 (T (Sleep 10)))(Ret 0)").unwrap();
    let c_code = Compiler::emit_native_c(&prog).unwrap();
    assert!(
        c_code.contains("llir_thread_1"),
        "Nested Thread must be discovered by pre-scan"
    );
    assert!(
        c_code.contains("CloseHandle") || c_code.contains("WaitForSingleObject"),
        "Win32 thread HANDLE must be closed or joined"
    );
    assert!(
        c_code.contains("pthread_detach") || c_code.contains("pthread_join"),
        "POSIX pthread_t must be detached or joined"
    );
}

#[test]
fn test_close_evaluates_socket_expression_only_once() {
    let prog = parse("(Fn next_fd () (Ret 0))(C (Call next_fd))(Ret 0)").unwrap();
    let c_code = Compiler::emit_native_c(&prog).unwrap();
    let call_count = c_code.matches("next_fd()").count();
    assert_eq!(
        call_count, 1,
        "Close must evaluate socket expression once into a temporary, found {} occurrences",
        call_count
    );
}

#[test]
fn test_bind_zero_initializes_sockaddr_and_checks_errors() {
    let prog = parse("(S)(B last \"127.0.0.1\" 9090)(Ret 0)").unwrap();
    let c_code = Compiler::emit_native_c(&prog).unwrap();
    assert!(
        c_code.contains("struct sockaddr_in addr = {0}") || c_code.contains("memset(&addr"),
        "sockaddr_in must be zero-initialized before use"
    );
}

#[test]
fn test_compile_to_binary_does_not_clobber_existing_c_file() {
    let _ = fs::create_dir_all("target");
    let user_c = Path::new("target/audit_user_preserved.c");
    let out_exe = Path::new("target/audit_user_preserved.exe");
    let sentinel = "// user-authored C file that must not be overwritten";
    fs::write(user_c, sentinel).unwrap();

    let prog = parse("(Ret 0)").unwrap();
    let _ = Compiler::compile_to_binary(&prog, out_exe);

    let after = fs::read_to_string(user_c).unwrap_or_default();
    let _ = fs::remove_file(user_c);
    let _ = fs::remove_file(out_exe);

    assert_eq!(
        after, sentinel,
        "compile_to_binary must use a unique private temp path, not clobber <out>.c"
    );
}

// ============================================================================
// Pentest, Exploitation, SSRF, Smuggling, Checksum, Injection & Leak Tests
// ============================================================================

#[test]
fn test_pentest_http_rejects_non_http_schemes_and_restricts_curl_redir() {
    let src = r#"
        (Set f (Http "GET" "file:///etc/passwd"))
        (Set ef (Err))
        (Set g (Http "GET" "gopher://127.0.0.1:6379/_INFO"))
        (Set eg (Err))
        (Set d (Http "GET" "dict://127.0.0.1:11211/stats"))
        (If (Not (EqS f "")) (Ret 1))
        (If (Not (Has ef "scheme")) (Ret 2))
        (If (Not (EqS g "")) (Ret 3))
        (If (Not (Has eg "scheme")) (Ret 4))
        (If (Not (EqS d "")) (Ret 5))
        (P "SSRF_BLOCKED_OK\n")
        (Ret 0)
    "#;
    let prog = parse(src).unwrap();
    let c_code = Compiler::emit_native_c(&prog).unwrap();
    assert!(
        c_code.contains("\"--proto\", \"=http,https\"") || c_code.contains("\"--proto\"") && c_code.contains("\"=http,https\""),
        "curl fallback must restrict protocols to http/https"
    );
    assert!(
        c_code.contains("CURLOPT_PROTOCOLS") && c_code.contains("CURLOPT_REDIR_PROTOCOLS"),
        "libcurl in-process path must enforce protocol allowlist"
    );

    let exe = Path::new("target/test_pentest_ssrf.exe");
    Compiler::compile_to_binary(&prog, exe).expect("SSRF test compile failed");
    let out = std::process::Command::new(exe).output().expect("SSRF test run failed");
    let _ = fs::remove_file(exe);
    assert!(
        out.status.success(),
        "SSRF test failed ({:?}): {}",
        out.status.code(),
        String::from_utf8_lossy(&out.stdout)
    );
    assert!(String::from_utf8_lossy(&out.stdout).contains("SSRF_BLOCKED_OK"));
}

#[test]
fn test_pentest_http_and_ws_reject_crlf_injection() {
    let src = r#"
        (Set r1 (Http "GET" "http://127.0.0.1:9/x\r\nEvil: injected"))
        (Set w1 (WSConnect "ws://127.0.0.1:9/chat\r\nEvil: injected"))
        (If (Not (EqS r1 "")) (Ret 1))
        (If (>= w1 0) (Ret 2))
        (P "CRLF_BLOCKED_OK\n")
        (Ret 0)
    "#;
    let prog = parse(src).unwrap();
    let exe = Path::new("target/test_pentest_crlf.exe");
    Compiler::compile_to_binary(&prog, exe).expect("CRLF test compile failed");
    let out = std::process::Command::new(exe).output().expect("CRLF test run failed");
    let _ = fs::remove_file(exe);
    assert!(
        out.status.success(),
        "CRLF test failed ({:?}): {}",
        out.status.code(),
        String::from_utf8_lossy(&out.stdout)
    );
    assert!(String::from_utf8_lossy(&out.stdout).contains("CRLF_BLOCKED_OK"));
}

#[test]
fn test_pentest_import_blocks_absolute_and_parent_traversal() {
    use llir_syntax::parser::parse_with_imports;
    let base = std::env::temp_dir().join(format!("llir_imp_sec_{}", std::process::id()));
    let proj = base.join("proj");
    let sub = proj.join("sub");
    let _ = fs::create_dir_all(&sub);
    fs::write(base.join("outside.llir"), "(Set leaked 1)\n").unwrap();
    fs::write(sub.join("ok.llir"), "(Set ok_mod 77)\n").unwrap();

    // 1. Valid subdir import inside root succeeds
    let valid_res = parse_with_imports("(Import \"sub/ok.llir\")\n(Ret ok_mod)", Some(&proj));
    assert!(valid_res.is_ok(), "Subdir import inside root should succeed: {:?}", valid_res.err());

    // 2. Parent traversal escaping root must be rejected
    let esc_res = parse_with_imports("(Import \"../outside.llir\")\n(Ret 0)", Some(&proj));
    assert!(esc_res.is_err(), "Parent traversal Import outside root must fail");

    // 3. Absolute path must be rejected
    let abs_outside = base.join("outside.llir");
    let abs_src = format!("(Import \"{}\")\n(Ret 0)", abs_outside.display().to_string().replace('\\', "\\\\"));
    let abs_res = parse_with_imports(&abs_src, Some(&proj));
    assert!(abs_res.is_err(), "Absolute Import path must fail");

    let _ = fs::remove_dir_all(&base);
}

#[test]
fn test_pentest_serve_blocks_smuggling_and_handles_split_headers() {
    use std::io::{Read, Write};
    use std::net::TcpStream;
    use std::thread;
    use std::time::Duration;

    let srv_src = r#"
        (Serve "127.0.0.1" 19197
            (Route "GET" "/ping"
                (Resp 200 "text/plain" "pong"))
            (Route "POST" "/api"
                (Resp 200 "text/plain" (ReqBody))))
    "#;
    let prog = parse(srv_src).unwrap();
    let exe = Path::new("target/test_pentest_serve.exe");
    Compiler::compile_to_binary(&prog, exe).expect("Serve pentest compile failed");
    let mut child = std::process::Command::new(exe).spawn().expect("spawn Serve");

    // Wait up to 3s for port 19197
    let mut connected = false;
    for _ in 0..30 {
        if TcpStream::connect("127.0.0.1:19197").is_ok() {
            connected = true;
            break;
        }
        thread::sleep(Duration::from_millis(50));
    }
    assert!(connected, "Serve did not bind 127.0.0.1:19197 in time");

    let send_raw = |chunks: &[&[u8]], pause_ms: u64| -> String {
        let mut s = TcpStream::connect("127.0.0.1:19197").unwrap();
        s.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        for (idx, c) in chunks.iter().enumerate() {
            if idx > 0 && pause_ms > 0 {
                thread::sleep(Duration::from_millis(pause_ms));
            }
            s.write_all(c).unwrap();
        }
        let mut out = String::new();
        let _ = s.read_to_string(&mut out);
        out
    };

    // 1. Split TCP header segments should succeed 200 OK -> "pong"
    let r_split = send_raw(&[b"GET /ping", b" HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n"], 25);
    assert!(r_split.starts_with("HTTP/1.1 200 OK") && r_split.ends_with("pong"), "split hdr resp={}", r_split);

    // 2. Duplicate Content-Length (CL.CL smuggling) -> 400 Bad Request
    let r_clcl = send_raw(
        &[b"POST /api HTTP/1.1\r\nHost: x\r\nContent-Length: 5\r\nContent-Length: 10\r\n\r\nhellohello"],
        0,
    );
    assert!(r_clcl.starts_with("HTTP/1.1 400 Bad Request"), "CL.CL resp={}", r_clcl);

    // 3. Content-Length + Transfer-Encoding (CL.TE smuggling) -> 400 Bad Request
    let r_clte = send_raw(
        &[b"POST /api HTTP/1.1\r\nHost: x\r\nContent-Length: 5\r\nTransfer-Encoding: chunked\r\n\r\nhello"],
        0,
    );
    assert!(r_clte.starts_with("HTTP/1.1 400 Bad Request"), "CL.TE resp={}", r_clte);

    // 4. Negative Content-Length -> 400 Bad Request
    let r_neg = send_raw(
        &[b"POST /api HTTP/1.1\r\nHost: x\r\nContent-Length: -1\r\n\r\n"],
        0,
    );
    assert!(r_neg.starts_with("HTTP/1.1 400 Bad Request"), "neg CL resp={}", r_neg);

    let _ = child.kill();
    let _ = child.wait();
    let _ = fs::remove_file(exe);
}

#[test]
fn test_pentest_sql_injection_and_comment_binding() {
    let db = std::env::temp_dir().join(format!("llir_sqli_{}.db", std::process::id()));
    let _ = fs::remove_file(&db);
    let db_str = db.to_string_lossy().replace('\\', "\\\\");
    let src = format!(
        r#"
        (Set db "{}")
        (SQLExec db "CREATE TABLE users (id INTEGER PRIMARY KEY, name TEXT, role TEXT)")
        (SQLExec db "INSERT INTO users (name, role) VALUES (?, ?)" "alice" "user")
        (Set inj1 (SQL db "SELECT name FROM users WHERE name = ?" "alice' OR '1'='1"))
        (Set inj2 (SQL db "SELECT name FROM users WHERE name = ?" "'; DROP TABLE users; --"))
        (Set alive (SQL db "SELECT name FROM users -- ignore ? comment\nWHERE name = ?" "alice"))
        (If (Not (EqS inj1 "[]")) (Ret 1))
        (If (Not (EqS inj2 "[]")) (Ret 2))
        (If (Not (Has alive "alice")) (Ret 3))
        (P "SQLI_DEFENDED_OK\n")
        (Ret 0)
        "#,
        db_str
    );
    let prog = parse(&src).unwrap();
    let exe = Path::new("target/test_pentest_sqli.exe");
    Compiler::compile_to_binary(&prog, exe).expect("SQLi compile failed");
    let out = std::process::Command::new(exe).output().expect("SQLi run failed");
    let _ = fs::remove_file(exe);
    let _ = fs::remove_file(&db);
    assert!(
        out.status.success(),
        "SQLi test failed ({:?}): {}",
        out.status.code(),
        String::from_utf8_lossy(&out.stdout)
    );
    assert!(String::from_utf8_lossy(&out.stdout).contains("SQLI_DEFENDED_OK"));
}

#[test]
fn test_checksum_sha256_and_hmac_rfc_vectors() {
    // NIST SHA-256 vectors + RFC 4231 Test Case #2 ("Jefe" / "what do ya want for nothing?")
    let src = r#"
        (If (Not (EqS (SHA256 "") "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855")) (Ret 1))
        (If (Not (EqS (SHA256 "abc") "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")) (Ret 2))
        (If (Not (EqS (HMAC "Jefe" "what do ya want for nothing?") "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843")) (Ret 3))
        (P "CHECKSUM_OK\n")
        (Ret 0)
    "#;
    let prog = parse(src).unwrap();
    let exe = Path::new("target/test_checksum_vectors.exe");
    Compiler::compile_to_binary(&prog, exe).expect("Checksum compile failed");
    let out = std::process::Command::new(exe).output().expect("Checksum run failed");
    let _ = fs::remove_file(exe);
    assert!(
        out.status.success(),
        "Checksum vector test failed ({:?}): {}",
        out.status.code(),
        String::from_utf8_lossy(&out.stdout)
    );
    assert!(String::from_utf8_lossy(&out.stdout).contains("CHECKSUM_OK"));
}

#[test]
fn test_security_asan_ubsan_leaks_redos_malformed_inputs() {
    let src = r#"
        ; 1. Pathological ReDoS must abort fast and return 0 without hanging
        (If (!= (RxMatch "(a+)+$" "aaaaaaaaaaaaaaaaaaaaaaa!") 0) (Ret 1))
        ; 2. Unclosed char class inside group must not read out-of-bounds
        (Set bad_rx (RxMatch "([a)" "abc"))
        (If (!= bad_rx 0) (Ret 5))
        ; 3. Malformed CSV (escaped quote on row 1, unclosed quote on row 2)
        (Set csv_rows (CSVDec "\"a\"\"b\",ok\n\"unclosed,field"))
        (If (!= (VLen csv_rows) 2) (Ret 2))
        ; 4. Malformed JSON must fail cleanly (Nil) without leaks
        (Set bad_j (JDec "{\"k\":[1,2"))
        (If (!= (VLen (JPath bad_j "k")) 0) (Ret 6))
        (If (!= (MHas (M "a" 1) "b") 0) (Ret 3))
        ; 5. Non-finite float JSON encoding must emit valid JSON null instead of nan/inf
        (Set inf_v (Flt "inf"))
        (Set jf (JEnc (M "val" inf_v)))
        (If (Not (Has jf "null")) (Ret 4))
        ; 6. Heavy iteration stress over DynVec/DynMap/Regex/CSV
        (Set tmp_v (CSVDec "x"))
        (Set tmp_r "")
        (Set tmp_j (JDec "{}"))
        (For i 0 200
            (Set tmp_v (CSVDec "a,b,c\n1,2,3"))
            (Set tmp_r (RxRep "([a-z]+)" "abc-123" "[$1]"))
            (Set tmp_j (JDec "{\"x\":42}")))
        (If (!= (VLen tmp_v) 2) (Ret 7))
        (If (!= (Int (JGet tmp_j "x")) 42) (Ret 8))
        (If (Not (Has tmp_r "[abc]")) (Ret 9))
        (Ret 0)
    "#;
    let prog = parse(src).expect("Failed parsing security stress test");
    let mut c_code = Compiler::emit_native_c(&prog).expect("Failed emitting C");

    // Verify zero residual arena allocations after llir_cleanup() by calling an explicit audit wrapper
    let marker = "return 0;\n}\n";
    assert!(c_code.contains("int main("), "Expected main function");
    c_code = c_code.replace(
        marker,
        "    llir_cleanup();\n    if (g_llir_arena.alloc_count != 0) { fprintf(stderr, \"ARENA_LEAK:%zu\\n\", g_llir_arena.alloc_count); return 99; }\n    return 0;\n}\n",
    );

    let _ = fs::create_dir_all("target");
    let c_path = Path::new("target/test_sec_asan_stress.c");
    let exe_path = Path::new("target/test_sec_asan_stress.exe");
    fs::write(c_path, c_code).unwrap();

    let compiler = if cfg!(windows) { "clang" } else { "gcc" };
    let mut cmd = std::process::Command::new(compiler);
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
    let build = cmd.output().expect("Failed compiling ASan security stress test");
    let _ = fs::remove_file(c_path);
    assert!(
        build.status.success(),
        "Strict -Werror ASan+UBSan build failed:\n{}",
        String::from_utf8_lossy(&build.stderr)
    );

    let run = std::process::Command::new(exe_path).output().expect("Failed running ASan security stress test");
    let _ = fs::remove_file(exe_path);
    assert!(
        run.status.success(),
        "ASan+UBSan+Leak stress test failed ({:?}): stdout={} stderr={}",
        run.status.code(),
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );
}

