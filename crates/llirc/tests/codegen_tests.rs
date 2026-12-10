use llir_syntax::parser::parse;
use llirc::codegen::Compiler;
use std::path::Path;

#[test]
fn test_forwarded_string_and_single_dynamic_len_evaluation() {
    use std::fmt::Write;

    let mut src = String::new();
    for i in 0..12 {
        writeln!(src, "(Fn f{i} () (Ret (Call f{})))", i + 1).unwrap();
    }
    src.push_str(
        r#"
        (Fn f12 () (Ret "abc"))
        (Fn decode () (P "decode") (Ret (JDec "[1,2,3]")))
        (P (Cat (Call f0) "-" (Str (Len (Call decode)))))
    "#,
    );
    let program = parse(&src).unwrap();
    let exe = Path::new("target/test_forwarded_string_and_dynamic_len.exe");
    Compiler::compile_to_binary(&program, exe).unwrap();
    let output = std::process::Command::new(exe).output().unwrap();
    let _ = std::fs::remove_file(exe);
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8_lossy(&output.stdout)
            .matches("decode")
            .count(),
        1
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("abc-3"));
}

#[test]
fn test_emit_native_c_representation() {
    let prog = parse("(Ret 42)").unwrap();
    let c_code = Compiler::emit_native_c(&prog).expect("C emission failed");
    assert!(c_code.contains("return 42;"));
}

#[test]
fn test_standalone_window_without_widgets_uses_shared_ui_runtime() {
    let prog = parse(r#"(Win "window" 320 200) (Ret 0)"#).unwrap();
    let c_code = Compiler::emit_native_c(&prog).expect("C emission failed");
    assert!(c_code.contains("llir_win_create(\"window\", 320, 200);"));
    assert!(c_code.contains("if (llir_ui_win_open(title, width, height) == 0) llir_ui_run();"));
    assert!(!c_code.contains("_wc.lpfnWndProc = DefWindowProcA;"));
}

#[test]
fn test_compile_to_native_binary() {
    let prog = parse("(Ret 0)").unwrap();
    let out_exe = Path::new("target/test_output.exe");
    Compiler::compile_to_binary(&prog, out_exe).expect("Compilation to binary failed");
    assert!(out_exe.exists());
    let _ = std::fs::remove_file(out_exe);
}

#[test]
fn test_compile_and_run_math_and_print() {
    let src = r#"
        (Set x 10)
        (Set y (+ x 32))
        (If (== y 42)
            (P "computed 42\n")
            (P "failed\n"))
        (Ret y)
    "#;
    let prog = parse(src).unwrap();
    let out_exe = Path::new("target/test_math.exe");
    Compiler::compile_to_binary(&prog, out_exe).expect("Compilation failed");
    assert!(out_exe.exists());

    let output = std::process::Command::new(out_exe)
        .output()
        .expect("Failed to execute compiled binary");

    assert!(output.status.code() == Some(42));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("computed 42"));

    let _ = std::fs::remove_file(out_exe);
}

#[test]
fn test_compile_http_response_server() {
    let src = r#"
        (S)
        (B last "127.0.0.1" 9090)
        (L last)
        (A last client)
        (W client "HTTP/1.1 200 OK\r\nContent-Length: 13\r\n\r\nHello, world!")
        (C client)
        (C last)
        (Ret 0)
    "#;
    let prog = parse(src).unwrap();
    let out_exe = Path::new("target/test_http.exe");
    Compiler::compile_to_binary(&prog, out_exe).expect("Compilation failed");
    assert!(out_exe.exists());
    let _ = std::fs::remove_file(out_exe);
}

#[test]
fn test_compile_file_io() {
    let test_file = "target/test_file.txt";
    let src = format!(
        r#"
        (FW "{}" "hello from llir file io")
        (Ret 0)
    "#,
        test_file.replace('\\', "/")
    );
    let prog = parse(&src).unwrap();
    let out_exe = Path::new("target/test_file_io.exe");
    Compiler::compile_to_binary(&prog, out_exe).expect("Compilation failed");
    assert!(out_exe.exists());

    let output = std::process::Command::new(out_exe)
        .output()
        .expect("Failed to execute compiled binary");
    assert!(output.status.success());
    assert!(Path::new(test_file).exists());

    let content = std::fs::read_to_string(test_file).unwrap();
    assert_eq!(content, "hello from llir file io");

    let _ = std::fs::remove_file(out_exe);
    let _ = std::fs::remove_file(test_file);
}

#[test]
fn test_compile_gui_and_threading() {
    let src = r#"
        (Msg "LLIR Native" "Testing GUI & Threading")
        (T (Sleep 100))
        (Ret 0)
    "#;
    let prog = parse(src).unwrap();
    let out_exe = Path::new("target/test_gui_thread.exe");
    Compiler::compile_to_binary(&prog, out_exe).expect("Compilation failed");
    assert!(out_exe.exists());
    let _ = std::fs::remove_file(out_exe);
}

#[test]
fn test_compile_functions_while_and_arrays() {
    let src = r#"
        (Fn square (x)
            (Ret (* x x)))

        (Arr numbers 5)
        (Put numbers 0 (Call square 4))

        (Set val (Get numbers 0))
        (If (== val 16)
            (P "square worked: 16\n")
            (P "failed\n"))

        (Set count 0)
        (While (< count 3)
            (P count)
            (Set count (+ count 1)))

        (Ret val)
    "#;
    let prog = parse(src).unwrap();
    let out_exe = Path::new("target/test_advanced.exe");
    Compiler::compile_to_binary(&prog, out_exe).expect("Compilation failed");
    assert!(out_exe.exists());

    let output = std::process::Command::new(out_exe)
        .output()
        .expect("Failed to execute compiled binary");
    assert!(output.status.code() == Some(16));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("square worked: 16"));
    assert!(stdout.contains("0\r\n1\r\n2\r\n") || stdout.contains("0\n1\n2\n"));

    let _ = std::fs::remove_file(out_exe);
}

#[test]
fn test_for_range_loop_codegen_and_exec() {
    let src = r#"
        (Set total 0)
        (For i 0 5
            (P i)
            (Set total (+ total i)))
        (Ret total)
    "#;
    let prog = parse(src).expect("Failed to parse For loop");
    let c_code = Compiler::emit_native_c(&prog).expect("Failed to emit C");
    assert!(c_code.contains("for (llir_v_i = 0; llir_v_i < _fe_1; llir_v_i++)"));

    let out_exe = Path::new("target/test_for_loop.exe");
    Compiler::compile_to_binary(&prog, out_exe).expect("Failed to compile For loop");
    let output = std::process::Command::new(out_exe)
        .output()
        .expect("Failed to run For binary");
    let _ = std::fs::remove_file(out_exe);
    assert_eq!(output.status.code(), Some(10));
}

#[test]
fn test_error_messages_include_line_col() {
    let bad_lex = "(Set x 1)\n(P \"unterminated)";
    let err_lex = llir_syntax::parser::parse_with_spans(bad_lex)
        .unwrap_err()
        .to_string();
    assert!(
        err_lex.starts_with("2:"),
        "Expected line 2 error, got: {}",
        err_lex
    );

    let bad_paren = "(Set x 1)\n  (Set y 2";
    let err_paren = llir_syntax::parser::parse_with_spans(bad_paren)
        .unwrap_err()
        .to_string();
    assert!(
        err_paren.starts_with("2:3:"),
        "Expected 2:3 error, got: {}",
        err_paren
    );

    let bad_cg = "(Set x 1)\n(Set x \"oops\")";
    let (prog, spans) = llir_syntax::parser::parse_with_spans(bad_cg).unwrap();
    let err_cg = Compiler::emit_native_c_spanned(&prog, Some(&spans))
        .unwrap_err()
        .to_string();
    assert!(
        err_cg.starts_with("2:1:"),
        "Expected 2:1 codegen error, got: {}",
        err_cg
    );
}

#[test]
fn test_trigraph_string_vget_single_eval_and_zero_arg_ret() {
    let src = r#"
        (Set calls 0)
        (Fn next_idx () -> Int
            (Set calls (+ calls 1))
            (Ret 0))
        (Fn empty_str ((flag Int)) -> Str
            (If (== flag 1) (Ret))
            (Ret "ok"))
        (Set v (V 42))
        (Set got (Int (VGet v (Call next_idx))))
        (If (!= calls 1) (Ret 1))
        (If (!= got 42) (Ret 2))
        (If (Not (EqS (Call empty_str 1) "")) (Ret 3))
        (Set tri "??/??\"")
        (If (!= (Len tri) 6) (Ret 4))
        (Ret 0)
    "#;
    let program = parse(src).unwrap();
    let bin = std::env::temp_dir().join(format!(
        "llir_batch1_cg_{}{}",
        std::process::id(),
        if cfg!(windows) { ".exe" } else { "" }
    ));
    Compiler::compile_to_binary(&program, &bin).unwrap();
    let out = std::process::Command::new(&bin).output().unwrap();
    let _ = std::fs::remove_file(&bin);
    assert!(
        out.status.success(),
        "compiled binary failed with code {:?}",
        out.status.code()
    );
}
