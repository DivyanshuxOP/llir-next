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
