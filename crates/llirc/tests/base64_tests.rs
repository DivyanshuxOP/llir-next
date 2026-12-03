use llir_syntax::parser::parse;
use llirc::codegen::{Capabilities, Compiler};
use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn compile_and_run(src: &str, name: &str) -> String {
    let prog = parse(src).expect("parse Base64 test program");
    fs::create_dir_all("target_base64_test").expect("create test output directory");
    let exe_path = if cfg!(windows) {
        PathBuf::from(format!("target_base64_test/{name}.exe"))
    } else {
        PathBuf::from(format!("target_base64_test/{name}"))
    };
    Compiler::compile_to_binary(&prog, &exe_path).expect("compile Base64 test program");
    let out = Command::new(&exe_path)
        .output()
        .expect("run Base64 test program");
    assert!(
        out.status.success(),
        "program failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).expect("Base64 text output must be UTF-8")
}

#[test]
fn test_base64_rfc4648_text_fixtures_and_round_trip() {
    let src = r#"
        (P (Cat (B64Enc "Hello, LLIR!") "|" (B64Dec "SGVsbG8sIExMSVIh") "|"
            (B64Enc "héllo") "|" (B64Dec "aMOpbGxv") "|"
            (B64Enc "f") "|" (B64Enc "fo") "|" (B64Enc "foo") "|"
            (B64Enc "foob") "|" (B64Enc "fooba") "|" (B64Enc "foobar") "|"
            (B64Dec "Zg==") "|" (B64Dec "Zm8=") "|" (B64Dec "Zm9v") "|"
            (B64Dec "Zm9vYg==") "|" (B64Dec "Zm9vYmE=") "|" (B64Dec "Zm9vYmFy") "|"
            (B64Enc "") "|" (B64Dec "") "\n"))
    "#;
    let output = compile_and_run(src, "base64_fixtures");
    assert_eq!(
        output,
        if cfg!(windows) {
            "SGVsbG8sIExMSVIh|Hello, LLIR!|aMOpbGxv|héllo|Zg==|Zm8=|Zm9v|Zm9vYg==|Zm9vYmE=|Zm9vYmFy|f|fo|foo|foob|fooba|foobar||\r\n"
        } else {
            "SGVsbG8sIExMSVIh|Hello, LLIR!|aMOpbGxv|héllo|Zg==|Zm8=|Zm9v|Zm9vYg==|Zm9vYmE=|Zm9vYmFy|f|fo|foo|foob|fooba|foobar||\n"
        }
    );
}

#[test]
fn test_base64_rejects_malformed_noncanonical_and_nontext_bytes() {
    let src = r#"
        (Set malformed (B64Dec "SGVsbG8"))
        (Set e1 (Not (EqS (Err) "")))
        (ErrClr)
        (Set noncanonical (B64Dec "AB=="))
        (Set e2 (Not (EqS (Err) "")))
        (ErrClr)
        (Set embedded_nul (B64Dec "AA=="))
        (Set e3 (Not (EqS (Err) "")))
        (ErrClr)
        (Set invalid_utf8 (B64Dec "/w=="))
        (Set e4 (Not (EqS (Err) "")))
        (ErrClr)
        (Set invalid_alphabet (B64Dec "AB$="))
        (Set e5 (Not (EqS (Err) "")))
        (Set recovered (B64Dec "SGVsbG8="))
        (If (Not (EqS malformed "")) (Ret 1))
        (If (Not (EqS noncanonical "")) (Ret 2))
        (If (Not (EqS embedded_nul "")) (Ret 3))
        (If (Not (EqS invalid_utf8 "")) (Ret 4))
        (If (Not (EqS invalid_alphabet "")) (Ret 5))
        (If (Or (Not e1) (Or (Not e2) (Or (Not e3) (Or (Not e4) (Not e5))))) (Ret 6))
        (If (Or (Not (EqS recovered "Hello")) (Not (EqS (Err) ""))) (Ret 7))
        (P "B64_INVALID_INPUTS_REJECTED\n")
    "#;
    let output = compile_and_run(src, "base64_invalid");
    assert_eq!(
        output,
        if cfg!(windows) {
            "B64_INVALID_INPUTS_REJECTED\r\n"
        } else {
            "B64_INVALID_INPUTS_REJECTED\n"
        }
    );
}

#[test]
fn test_base64_arity_and_cap_none_compatibility() {
    for (src, expected_error) in [
        (
            r#"(Set value (B64Enc "x" "extra"))"#,
            "B64Enc expects (B64Enc text)",
        ),
        (
            r#"(Set value (B64Dec "eA==" "extra"))"#,
            "B64Dec expects (B64Dec base64)",
        ),
    ] {
        let program = parse(src).expect("parse Base64 arity test");
        let error = Compiler::emit_native_c(&program).unwrap_err().to_string();
        assert!(error.contains(expected_error), "unexpected error: {error}");
    }

    let program = parse(r#"(P (B64Dec (B64Enc "ok")))"#).expect("parse Base64 capability test");
    Compiler::emit_native_c_with_caps(&program, None, Capabilities::none())
        .expect("Base64 should compile under --cap=none");
}

#[test]
fn test_base64_standalone_c_strict_asan_ubsan() {
    let src = r#"
        (Set valid (B64Dec "SGVsbG8="))
        (ErrClr)
        (Set malformed (B64Dec "AB=="))
        (If (Or (Not (EqS valid "Hello")) (Or (Not (EqS malformed "")) (Not (Err)))) (Ret 1))
        (P "B64_STANDALONE_OK\n")
    "#;
    let prog = parse(src).expect("parse standalone Base64 test");
    let c_code = Compiler::emit_native_c(&prog).expect("emit standalone Base64 C");
    fs::create_dir_all("target_base64_test").expect("create test output directory");
    let c_path = PathBuf::from("target_base64_test/base64_standalone.c");
    fs::write(&c_path, c_code).expect("write standalone Base64 C");
    let exe_path = PathBuf::from(if cfg!(windows) {
        "target_base64_test/base64_standalone.exe"
    } else {
        "target_base64_test/base64_standalone"
    });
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
        "-fno-sanitize-recover=all",
    ])
    .arg(&c_path)
    .arg("-o")
    .arg(&exe_path);
    if cfg!(windows) {
        cmd.args(["-lws2_32", "-luser32", "-lgdi32"]);
    } else {
        cmd.args(["-lpthread", "-ldl"]);
    }
    let build = cmd.output().expect("compile standalone Base64 C");
    assert!(
        build.status.success(),
        "strict C build failed:\n{}",
        String::from_utf8_lossy(&build.stderr)
    );
    let run = Command::new(&exe_path)
        .output()
        .expect("run standalone Base64 binary");
    assert!(
        run.status.success(),
        "standalone Base64 run failed:\n{}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&run.stdout),
        if cfg!(windows) {
            "B64_STANDALONE_OK\r\n"
        } else {
            "B64_STANDALONE_OK\n"
        }
    );
}
