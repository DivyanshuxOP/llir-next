use llir_syntax::parser::parse;
use llirc::codegen::{Capabilities, Compiler};
use std::fs;
use std::path::PathBuf;
use std::process::Command;

#[test]
fn test_ffi_capability_gating() {
    let cases = [
        r#"(Fn f_open () -> Result (Set lib (Try (FFIOpen "lib.so"))) (Ret (Ok 0)))"#,
        r#"(Fn f_sym () -> Result (Set lib (Try (FFIOpen "lib.so"))) (Set f (Try (FFISym lib "sym"))) (Ret (Ok 0)))"#,
        r#"(Fn f_c0 () -> Result (Set lib (Try (FFIOpen "lib.so"))) (Set f (Try (FFISym lib "sym"))) (Set r (Try (FFICall0 f))) (Ret (Ok 0)))"#,
        r#"(Fn f_c1 () -> Result (Set lib (Try (FFIOpen "lib.so"))) (Set f (Try (FFISym lib "sym"))) (Set r (Try (FFICall1 f 1))) (Ret (Ok 0)))"#,
        r#"(Fn f_c2 () -> Result (Set lib (Try (FFIOpen "lib.so"))) (Set f (Try (FFISym lib "sym"))) (Set r (Try (FFICall2 f 1 2))) (Ret (Ok 0)))"#,
        r#"(Fn f_close () -> Result (Set lib (Try (FFIOpen "lib.so"))) (FFIClose lib) (Ret (Ok 0)))"#,
    ];

    let none_cap = Capabilities::none();
    let net_fs_cap = Capabilities::parse("net,fs").expect("parse net,fs");
    let ffi_cap = Capabilities::parse("ffi").expect("parse ffi");

    for src in cases {
        let prog = parse(src).expect("parse ffi test case");
        for denied in [&none_cap, &net_fs_cap] {
            let err = Compiler::emit_native_c_with_caps(&prog, None, denied.clone())
                .expect_err("FFI opcode must be rejected without ffi capability");
            let msg = format!("{}", err);
            assert!(
                msg.contains("Capability 'ffi' is disabled by --cap"),
                "Unexpected cap error: {}",
                msg
            );
        }
        Compiler::emit_native_c_with_caps(&prog, None, ffi_cap.clone())
            .expect("FFI opcode must compile with --cap=ffi");
    }
}

#[test]
fn test_ffi_unused_result_rejected() {
    let unused_cases = [
        r#"(Fn u_open () -> Result (FFIOpen "lib.so") (Ret (Ok 0)))"#,
        r#"(Fn u_sym () -> Result (Set lib (Try (FFIOpen "lib.so"))) (FFISym lib "sym") (Ret (Ok 0)))"#,
        r#"(Fn u_c0 () -> Result (Set lib (Try (FFIOpen "lib.so"))) (Set f (Try (FFISym lib "sym"))) (FFICall0 f) (Ret (Ok 0)))"#,
        r#"(Fn u_c1 () -> Result (Set lib (Try (FFIOpen "lib.so"))) (Set f (Try (FFISym lib "sym"))) (FFICall1 f 1) (Ret (Ok 0)))"#,
        r#"(Fn u_c2 () -> Result (Set lib (Try (FFIOpen "lib.so"))) (Set f (Try (FFISym lib "sym"))) (FFICall2 f 1 2) (Ret (Ok 0)))"#,
    ];

    for src in unused_cases {
        let prog = parse(src).expect("parse unused ffi result");
        let err = Compiler::emit_native_c(&prog).expect_err("unused FFI Result must fail");
        let msg = format!("{}", err);
        assert!(
            msg.contains("Unused Result value"),
            "Unexpected error for unused Result: {}",
            msg
        );
    }

    let ok_close = parse(
        r#"(Fn ok_close () -> Result (Set lib (Try (FFIOpen "lib.so"))) (FFIClose lib) (Ret (Ok 0)))"#,
    )
    .expect("parse standalone FFIClose");
    let c_code = Compiler::emit_native_c(&ok_close).expect("standalone FFIClose should compile");
    assert!(c_code.contains("LOAD_LIBRARY_SEARCH_SYSTEM32"));
    assert!(c_code.contains("LoadLibraryExA"));
}

#[test]
fn test_ffi_end_to_end_native_library_and_errors() {
    let lib_name = if cfg!(windows) {
        "ucrtbase.dll"
    } else {
        "libc.so.6"
    };

    let src = format!(
        r#"
(Import "std/ffi.llir")

(Fn run_checks () -> Result
    (Set missing_lib (Call ffi_open "nonexistent_llir_ffi_lib_99999.so"))
    (If (== (IsOk missing_lib) 1)
        (Ret (Fail "expected missing library to fail")))

    (Set lib (Try (Call ffi_open "{lib}")))

    (Set missing_sym (Call ffi_sym lib "nonexistent_llir_ffi_sym_99999"))
    (If (== (IsOk missing_sym) 1)
        (Ret (Fail "expected missing symbol to fail")))

    (Set fn_strlen (Try (Call ffi_sym lib "strlen")))
    (Set n_dyn (Try (Call ffi_call1 fn_strlen "hello world")))
    (Set n (Int n_dyn))
    (If (!= n 11)
        (Ret (Fail "strlen mismatch")))

    (Set fn_strcspn (Try (Call ffi_sym lib "strcspn")))
    (Set idx_dyn (Try (Call ffi_call2 fn_strcspn "abcdef" "de")))
    (Set idx (Int idx_dyn))
    (If (!= idx 3)
        (Ret (Fail "strcspn mismatch")))

    (Set closed (Call ffi_close lib))
    (If (!= closed 1)
        (Ret (Fail "ffi_close mismatch")))

    (Set closed_again (Call ffi_close lib))
    (If (!= closed_again 0)
        (Ret (Fail "expected double ffi_close to return 0")))

    (Set stale_sym (Call ffi_sym lib "strlen"))
    (If (== (IsOk stale_sym) 1)
        (Ret (Fail "expected stale library handle to fail ffi_sym")))

    (Set stale_call (Call ffi_call1 fn_strlen "hello"))
    (If (== (IsOk stale_call) 1)
        (Ret (Fail "expected stale fn handle to fail ffi_call1")))

    (Ret (Ok "ffi_ok")))

(Set res (Call run_checks))
(If (Not (IsOk res))
    (Do
        (P (Str (ResultError res)))
        (Ret 1)))
(P (Str (ResultValue res)))
(Ret 0)
"#,
        lib = lib_name
    );

    let _ = fs::create_dir_all("target");
    let pid = std::process::id();
    let llir_path = PathBuf::from(format!("target/test_ffi_e2e_{}.llir", pid));
    let mut exe_path = PathBuf::from(format!("target/test_ffi_e2e_{}", pid));
    if cfg!(windows) {
        exe_path.set_extension("exe");
    }
    let _ = fs::remove_file(&exe_path);
    fs::write(&llir_path, src).expect("write ffi e2e source");

    let compile = Command::new("cargo")
        .args([
            "run",
            "-p",
            "llirc",
            "--",
            llir_path.to_str().unwrap(),
            "-o",
            exe_path.to_str().unwrap(),
            "--cap=ffi",
        ])
        .output()
        .expect("run llirc");
    assert!(
        compile.status.success(),
        "llirc failed: {}",
        String::from_utf8_lossy(&compile.stderr)
    );

    let run = Command::new(&exe_path).output().expect("run ffi exe");
    let stdout = String::from_utf8_lossy(&run.stdout);
    let stderr = String::from_utf8_lossy(&run.stderr);
    assert!(
        run.status.success(),
        "ffi binary failed: stdout={}, stderr={}",
        stdout,
        stderr
    );
    assert_eq!(stdout.trim(), "ffi_ok");

    let _ = fs::remove_file(&llir_path);
    let _ = fs::remove_file(&exe_path);
}
