use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn check_fixture(name: &str, source: &str) -> (PathBuf, PathBuf) {
    let _ = fs::create_dir_all("target");
    let input = PathBuf::from(format!("target/{}_{}.llir", name, std::process::id()));
    let mut output = input.clone();
    if cfg!(windows) {
        output.set_extension("exe");
    } else {
        output.set_extension("");
    }
    let _ = fs::remove_file(&output);
    fs::write(&input, source).unwrap();
    (input, output)
}

#[test]
fn test_cli_version_flag() {
    let output = Command::new("cargo")
        .args(["run", "-p", "llirc", "--", "--version"])
        .output()
        .expect("failed to execute process");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success());
    assert!(stdout.contains("llirc 1.0.0"));
}

#[test]
fn test_cli_compile_source_file_to_exe() {
    let test_src = "target/test_server.llir";
    let test_out = "target/test_server.exe";
    let _ = fs::create_dir_all("target");
    fs::write(test_src, "(Ret 0)").unwrap();

    let output = Command::new("cargo")
        .args(["run", "-p", "llirc", "--", test_src, "-o", test_out])
        .output()
        .expect("failed to run llirc");

    assert!(output.status.success());
    assert!(Path::new(test_out).exists());

    let _ = fs::remove_file(test_src);
    let _ = fs::remove_file(test_out);
}

#[test]
fn test_cli_compile_exec_opcode_declares_system_in_thin_runtime_header() {
    let (input, output_path) = check_fixture(
        "test_cli_exec_system_declaration",
        "(Exec \"exit 0\") (Ret 0)",
    );
    let output = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .arg(&input)
        .arg("-o")
        .arg(&output_path)
        .output()
        .expect("failed to compile Exec opcode program");
    let stderr = String::from_utf8_lossy(&output.stderr);
    let _ = fs::remove_file(&input);
    let _ = fs::remove_file(&output_path);
    assert!(
        output.status.success(),
        "generated C must declare system() under strict C11; stderr: {stderr}"
    );
}

#[test]
fn test_cli_run_scripting_mode() {
    let script_path = "target/test_script.llir";
    let _ = fs::create_dir_all("target");
    fs::write(script_path, "(P \"Hello from LLIR script!\\n\")(Ret 0)").unwrap();

    let output = Command::new("cargo")
        .args(["run", "-p", "llirc", "--", "run", script_path])
        .output()
        .expect("failed to execute process");

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success());
    assert!(stdout.contains("Hello from LLIR script!"));

    let _ = fs::remove_file(script_path);
}

#[test]
fn test_cli_help_lists_watch_mode() {
    let output = Command::new("cargo")
        .args(["run", "-p", "llirc", "--", "--help"])
        .output()
        .expect("failed to execute llirc --help");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success());
    assert!(
        stdout.contains("watch"),
        "Help should list watch mode: {}",
        stdout
    );
    assert!(
        stdout.contains("llirc check"),
        "Help should list check mode: {}",
        stdout
    );
}

#[test]
fn test_cli_error_reports_line_col() {
    let bad_path = "target/test_bad_line_col.llir";
    let _ = fs::create_dir_all("target");
    fs::write(bad_path, "(Set ok 1)\n(Set bad (+ 1 \"nope\"))").unwrap();

    let output = Command::new("cargo")
        .args(["run", "-p", "llirc", "--", bad_path])
        .output()
        .expect("failed to execute llirc");
    let _ = fs::remove_file(bad_path);
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("2:1:"),
        "Expected 2:1 location in stderr: {}",
        stderr
    );
}

#[test]
fn test_cli_check_validates_without_creating_binary_output() {
    let (input, output_path) =
        check_fixture("test_cli_check_ok", "(Set value (+ 1 2)) (Ret value)");
    let output = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .arg("check")
        .arg(&input)
        .output()
        .expect("failed to execute llirc check");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let _ = fs::remove_file(&input);
    assert!(
        output.status.success(),
        "check should accept valid LLIR; stdout: {stdout}; stderr: {stderr}"
    );
    assert!(
        stderr.is_empty(),
        "default check must not emit timing noise: {stderr}"
    );
    assert!(stdout.contains("Checked"), "unexpected output: {stdout}");
    assert!(
        !output_path.exists(),
        "check must not create a native executable at {}",
        output_path.display()
    );
}

#[test]
fn test_cli_check_rejects_semantic_error() {
    let (input, _) = check_fixture(
        "test_cli_check_type_error",
        "(Set bad (+ 1 \"not-an-integer\")) (Ret 0)",
    );
    let output = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .arg("check")
        .arg(&input)
        .output()
        .expect("failed to execute llirc check");
    let stderr = String::from_utf8_lossy(&output.stderr);
    let _ = fs::remove_file(&input);
    assert!(!output.status.success(), "check accepted invalid LLIR");
    assert!(
        stderr.contains("Compilation Error"),
        "expected a compiler diagnostic, got: {stderr}"
    );
}

#[test]
fn test_cli_check_rejects_undeclared_identifier_after_type_inference() {
    let (input, _) = check_fixture(
        "test_cli_check_undeclared_identifier",
        "(P (+ missing_value 1)) (Ret 0)",
    );
    let output = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .arg("check")
        .arg(&input)
        .output()
        .expect("failed to execute llirc check");
    let stderr = String::from_utf8_lossy(&output.stderr);
    let _ = fs::remove_file(&input);
    assert!(
        !output.status.success(),
        "check accepted an undeclared identifier"
    );
    assert!(
        stderr.contains("Use of undeclared variable 'missing_value'"),
        "expected an undeclared-variable diagnostic, got: {stderr}"
    );
}

#[test]
fn test_cli_check_enforces_capability_flags() {
    let (input, _) = check_fixture("test_cli_check_cap", "(P (FE \"missing.txt\")) (Ret 0)");
    let output = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .arg("check")
        .arg(&input)
        .arg("--cap=none")
        .output()
        .expect("failed to execute llirc check");
    let stderr = String::from_utf8_lossy(&output.stderr);
    let _ = fs::remove_file(&input);
    assert!(
        !output.status.success(),
        "check accepted a disabled capability"
    );
    assert!(
        stderr.contains("disabled by --cap"),
        "expected a capability diagnostic, got: {stderr}"
    );
}

#[test]
fn test_cli_check_rejects_unknown_option() {
    let (input, _) = check_fixture("test_cli_check_unknown", "(Ret 0)");
    let unknown = "--llir-unknown-option";
    let output = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .arg("check")
        .arg(&input)
        .arg(unknown)
        .output()
        .expect("failed to execute llirc check");
    let stderr = String::from_utf8_lossy(&output.stderr);
    let _ = fs::remove_file(&input);
    assert!(
        !output.status.success(),
        "check ignored an unsupported option"
    );
    assert!(
        stderr.contains(unknown),
        "expected the unsupported option in stderr, got: {stderr}"
    );
}

#[test]
fn test_cli_check_emits_opt_in_json_timings_to_stderr() {
    let (input, _) = check_fixture("test_cli_check_timings", "(Set value (+ 1 2)) (Ret value)");
    let output = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .arg("check")
        .arg(&input)
        .arg("--timings=json")
        .output()
        .expect("failed to execute llirc check with timings");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let _ = fs::remove_file(&input);
    assert!(
        output.status.success(),
        "timed check failed; stdout: {stdout}; stderr: {stderr}"
    );
    assert!(stdout.contains("Checked"), "unexpected stdout: {stdout}");
    assert!(
        stderr.starts_with('{'),
        "timings must be JSON on stderr: {stderr}"
    );
    assert!(
        stderr.contains("\"schema_version\":1"),
        "missing schema: {stderr}"
    );
    assert!(
        stderr.contains("\"status\":\"ok\""),
        "missing status: {stderr}"
    );
    assert!(
        stderr.contains("\"import\":"),
        "missing import/read timing: {stderr}"
    );
    assert!(
        stderr.contains("\"lex\":"),
        "missing lexer timing: {stderr}"
    );
    assert!(
        stderr.contains("\"parse\":"),
        "missing parser timing: {stderr}"
    );
    assert!(
        stderr.contains("\"codegen\":"),
        "missing codegen timing: {stderr}"
    );
    assert!(
        stderr.contains("\"analysis\":"),
        "missing semantic analysis timing: {stderr}"
    );
    assert!(
        stderr.contains("\"codegen_setup\":"),
        "missing codegen setup timing: {stderr}"
    );
    assert!(
        stderr.contains("\"type_inference\":"),
        "missing function type-inference timing: {stderr}"
    );
    assert!(
        stderr.contains("\"symbol_analysis\":"),
        "missing symbol/worker analysis timing: {stderr}"
    );
    assert!(
        stderr.contains("\"lower_emit\":"),
        "missing C lowering/emission timing: {stderr}"
    );
    assert!(
        stderr.contains("\"runtime_cache_hit\":null")
            && stderr.contains("\"native_compiler\":null")
            && stderr.contains("\"native_linker\":null"),
        "non-compile mode should report unavailable toolchain data as null: {stderr}"
    );
    assert!(
        stderr.contains("\"source_bytes\":"),
        "missing source size: {stderr}"
    );
    assert!(
        stderr.contains("\"tokens\":"),
        "missing token count: {stderr}"
    );
    assert!(
        stderr.contains("\"generated_c_bytes\":"),
        "missing generated C size: {stderr}"
    );
    assert!(
        stderr.contains("\"peak_rss_bytes\":"),
        "missing peak RSS: {stderr}"
    );
}

#[test]
fn test_cli_compile_reports_native_phases_when_timings_enabled() {
    let (input, output_path) = check_fixture("test_cli_compile_timings", "(Ret 0)");
    let output = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .arg(&input)
        .arg("-o")
        .arg(&output_path)
        .arg("--timings=json")
        .output()
        .expect("failed to execute llirc compile with timings");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let _ = fs::remove_file(&input);
    let _ = fs::remove_file(&output_path);
    assert!(
        output.status.success(),
        "timed compile failed; stdout: {stdout}; stderr: {stderr}"
    );
    assert!(
        stderr.starts_with('{'),
        "timings must be JSON on stderr: {stderr}"
    );
    assert!(
        stderr.contains("\"native_compile_link\":"),
        "missing native compiler phase: {stderr}"
    );
    assert!(
        stderr.contains("\"runtime_cache\":"),
        "missing runtime cache phase: {stderr}"
    );
    assert!(
        stderr.contains("\"runtime_cache_hit\":true")
            || stderr.contains("\"runtime_cache_hit\":false"),
        "missing runtime cache hit state: {stderr}"
    );
    let expected_compiler = if cfg!(windows) { "clang" } else { "gcc" };
    assert!(
        stderr.contains(&format!("\"native_compiler\":\"{expected_compiler}\"")),
        "missing/incorrect native compiler identity: {stderr}"
    );
    assert!(
        stderr.contains("\"native_linker\":\"lld\"")
            || stderr.contains("\"native_linker\":\"gold\"")
            || stderr.contains("\"native_linker\":\"system-default\""),
        "missing native linker identity: {stderr}"
    );
    assert!(
        stderr.contains("\"analysis\":"),
        "missing semantic analysis timing: {stderr}"
    );
    assert!(
        stderr.contains("\"lower_emit\":"),
        "missing C lowering/emission timing: {stderr}"
    );
}

#[test]
fn test_cli_watch_rejects_unimplemented_timings_mode() {
    let (input, _) = check_fixture("test_cli_watch_timings", "(Ret 0)");
    let output = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .arg("watch")
        .arg(&input)
        .arg("--timings=json")
        .output()
        .expect("failed to execute llirc watch");
    let stderr = String::from_utf8_lossy(&output.stderr);
    let _ = fs::remove_file(&input);
    assert!(!output.status.success(), "watch silently ignored timings");
    assert!(
        stderr.contains("not yet supported with watch mode"),
        "unexpected error: {stderr}"
    );
}

#[test]
fn test_cli_check_diagnostics_json_ok() {
    let (input, _) = check_fixture("test_cli_diag_ok", "(Set value (+ 1 2)) (Ret value)");
    let output = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .arg("check")
        .arg(&input)
        .arg("--diagnostics=json")
        .output()
        .expect("failed to execute llirc check with diagnostics");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let _ = fs::remove_file(&input);
    assert!(
        output.status.success(),
        "diagnostics check failed; stdout: {stdout}; stderr: {stderr}"
    );
    assert!(stdout.contains("Checked"), "unexpected stdout: {stdout}");
    assert!(stderr.starts_with('{'), "expected JSON on stderr: {stderr}");
    assert!(
        stderr.contains("\"schema_version\":1")
            && stderr.contains("\"status\":\"ok\"")
            && stderr.contains("\"diagnostics\":[]"),
        "unexpected diagnostics JSON: {stderr}"
    );
}

#[test]
fn test_cli_check_diagnostics_json_semantic_error() {
    let (input, _) = check_fixture(
        "test_cli_diag_type_err",
        "(Set ok 1)\n(Set bad (+ 1 \"nope\")) (Ret 0)",
    );
    let output = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .arg("check")
        .arg(&input)
        .arg("--diagnostics=json")
        .output()
        .expect("failed to execute llirc check with diagnostics");
    let stderr = String::from_utf8_lossy(&output.stderr);
    let _ = fs::remove_file(&input);
    assert!(!output.status.success(), "expected nonzero exit");
    assert!(stderr.starts_with('{'), "expected JSON on stderr: {stderr}");
    assert!(
        stderr.contains("\"status\":\"error\"")
            && stderr.contains("\"phase\":\"codegen\"")
            && stderr.contains("\"severity\":\"error\"")
            && stderr.contains("\"code\":\"E_TYPE\"")
            && stderr.contains("\"line\":2")
            && stderr.contains("\"column\":1"),
        "unexpected diagnostics JSON: {stderr}"
    );
}

#[test]
fn test_cli_check_diagnostics_json_syntax_error() {
    let (input, _) = check_fixture("test_cli_diag_syntax_err", "(Set x 1");
    let output = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .arg("check")
        .arg(&input)
        .arg("--diagnostics=json")
        .output()
        .expect("failed to execute llirc check with diagnostics");
    let stderr = String::from_utf8_lossy(&output.stderr);
    let _ = fs::remove_file(&input);
    assert!(!output.status.success(), "expected nonzero exit");
    assert!(stderr.starts_with('{'), "expected JSON on stderr: {stderr}");
    assert!(
        stderr.contains("\"status\":\"error\"")
            && stderr.contains("\"phase\":\"parse\"")
            && stderr.contains("\"code\":\"E_SYNTAX\""),
        "unexpected diagnostics JSON: {stderr}"
    );
}

#[test]
fn test_cli_check_diagnostics_json_capability_error() {
    let (input, _) = check_fixture("test_cli_diag_cap_err", "(P (FE \"missing.txt\")) (Ret 0)");
    let output = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .arg("check")
        .arg(&input)
        .arg("--cap=none")
        .arg("--diagnostics=json")
        .output()
        .expect("failed to execute llirc check with diagnostics");
    let stderr = String::from_utf8_lossy(&output.stderr);
    let _ = fs::remove_file(&input);
    assert!(!output.status.success(), "expected nonzero exit");
    assert!(stderr.starts_with('{'), "expected JSON on stderr: {stderr}");
    assert!(
        stderr.contains("\"status\":\"error\"") && stderr.contains("\"code\":\"E_CAPABILITY\""),
        "unexpected diagnostics JSON: {stderr}"
    );
}

#[test]
fn test_cli_fmt_formats_file_in_place_and_is_idempotent() {
    let (input, _) = check_fixture(
        "test_cli_fmt_inplace",
        "; header\n(Fn   add  ( a   b )\n(Ret ( +  a   b )))\n(  Ret   0  )\n",
    );
    let output = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .arg("fmt")
        .arg(&input)
        .output()
        .expect("failed to run llirc fmt");
    assert!(
        output.status.success(),
        "llirc fmt failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let once = fs::read_to_string(&input).unwrap();
    let second = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .arg("fmt")
        .arg(&input)
        .output()
        .expect("failed to run llirc fmt second time");
    assert!(second.status.success());
    let twice = fs::read_to_string(&input).unwrap();
    let _ = fs::remove_file(&input);
    assert_eq!(once, twice, "formatter must be idempotent");
    assert!(once.contains("; header"), "must preserve comments: {once}");
    assert!(once.contains("(Ret (+ a b))"), "unexpected format: {once}");
}

#[test]
fn test_cli_fmt_check_rejects_unformatted_and_accepts_formatted() {
    let (input, _) = check_fixture("test_cli_fmt_check", "(Set   x   1)\n");
    let unformatted = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .arg("fmt")
        .arg("--check")
        .arg(&input)
        .output()
        .expect("failed to run llirc fmt --check");
    assert!(
        !unformatted.status.success(),
        "fmt --check must fail on unformatted input"
    );

    let formatted = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .arg("fmt")
        .arg(&input)
        .output()
        .expect("failed to run llirc fmt");
    assert!(formatted.status.success());

    let check_ok = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .arg("fmt")
        .arg("--check")
        .arg(&input)
        .output()
        .expect("failed to run llirc fmt --check");
    let _ = fs::remove_file(&input);
    assert!(
        check_ok.status.success(),
        "fmt --check must pass after formatting: {}",
        String::from_utf8_lossy(&check_ok.stderr)
    );
}

#[test]
fn test_cli_fmt_stdout_does_not_modify_file() {
    let raw = "(Set   x   1)\n";
    let (input, _) = check_fixture("test_cli_fmt_stdout", raw);
    let output = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .arg("fmt")
        .arg("--stdout")
        .arg(&input)
        .output()
        .expect("failed to run llirc fmt --stdout");
    let after = fs::read_to_string(&input).unwrap();
    let _ = fs::remove_file(&input);
    assert!(output.status.success());
    assert_eq!(after, raw, "--stdout must not modify file");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(stdout, "(Set x 1)\n");
}

#[test]
fn test_cli_fmt_rejects_syntax_error() {
    let (input, _) = check_fixture("test_cli_fmt_bad", "(Set x 1");
    let output = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .arg("fmt")
        .arg(&input)
        .output()
        .expect("failed to run llirc fmt on bad syntax");
    let _ = fs::remove_file(&input);
    assert!(!output.status.success(), "fmt must reject syntax errors");
}

#[test]
fn test_cli_test_discovers_and_runs_directory_with_filter() {
    let dir = PathBuf::from(format!("target/test_runner_dir_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("test_pass.llir"), "(P \"pass-ok\\n\") (Ret 0)").unwrap();
    fs::write(dir.join("test_fail.llir"), "(Ret 1)").unwrap();
    fs::write(dir.join("helper.llir"), "(Ret 99)").unwrap();

    let output = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .arg("test")
        .arg(&dir)
        .arg("--filter=test_pass")
        .output()
        .expect("failed to run llirc test");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let _ = fs::remove_dir_all(&dir);
    assert!(
        output.status.success(),
        "llirc test failed; stdout: {stdout}; stderr: {stderr}"
    );
    assert!(
        stdout.contains("1 passed; 0 failed"),
        "expected 1 passed; 0 failed, got: {stdout}"
    );
}

#[test]
fn test_cli_test_reports_failure_and_exits_nonzero() {
    let dir = PathBuf::from(format!("target/test_runner_fail_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("test_ok.llir"), "(Ret 0)").unwrap();
    fs::write(dir.join("other_test.llir"), "(Ret 1)").unwrap();

    let output = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .arg("test")
        .arg(&dir)
        .output()
        .expect("failed to run llirc test");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let _ = fs::remove_dir_all(&dir);
    assert!(
        !output.status.success(),
        "expected nonzero exit on failing test"
    );
    assert!(
        stdout.contains("1 passed; 1 failed"),
        "expected 1 passed; 1 failed, got: {stdout}"
    );
}

#[test]
fn test_cli_test_json_emits_structured_summary() {
    let (input, _) = check_fixture("test_cli_test_json", "(Ret 0)");
    let output = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .arg("test")
        .arg(&input)
        .arg("--json")
        .output()
        .expect("failed to run llirc test --json");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let _ = fs::remove_file(&input);
    assert!(
        output.status.success(),
        "llirc test --json failed: {stdout}"
    );
    assert!(stdout.starts_with('{'), "expected JSON on stdout: {stdout}");
    assert!(
        stdout.contains("\"schema_version\":1")
            && stdout.contains("\"status\":\"ok\"")
            && stdout.contains("\"passed\":1")
            && stdout.contains("\"failed\":0"),
        "unexpected test JSON: {stdout}"
    );
}

#[test]
fn test_cli_test_enforces_cap_flag() {
    let (input, _) = check_fixture("test_cli_test_cap", "(P (FE \"missing.txt\")) (Ret 0)");
    let output = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .arg("test")
        .arg(&input)
        .arg("--cap=none")
        .output()
        .expect("failed to run llirc test --cap=none");
    let _ = fs::remove_file(&input);
    assert!(
        !output.status.success(),
        "llirc test should fail when --cap=none rejects opcode"
    );
}

fn frame_lsp_msg(body: &str) -> Vec<u8> {
    format!("Content-Length: {}\r\n\r\n{}", body.len(), body).into_bytes()
}

#[test]
fn test_cli_lsp_initialize_diagnostics_formatting_and_shutdown() {
    use std::io::Write;
    use std::process::Stdio;

    let mut child = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .arg("lsp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("failed to spawn llirc lsp");

    let mut stdin = child.stdin.take().unwrap();
    stdin
        .write_all(&frame_lsp_msg(
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"capabilities":{}}}"#,
        ))
        .unwrap();
    stdin
        .write_all(&frame_lsp_msg(
            r#"{"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":"file:///test.llir","languageId":"llir","version":1,"text":"(Set bad (+ 1 \"nope\"))"}}}"#,
        ))
        .unwrap();
    stdin
        .write_all(&frame_lsp_msg(
            r#"{"jsonrpc":"2.0","method":"textDocument/didChange","params":{"textDocument":{"uri":"file:///fmt.llir","version":1},"contentChanges":[{"text":"(Set   x   1)"}]}}"#,
        ))
        .unwrap();
    stdin
        .write_all(&frame_lsp_msg(
            r#"{"jsonrpc":"2.0","id":2,"method":"textDocument/formatting","params":{"textDocument":{"uri":"file:///fmt.llir"},"options":{"tabSize":4,"insertSpaces":true}}}"#,
        ))
        .unwrap();
    stdin
        .write_all(&frame_lsp_msg(
            r#"{"jsonrpc":"2.0","id":3,"method":"shutdown","params":null}"#,
        ))
        .unwrap();
    stdin
        .write_all(&frame_lsp_msg(
            r#"{"jsonrpc":"2.0","method":"exit","params":null}"#,
        ))
        .unwrap();
    drop(stdin);

    let output = child.wait_with_output().unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "llirc lsp failed; stdout: {stdout}; stderr: {stderr}"
    );
    assert!(
        stdout.contains("\"documentFormattingProvider\":true")
            && stdout.contains("\"documentSymbolProvider\":true"),
        "missing LSP capabilities: {stdout}"
    );
    assert!(
        stdout.contains("textDocument/publishDiagnostics") && stdout.contains("\"severity\":1"),
        "missing publishDiagnostics: {stdout}"
    );
    assert!(
        stdout.contains("(Set x 1)\\n"),
        "missing formatted text edit: {stdout}"
    );
}

#[test]
fn test_cli_lsp_document_symbols() {
    use std::io::Write;
    use std::process::Stdio;

    let mut child = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .arg("lsp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("failed to spawn llirc lsp");

    let mut stdin = child.stdin.take().unwrap();
    stdin
        .write_all(&frame_lsp_msg(
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
        ))
        .unwrap();
    stdin
        .write_all(&frame_lsp_msg(
            r#"{"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":"file:///sym.llir","languageId":"llir","version":1,"text":"(Fn add (a b) (Ret (+ a b)))\n(Struct Point (x Int) (y Int))\n"}}}"#,
        ))
        .unwrap();
    stdin
        .write_all(&frame_lsp_msg(
            r#"{"jsonrpc":"2.0","id":2,"method":"textDocument/documentSymbol","params":{"textDocument":{"uri":"file:///sym.llir"}}}"#,
        ))
        .unwrap();
    stdin
        .write_all(&frame_lsp_msg(
            r#"{"jsonrpc":"2.0","id":3,"method":"shutdown","params":null}"#,
        ))
        .unwrap();
    stdin
        .write_all(&frame_lsp_msg(
            r#"{"jsonrpc":"2.0","method":"exit","params":null}"#,
        ))
        .unwrap();
    drop(stdin);

    let output = child.wait_with_output().unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "llirc lsp failed: {stdout}");
    assert!(
        stdout.contains("\"name\":\"add\"") && stdout.contains("\"name\":\"Point\""),
        "missing document symbols: {stdout}"
    );
}

#[test]
fn test_cli_std_import_works_from_any_directory() {
    let (input, _) = check_fixture(
        "test_cli_std_imports",
        r#"(Import "std/test.llir")
(Import "std/cli.llir")
(Import "std/json.llir")
(Import "std/http.llir")
(Import "std/sqlite.llir")
(Set j (Call json_ok "42"))
(If (!= (Call assert_eq (Int (JGet j "data")) 42 "json_ok") 0) (Ret 1))
(If (!= (Call assert_eq_str (Call cli_arg_or 99 "fallback") "fallback" "cli_arg_or") 0) (Ret 2))
(P "STD_OK\n")
(Ret 0)
"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .arg("run")
        .arg(&input)
        .output()
        .expect("failed to run std import fixture");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let _ = fs::remove_file(&input);
    assert!(
        output.status.success(),
        "std import run failed; stdout: {stdout}; stderr: {stderr}"
    );
    assert!(stdout.contains("STD_OK"), "missing STD_OK: {stdout}");
}

#[test]
fn test_cli_manifest_llir_toml_build_and_check() {
    let proj_dir = PathBuf::from(format!("target/test_manifest_{}", std::process::id()));
    let _ = fs::remove_dir_all(&proj_dir);
    fs::create_dir_all(proj_dir.join("src")).unwrap();
    fs::write(
        proj_dir.join("llir.toml"),
        "name = \"demo\"\nversion = \"0.1.0\"\nentry = \"src/main.llir\"\noutput = \"demo_bin\"\ncap = \"none\"\nfast = true\n",
    )
    .unwrap();
    fs::write(
        proj_dir.join("src/main.llir"),
        "(P \"MANIFEST_OK\\n\") (Ret 0)\n",
    )
    .unwrap();

    let check_out = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .current_dir(&proj_dir)
        .arg("check")
        .output()
        .expect("failed to run llirc check with llir.toml");
    assert!(
        check_out.status.success(),
        "llirc check with llir.toml failed: {}",
        String::from_utf8_lossy(&check_out.stderr)
    );

    let build_out = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .current_dir(&proj_dir)
        .arg("build")
        .output()
        .expect("failed to run llirc build with llir.toml");
    assert!(
        build_out.status.success(),
        "llirc build with llir.toml failed: {}",
        String::from_utf8_lossy(&build_out.stderr)
    );

    let expected_bin = if cfg!(windows) {
        proj_dir.join("demo_bin.exe")
    } else {
        proj_dir.join("demo_bin")
    };
    assert!(
        expected_bin.exists(),
        "expected output binary at {}",
        expected_bin.display()
    );
    let run_bin = Command::new(&expected_bin).output().unwrap();
    let _ = fs::remove_dir_all(&proj_dir);
    assert!(run_bin.status.success());
    assert!(String::from_utf8_lossy(&run_bin.stdout).contains("MANIFEST_OK"));
}

#[test]
fn test_cli_lsp_hover_and_definition() {
    use std::io::Write;
    use std::process::Stdio;

    let mut child = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .arg("lsp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("failed to spawn llirc lsp");

    let mut stdin = child.stdin.take().unwrap();
    stdin
        .write_all(&frame_lsp_msg(
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
        ))
        .unwrap();
    stdin
        .write_all(&frame_lsp_msg(
            r#"{"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":"file:///nav.llir","languageId":"llir","version":1,"text":"(Fn add (a b) (Ret (+ a b)))\n(Set res (Call add 1 2))\n"}}}"#,
        ))
        .unwrap();
    stdin
        .write_all(&frame_lsp_msg(
            r#"{"jsonrpc":"2.0","id":2,"method":"textDocument/hover","params":{"textDocument":{"uri":"file:///nav.llir"},"position":{"line":1,"character":15}}}"#,
        ))
        .unwrap();
    stdin
        .write_all(&frame_lsp_msg(
            r#"{"jsonrpc":"2.0","id":3,"method":"textDocument/definition","params":{"textDocument":{"uri":"file:///nav.llir"},"position":{"line":1,"character":15}}}"#,
        ))
        .unwrap();
    stdin
        .write_all(&frame_lsp_msg(
            r#"{"jsonrpc":"2.0","id":4,"method":"shutdown","params":null}"#,
        ))
        .unwrap();
    stdin
        .write_all(&frame_lsp_msg(
            r#"{"jsonrpc":"2.0","method":"exit","params":null}"#,
        ))
        .unwrap();
    drop(stdin);

    let output = child.wait_with_output().unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "llirc lsp failed: {stdout}");
    assert!(
        stdout.contains("\"hoverProvider\":true")
            && stdout.contains("\"definitionProvider\":true")
            && stdout.contains("\"completionProvider\":"),
        "missing v2 LSP capabilities: {stdout}"
    );
    assert!(
        stdout.contains("(Fn add (a b))"),
        "missing hover signature: {stdout}"
    );
    assert!(
        stdout.contains("\"uri\":\"file:///nav.llir\"") && stdout.contains("\"line\":0"),
        "missing definition location: {stdout}"
    );
}

#[test]
fn test_cli_lsp_multifile_imports() {
    use std::io::Write;
    use std::process::Stdio;

    let temp = std::env::temp_dir().join(format!("llir_lsp_imp_{}", std::process::id()));
    let _ = fs::remove_dir_all(&temp);
    let project_dir = temp.join("project with space");
    fs::create_dir_all(&project_dir).unwrap();

    let helper_path = project_dir.join("helper.llir");
    let main_path = project_dir.join("main.llir");
    fs::write(
        &helper_path,
        "(Fn mul_two ((x Int)) -> Int (Ret (* x 2)))\n",
    )
    .unwrap();
    let main_src = "(Import \"helper.llir\")\n(P (Call mul_two 5))\n";
    fs::write(&main_path, main_src).unwrap();

    let to_uri = |p: &std::path::Path| -> String {
        let s = p.to_string_lossy().replace('\\', "/");
        let mut encoded = String::with_capacity(s.len());
        const HEX: &[u8; 16] = b"0123456789ABCDEF";
        for byte in s.bytes() {
            if byte.is_ascii_alphanumeric()
                || matches!(byte, b'-' | b'.' | b'_' | b'~' | b'/' | b':')
            {
                encoded.push(byte as char);
            } else {
                encoded.push('%');
                encoded.push(HEX[(byte >> 4) as usize] as char);
                encoded.push(HEX[(byte & 0x0f) as usize] as char);
            }
        }
        if s.starts_with('/') {
            format!("file://{}", encoded)
        } else {
            format!("file:///{}", encoded)
        }
    };
    let main_uri = to_uri(&main_path);
    let helper_uri = to_uri(&helper_path);

    let mut child = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .arg("lsp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("failed to spawn llirc lsp");

    let mut stdin = child.stdin.take().unwrap();
    stdin
        .write_all(&frame_lsp_msg(
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
        ))
        .unwrap();
    stdin
        .write_all(&frame_lsp_msg(
            r#"{"jsonrpc":"2.0","method":"initialized","params":{}}"#,
        ))
        .unwrap();
    let did_open = format!(
        r#"{{"jsonrpc":"2.0","method":"textDocument/didOpen","params":{{"textDocument":{{"uri":"{}","languageId":"llir","version":1,"text":"(Import \"helper.llir\")\n(P (Call mul_two 5))\n"}}}}}}"#,
        main_uri.replace('\\', "\\\\")
    );
    stdin.write_all(&frame_lsp_msg(&did_open)).unwrap();
    let hover = format!(
        r#"{{"jsonrpc":"2.0","id":2,"method":"textDocument/hover","params":{{"textDocument":{{"uri":"{}"}},"position":{{"line":1,"character":12}}}}}}"#,
        main_uri.replace('\\', "\\\\")
    );
    stdin.write_all(&frame_lsp_msg(&hover)).unwrap();
    let def = format!(
        r#"{{"jsonrpc":"2.0","id":3,"method":"textDocument/definition","params":{{"textDocument":{{"uri":"{}"}},"position":{{"line":1,"character":12}}}}}}"#,
        main_uri.replace('\\', "\\\\")
    );
    stdin.write_all(&frame_lsp_msg(&def)).unwrap();
    let comp = format!(
        r#"{{"jsonrpc":"2.0","id":4,"method":"textDocument/completion","params":{{"textDocument":{{"uri":"{}"}},"position":{{"line":1,"character":10}}}}}}"#,
        main_uri.replace('\\', "\\\\")
    );
    stdin.write_all(&frame_lsp_msg(&comp)).unwrap();
    stdin
        .write_all(&frame_lsp_msg(
            r#"{"jsonrpc":"2.0","id":5,"method":"shutdown","params":null}"#,
        ))
        .unwrap();
    stdin
        .write_all(&frame_lsp_msg(
            r#"{"jsonrpc":"2.0","method":"exit","params":null}"#,
        ))
        .unwrap();
    drop(stdin);

    let output = child.wait_with_output().unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let _ = fs::remove_dir_all(&temp);

    assert!(output.status.success(), "llirc lsp failed: {stdout}");
    assert!(
        stdout.contains("(Fn mul_two (x))"),
        "missing imported hover/completion signature: {stdout}"
    );
    assert!(
        stdout.contains(&format!("\"uri\":\"{}\"", helper_uri)),
        "definition did not resolve to imported file URI {helper_uri}: {stdout}"
    );
    assert!(
        stdout.contains("\"label\":\"mul_two\""),
        "missing imported completion item: {stdout}"
    );
}

#[test]
fn test_cli_lsp_completion() {
    use std::io::Write;
    use std::process::Stdio;

    let mut child = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .arg("lsp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("failed to spawn llirc lsp");

    let mut stdin = child.stdin.take().unwrap();
    stdin
        .write_all(&frame_lsp_msg(
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
        ))
        .unwrap();
    stdin
        .write_all(&frame_lsp_msg(
            r#"{"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":"file:///comp.llir","languageId":"llir","version":1,"text":"(Fn helper () (Ret 0))\n"}}}"#,
        ))
        .unwrap();
    stdin
        .write_all(&frame_lsp_msg(
            r#"{"jsonrpc":"2.0","id":2,"method":"textDocument/completion","params":{"textDocument":{"uri":"file:///comp.llir"},"position":{"line":1,"character":0}}}"#,
        ))
        .unwrap();
    stdin
        .write_all(&frame_lsp_msg(
            r#"{"jsonrpc":"2.0","id":3,"method":"shutdown","params":null}"#,
        ))
        .unwrap();
    stdin
        .write_all(&frame_lsp_msg(
            r#"{"jsonrpc":"2.0","method":"exit","params":null}"#,
        ))
        .unwrap();
    drop(stdin);

    let output = child.wait_with_output().unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "llirc lsp failed: {stdout}");
    assert!(
        stdout.contains("\"label\":\"helper\"")
            && stdout.contains("\"label\":\"Serve\"")
            && stdout.contains("\"label\":\"std/test.llir\""),
        "missing completion items: {stdout}"
    );
}

#[test]
fn test_cli_std_expanded_modules() {
    let tmp_txt = format!("target/std_fs_probe_{}.txt", std::process::id());
    let _ = fs::remove_file(&tmp_txt);
    let (input, _) = check_fixture(
        "test_cli_std_expanded",
        &format!(
            r#"(Import "std/test.llir")
(Import "std/fs.llir")
(Import "std/env.llir")
(Import "std/result.llir")
(Import "std/http_client.llir")
(If (!= (Call fs_write_ok "{0}" "hello") 1) (Ret 1))
(If (!= (Call assert_eq_str (Call fs_read_or "{0}" "miss") "hello" "fs_read_or") 0) (Ret 2))
(If (!= (Call assert_eq (Call env_int_or "LLIR_MISSING_ENV_XYZ" 77) 77 "env_int_or") 0) (Ret 3))
(Set ok_res (Ok 9))
(If (!= (Call assert_eq (Call res_ok_or ok_res 0) 9 "res_ok_or") 0) (Ret 4))
(Set err_res (Fail "boom"))
(If (!= (Call assert_eq_str (Call res_err_or err_res "none") "boom" "res_err_or") 0) (Ret 5))
(P "STD_EXPANDED_OK\n")
(Ret 0)
"#,
            tmp_txt.replace('\\', "/")
        ),
    );
    let output = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .arg("run")
        .arg(&input)
        .output()
        .expect("failed to run expanded std fixture");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let _ = fs::remove_file(&input);
    let _ = fs::remove_file(&tmp_txt);
    assert!(
        output.status.success(),
        "expanded std run failed; stdout: {stdout}; stderr: {stderr}"
    );
    assert!(stdout.contains("STD_EXPANDED_OK"));
}

#[test]
fn test_cli_manifest_preserves_fs_root_flag() {
    let proj_dir = PathBuf::from(format!(
        "target/test_manifest_fsroot_{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&proj_dir);
    fs::create_dir_all(proj_dir.join("sandbox")).unwrap();
    fs::write(
        proj_dir.join("llir.toml"),
        "name = \"fsdemo\"\nentry = \"main.llir\"\ncap = \"all\"\nfast = true\n",
    )
    .unwrap();
    fs::write(
        proj_dir.join("main.llir"),
        "(P (Str (FE \"../llir.toml\"))) (Ret 0)\n",
    )
    .unwrap();

    let run_out = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .current_dir(&proj_dir)
        .arg("run")
        .arg("--fs-root=sandbox")
        .output()
        .expect("failed to run llirc run with --fs-root and llir.toml");
    let stdout = String::from_utf8_lossy(&run_out.stdout);
    let _ = fs::remove_dir_all(&proj_dir);
    assert!(run_out.status.success());
    assert_eq!(
        stdout.trim(),
        "0",
        "--fs-root must not be wiped by llir.toml cap; stdout: {stdout}"
    );
}

#[test]
fn test_cli_manifest_preserves_hash_inside_quoted_strings() {
    let proj_dir = PathBuf::from(format!("target/test_manifest_hash_{}", std::process::id()));
    let _ = fs::remove_dir_all(&proj_dir);
    fs::create_dir_all(&proj_dir).unwrap();
    fs::write(
        proj_dir.join("llir.toml"),
        "name = \"app#1\" # inline comment after value\nentry = \"main.llir\"\ncap = \"none\"\n",
    )
    .unwrap();
    fs::write(proj_dir.join("main.llir"), "(P \"HASH_OK\") (Ret 0)\n").unwrap();

    let check_out = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .current_dir(&proj_dir)
        .arg("check")
        .output()
        .expect("failed to run llirc check with quoted # in llir.toml");
    let stderr = String::from_utf8_lossy(&check_out.stderr);
    let _ = fs::remove_dir_all(&proj_dir);
    assert!(
        check_out.status.success(),
        "llirc check failed with quoted # in llir.toml; stderr: {stderr}"
    );
}

#[test]
fn test_cli_lsp_did_close_and_deep_json_guard() {
    use std::io::Write;
    use std::process::Stdio;

    let mut child = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .arg("lsp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("failed to spawn llirc lsp");

    let mut stdin = child.stdin.take().unwrap();
    stdin
        .write_all(&frame_lsp_msg(
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"capabilities":{}}}"#,
        ))
        .unwrap();
    stdin
        .write_all(&frame_lsp_msg(
            r#"{"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":"file:///close_me.llir","languageId":"llir","version":1,"text":"(Set bad (+ 1 \"nope\"))"}}}"#,
        ))
        .unwrap();
    stdin
        .write_all(&frame_lsp_msg(
            r#"{"jsonrpc":"2.0","method":"textDocument/didClose","params":{"textDocument":{"uri":"file:///close_me.llir"}}}"#,
        ))
        .unwrap();
    let deep_open = "[".repeat(600);
    let deep_close = "]".repeat(600);
    let deep_msg =
        format!(r#"{{"jsonrpc":"2.0","id":2,"method":"noop","params":{deep_open}1{deep_close}}}"#);
    stdin.write_all(&frame_lsp_msg(&deep_msg)).unwrap();
    stdin
        .write_all(&frame_lsp_msg(
            r#"{"jsonrpc":"2.0","id":3,"method":"shutdown","params":null}"#,
        ))
        .unwrap();
    stdin
        .write_all(&frame_lsp_msg(
            r#"{"jsonrpc":"2.0","method":"exit","params":null}"#,
        ))
        .unwrap();
    drop(stdin);

    let output = child.wait_with_output().unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "llirc lsp failed; stdout: {stdout}; stderr: {stderr}"
    );
    assert!(
        stdout.contains("\"diagnostics\":[]"),
        "didClose should clear diagnostics: {stdout}"
    );
}

#[test]
fn test_cli_lsp_case_insensitive_header_import_uri_and_oversized_length() {
    use std::io::Write;
    use std::process::Stdio;

    let tmp_dir = PathBuf::from(format!("target/test_lsp_import_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp_dir);
    fs::create_dir_all(&tmp_dir).unwrap();
    let helper_path = tmp_dir.join("helper.llir");
    let main_path = tmp_dir.join("main.llir");
    fs::write(&helper_path, "(Fn add_one (x) (Ret (+ x 1)))\n").unwrap();
    let main_src = "(Import \"helper.llir\")\n(P (Str (Call add_one 41)))\n(Ret 0)\n";
    fs::write(&main_path, main_src).unwrap();

    let abs_main = fs::canonicalize(&main_path).unwrap();
    let uri = if cfg!(windows) {
        let s = abs_main.to_string_lossy().replace('\\', "/");
        let trimmed = s.strip_prefix("//?/").unwrap_or(&s);
        format!("file:///{trimmed}")
    } else {
        format!("file://{}", abs_main.to_string_lossy())
    };

    let mut child = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .arg("lsp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("failed to spawn llirc lsp");

    let mut stdin = child.stdin.take().unwrap();
    let init_body =
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"capabilities":{}}}"#;
    write!(
        stdin,
        "content-length: {}\r\n\r\n{}",
        init_body.len(),
        init_body
    )
    .unwrap();
    let open_body = format!(
        r#"{{"jsonrpc":"2.0","method":"textDocument/didOpen","params":{{"textDocument":{{"uri":"{}","languageId":"llir","version":1,"text":"{}"}}}}}}"#,
        uri.replace('"', "\\\""),
        main_src
            .replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('\n', "\\n")
    );
    stdin.write_all(&frame_lsp_msg(&open_body)).unwrap();
    // Oversized Content-Length (> 16 MiB) must fail closed cleanly without OOM/panic.
    stdin
        .write_all(b"Content-Length: 33554432\r\n\r\n{}")
        .unwrap();
    drop(stdin);

    let output = child.wait_with_output().unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let _ = fs::remove_dir_all(&tmp_dir);
    assert!(
        output.status.success(),
        "llirc lsp should exit cleanly on oversized Content-Length; status: {:?}",
        output.status.code()
    );
    assert!(
        stdout.contains("\"diagnostics\":[]"),
        "import-backed file:/// URI should resolve cleanly with empty diagnostics: {stdout}"
    );
}

#[test]
fn test_cli_m2_std_result_modules_and_negative_unused_result() {
    let dir = PathBuf::from(format!("target/test_m2_std_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let in_json = dir.join("config.json");
    let out_json = dir.join("out.json");
    fs::write(&in_json, r#"{"service":"netwick","port":"8080"}"#).unwrap();

    let app = dir.join("app.llir");
    fs::write(
        &app,
        r#"
(Import "std/cli.llir")
(Import "std/fs.llir")
(Import "std/json.llir")
(Import "std/path.llir")
(Import "std/strings.llir")

(Fn run_pipeline ((in_path Str) (out_path Str)) -> Result
    (Set raw (Try (Call fs_read_res in_path)))
    (Try (Call json_parse_res raw))
    (Set svc (Try (Call json_get_res raw "service")))
    (Set clean_svc (Call str_trim_prefix (Str svc) "net"))
    (Try (Call str_non_empty clean_svc "service"))
    (Set joined (Call path_join "sub" (Call path_basename in_path)))
    (Set ext (Call path_ext in_path))
    (Set payload (JEnc (M "svc" clean_svc "joined" joined "ext" ext)))
    (Try (Call fs_write_res out_path payload))
    (Ret (Ok payload)))

(Set in_arg (Try (Call cli_flag_val "--in")))
(Ret 1)
"#,
    )
    .unwrap();

    // Calling Try at top-level main must be rejected cleanly.
    let bad_main = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .arg("check")
        .arg(&app)
        .output()
        .expect("check top-level Try rejection");
    assert!(!bad_main.status.success());

    // Replace main with UnwrapOr / Result inspection and run end-to-end.
    fs::write(
        &app,
        format!(
            r#"
(Import "std/cli.llir")
(Import "std/fs.llir")
(Import "std/json.llir")
(Import "std/path.llir")
(Import "std/strings.llir")

(Fn run_pipeline ((in_path Str) (out_path Str)) -> Result
    (Set raw (Try (Call fs_read_res in_path)))
    (Try (Call json_parse_res raw))
    (Set svc (Try (Call json_get_res raw "service")))
    (Set clean_svc (Call str_trim_prefix (Str svc) "net"))
    (Try (Call str_non_empty clean_svc "service"))
    (Set joined (Call path_join "sub" (Call path_basename in_path)))
    (Set ext (Call path_ext in_path))
    (Set payload (JEnc (M "svc" clean_svc "joined" joined "ext" ext)))
    (Try (Call fs_write_res out_path payload))
    (Ret (Ok payload)))

(Set in_res (Call cli_flag_val "--in"))
(If (Not (IsOk in_res)) (Ret 2))
(Set out_res (Call cli_flag_val "--out"))
(If (Not (IsOk out_res)) (Ret 3))
(Set res (Call run_pipeline (Str (ResultValue in_res)) (Str (ResultValue out_res))))
(If (Not (IsOk res)) (Ret 4))
(Set missing_res (Call fs_read_res "{}"))
(If (IsOk missing_res) (Ret 5))
(P (Str (ResultValue res)))
(Ret 0)
"#,
            "does_not_exist_123.json"
        ),
    )
    .unwrap();

    let exe = dir.join(if cfg!(windows) { "app.exe" } else { "app" });
    let build = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .arg(&app)
        .arg("--cap=fs")
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("compile M2.3 std app");
    assert!(
        build.status.success(),
        "build failed: {}",
        String::from_utf8_lossy(&build.stderr)
    );

    let run = Command::new(&exe)
        .arg(format!("--in={}", in_json.display()))
        .arg("--out")
        .arg(&out_json)
        .output()
        .expect("run M2.3 std app");
    let stdout = String::from_utf8_lossy(&run.stdout);
    let written = fs::read_to_string(&out_json).unwrap_or_default();
    let _ = fs::remove_dir_all(&dir);
    assert!(
        run.status.success(),
        "run failed ({:?}): stdout={stdout}, stderr={}",
        run.status.code(),
        String::from_utf8_lossy(&run.stderr)
    );
    assert!(written.contains("\"svc\":\"wick\""), "written={written}");
    assert!(
        written.contains("\"joined\":\"sub/config.json\""),
        "written={written}"
    );
    assert!(written.contains("\"ext\":\"json\""), "written={written}");
}

#[test]
fn test_cli_manifest_lockfile_generation_and_verification() {
    let dir = PathBuf::from(format!("target/test_manifest_lock_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let dep_dir = dir.join("deps").join("mylib");
    fs::create_dir_all(&dep_dir).unwrap();
    fs::write(dep_dir.join("lib.llir"), "(Fn add2 (x) (Ret (+ x 2)))\n").unwrap();
    fs::write(
        dir.join("main.llir"),
        "(Import \"deps/mylib/lib.llir\")\n(P (Str (Call add2 40)))\n(Ret 0)\n",
    )
    .unwrap();
    fs::write(
        dir.join("llir.toml"),
        r#"
name = "lockdemo"
entry = "main.llir"
cap = "none"

[dependencies]
mylib = { path = "deps/mylib" }
pinned = { git = "https://example.com/repo.git", rev = "deadbeef1234567890abcdef1234567890abcdef" }
"#,
    )
    .unwrap();

    // Missing llir.lock with --locked must fail cleanly.
    let locked_missing = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .current_dir(&dir)
        .args(["check", "--locked"])
        .output()
        .expect("run llirc check --locked without lockfile");
    assert!(!locked_missing.status.success());

    // Normal check generates llir.lock.
    let gen_out = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .current_dir(&dir)
        .arg("check")
        .output()
        .expect("run llirc check to generate llir.lock");
    assert!(
        gen_out.status.success(),
        "check failed: {}",
        String::from_utf8_lossy(&gen_out.stderr)
    );
    let lock_text = fs::read_to_string(dir.join("llir.lock")).expect("llir.lock written");
    assert!(lock_text.contains("name = \"mylib\""), "{lock_text}");
    assert!(lock_text.contains("digest = \"sha256:"), "{lock_text}");
    assert!(
        lock_text.contains("digest = \"pinned:deadbeef1234567890abcdef1234567890abcdef\""),
        "{lock_text}"
    );

    // Subsequent check --locked succeeds when unmodified.
    let locked_ok = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .current_dir(&dir)
        .args(["check", "--locked"])
        .output()
        .expect("run llirc check --locked with valid lockfile");
    assert!(
        locked_ok.status.success(),
        "locked check failed: {}",
        String::from_utf8_lossy(&locked_ok.stderr)
    );

    // Tampering with dependency source triggers Lockfile mismatch.
    fs::write(dep_dir.join("lib.llir"), "(Fn add2 (x) (Ret (+ x 3)))\n").unwrap();
    let locked_tampered = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .current_dir(&dir)
        .args(["check", "--locked"])
        .output()
        .expect("run llirc check --locked after dep edit");
    let tampered_err = String::from_utf8_lossy(&locked_tampered.stderr);
    assert!(!locked_tampered.status.success());
    assert!(
        tampered_err.contains("Lockfile mismatch"),
        "expected lockfile mismatch error, got: {tampered_err}"
    );

    // Unpinned git dependency without rev must be rejected.
    fs::write(
        dir.join("llir.toml"),
        "name = \"bad\"\nentry = \"main.llir\"\n[dependencies]\nfloat = { git = \"https://example.com/repo.git\" }\n",
    )
    .unwrap();
    let unpinned = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .current_dir(&dir)
        .arg("check")
        .output()
        .expect("run llirc check with unpinned git dep");
    let _ = fs::remove_dir_all(&dir);
    assert!(!unpinned.status.success());
}

#[test]
fn test_cli_m3_std_log_crypto_net_and_sqlite_res() {
    let dir = PathBuf::from(format!("target/test_m3_std_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    let net_check = dir.join("net_only.llir");
    fs::write(
        &net_check,
        "(Import \"std/net.llir\")\n(S)\n(Set r (Call net_tcp_bind_listen last 0))\n(If (IsOk r) (Call net_close (Int (ResultValue r))))\n(Ret 0)\n",
    )
    .unwrap();
    let net_denied = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .args(["check", "--cap=none"])
        .arg(&net_check)
        .output()
        .expect("check std/net under --cap=none");
    assert!(!net_denied.status.success());

    let db_path = dir.join("m3.db").to_string_lossy().replace('\\', "/");
    let app = dir.join("m3_app.llir");
    fs::write(
        &app,
        format!(
            r#"
(Import "std/log.llir")
(Import "std/crypto.llir")
(Import "std/sqlite.llir")
(Import "std/net.llir")

(Fn run_checks ((db Str)) -> Result
    (Set sum (Call crypto_sha256 "abc"))
    (If (Not (EqS sum "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"))
        (Ret (Fail "sha256 mismatch")))
    (Set mac (Try (Call crypto_hmac_sha256 "key" "data")))
    (If (== (Len (Str mac)) 0) (Ret (Fail "empty hmac")))
    (Set enc (Try (Call crypto_b64_enc "hello")))
    (Set dec (Try (Call crypto_b64_dec (Str enc))))
    (If (Not (== (Call crypto_ct_eq (Str dec) "hello") 1))
        (Ret (Fail "b64 roundtrip failed")))
    (Set uid (Try (Call crypto_uuid_v4)))
    (If (!= (Len (Str uid)) 36) (Ret (Fail "uuid len")))

    (Try (Call db_exec_res db "CREATE TABLE items (id INTEGER PRIMARY KEY, name TEXT);"))
    (Try (Call db_exec_res db "INSERT INTO items (name) VALUES ('llir');"))
    (Set rows (Try (Call db_query_res db "SELECT name FROM items;")))
    (If (== (VLen rows) 0) (Ret (Fail "no sqlite rows")))

    (Call log_info "m3_ok" (Str uid))
    (Ret (Ok 1)))

(S)
(Set lfd (Call net_tcp_bind_listen last 0))
(If (Not (IsOk lfd)) (Ret 5))
(Call net_close (Int (ResultValue lfd)))

(Set bad_mac (Call crypto_hmac_sha256 "" "data"))
(If (IsOk bad_mac) (Ret 2))
(Set bad_b64 (Call crypto_b64_dec "!!!"))
(If (IsOk bad_b64) (Ret 3))

(Set res (Call run_checks "{db_path}"))
(If (Not (IsOk res))
    (Do
        (Call log_error "m3_fail" (ResultError res))
        (Ret 4)))
(Ret 0)
"#
        ),
    )
    .unwrap();

    let exe = dir.join(if cfg!(windows) {
        "m3_app.exe"
    } else {
        "m3_app"
    });
    let build = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .arg(&app)
        .arg("--cap=net,sqlite,fs")
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("compile M3.1 app");
    assert!(
        build.status.success(),
        "build failed: {}",
        String::from_utf8_lossy(&build.stderr)
    );
    let run = Command::new(&exe).output().expect("run M3.1 app");
    let stdout = String::from_utf8_lossy(&run.stdout);
    let _ = fs::remove_dir_all(&dir);
    assert!(
        run.status.success(),
        "M3.1 app failed ({:?}): stdout={stdout}, stderr={}",
        run.status.code(),
        String::from_utf8_lossy(&run.stderr)
    );
    assert!(stdout.contains("\"level\":\"info\""), "stdout={stdout}");
    assert!(stdout.contains("\"event\":\"m3_ok\""), "stdout={stdout}");
}

#[test]
fn rejects_unexpected_arguments_before_starting_work() {
    for (args, message) in [
        (&["lsp", "--bogus"][..], "unknown argument"),
        (
            &["check", "missing.llir", "extra.llir"][..],
            "unexpected extra input",
        ),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_llirc"))
            .args(args)
            .output()
            .unwrap();
        assert!(!output.status.success());
        assert!(String::from_utf8_lossy(&output.stderr).contains(message));
    }
}

#[test]
fn inspect_ast_expands_imports_without_execution() {
    let dir = std::env::temp_dir().join(format!("llir-inspect-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("part.llir"), "(P 123)").unwrap();
    fs::write(dir.join("main.llir"), r#"(Import "part.llir") (Ret 0)"#).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .current_dir(&dir)
        .args(["inspect", "--ast", "main.llir"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{:?}", output.stderr);
    let tree = String::from_utf8(output.stdout).unwrap();
    assert_eq!(tree.lines().count(), 2);
    assert!(tree.lines().next().unwrap().contains("123"));
    assert!(tree.lines().last().unwrap().contains("Ret"));
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn test_cli_timings_json_schema_and_deterministic_counts() {
    let dir = std::env::temp_dir().join(format!("llir-timings-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let imp_src = "(Fn helper ((x Int)) -> Int (Ret (+ x 1)))\n";
    let main_src = "(Import \"helper.llir\")\n(P (Call helper 41))\n(Ret 0)\n";
    fs::write(dir.join("helper.llir"), imp_src).unwrap();
    fs::write(dir.join("main.llir"), main_src).unwrap();

    let run_check = || {
        let out = Command::new(env!("CARGO_BIN_EXE_llirc"))
            .current_dir(&dir)
            .args(["check", "main.llir", "--timings=json"])
            .output()
            .expect("run llirc check --timings=json");
        assert!(
            out.status.success(),
            "check --timings=json failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stderr).unwrap()
    };

    let s1 = run_check();
    let s2 = run_check();
    let _ = fs::remove_dir_all(&dir);

    for key in [
        "\"schema_version\":1",
        "\"status\":\"ok\"",
        "\"mode\":\"check\"",
        "\"phases_ns\":{",
        "\"import\":",
        "\"lex\":",
        "\"parse\":",
        "\"codegen\":",
        "\"analysis\":",
        "\"codegen_setup\":",
        "\"type_inference\":",
        "\"symbol_analysis\":",
        "\"lower_emit\":",
        "\"runtime_cache\":",
        "\"native_compile_link\":",
        "\"runtime_cache_hit\":",
        "\"counts\":{",
        "\"source_bytes\":",
        "\"import_bytes\":",
        "\"tokens\":",
        "\"ast_nodes\":",
        "\"generated_c_bytes\":",
        "\"peak_rss_bytes\":",
        "\"total_ns\":",
    ] {
        assert!(s1.contains(key), "missing timings key {key} in: {s1}");
    }

    let extract_counts = |line: &str| -> String {
        let start = line.find("\"counts\":{").expect("counts section");
        let rest = &line[start..];
        let end = rest.find('}').expect("counts closing brace");
        rest[..=end].to_string()
    };
    let c1 = extract_counts(&s1);
    let c2 = extract_counts(&s2);
    assert_eq!(c1, c2, "deterministic counts must match across runs");
    assert!(
        c1.contains(&format!("\"import_bytes\":{}", imp_src.len())),
        "expected import_bytes={}, got {c1}",
        imp_src.len()
    );
    assert!(
        c1.contains(&format!(
            "\"source_bytes\":{}",
            main_src.len() + imp_src.len()
        )),
        "expected total source_bytes, got {c1}"
    );
}

#[test]
fn test_cli_capability_diagnostic_reports_exact_location() {
    let dir = PathBuf::from(format!("target/test_cli_cap_diag_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let src = dir.join("cap.llir");
    fs::write(&src, "(Do (Sh \"echo ok\") (P \"ok\"))\n").unwrap();

    let out = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .args([
            "check",
            src.to_str().unwrap(),
            "--cap=none",
            "--diagnostics=json",
        ])
        .output()
        .expect("run llirc check --diagnostics=json");
    let _ = fs::remove_dir_all(&dir);
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("\"code\":\"E_CAPABILITY\""),
        "expected E_CAPABILITY code: {stderr}"
    );
    assert!(
        stderr.contains("\"line\":1,\"column\":6"),
        "expected exact line:1,column:6 in {stderr}"
    );
}

#[test]
fn test_cli_env_cap_gating_and_manifest_confinement() {
    let dir = PathBuf::from(format!("target/test_cli_gate3_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let env_src = dir.join("env.llir");
    fs::write(&env_src, "(P (Env \"PATH\" \"fallback\"))\n").unwrap();

    let denied = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .args([
            "check",
            env_src.to_str().unwrap(),
            "--cap=none",
            "--diagnostics=json",
        ])
        .output()
        .expect("run env check --cap=none");
    assert!(!denied.status.success());
    let denied_err = String::from_utf8_lossy(&denied.stderr);
    assert!(
        denied_err.contains("\"code\":\"E_CAPABILITY\""),
        "expected E_CAPABILITY for Env under --cap=none: {denied_err}"
    );

    let allowed = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .args(["check", env_src.to_str().unwrap(), "--cap=env"])
        .output()
        .expect("run env check --cap=env");
    assert!(
        allowed.status.success(),
        "expected Env to pass under --cap=env: {}",
        String::from_utf8_lossy(&allowed.stderr)
    );

    // Manifest traversal and non-SHA git rev must be rejected.
    fs::write(dir.join("main.llir"), "(P 1)\n").unwrap();
    fs::write(
        dir.join("llir.toml"),
        "name = \"bad\"\nentry = \"main.llir\"\n[dependencies]\nescape = { path = \"../outside\" }\n",
    )
    .unwrap();
    let trav = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .current_dir(&dir)
        .arg("check")
        .output()
        .expect("run traversal check");
    assert!(!trav.status.success());

    fs::write(
        dir.join("llir.toml"),
        "name = \"bad2\"\nentry = \"main.llir\"\n[dependencies]\nbranch = { git = \"https://example.com/r.git\", rev = \"main\" }\n",
    )
    .unwrap();
    let nonsha = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .current_dir(&dir)
        .arg("check")
        .output()
        .expect("run non-SHA git rev check");
    let _ = fs::remove_dir_all(&dir);
    assert!(!nonsha.status.success());
}

#[test]
fn test_cli_new_std_sse_metrics_and_args_modules() {
    let dir = PathBuf::from(format!("target/test_cli_new_std_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let src = dir.join("mods.llir");
    fs::write(
        &src,
        r#"(Import "std/http/sse.llir")
(Import "std/metrics.llir")
(Import "std/cli/args.llir")
(P (Call sse_event "ping" "hi"))
(P (Call prom_sample "up" 1))
(P (Call cli_opt_or "--mode" "ok"))
(Ret 0)
"#,
    )
    .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .args(["run", src.to_str().unwrap(), "--cap=none"])
        .output()
        .expect("run new std modules");
    let _ = fs::remove_dir_all(&dir);
    let stdout = String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n");
    assert!(
        out.status.success(),
        "new std modules failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(stdout.contains("event: ping\ndata: hi\n\n"), "{stdout}");
    assert!(stdout.contains("up 1\n"), "{stdout}");
    assert!(stdout.contains("ok"), "{stdout}");
}

#[test]
fn test_cli_byte_at_and_chr_primitives() {
    let dir = PathBuf::from(format!("target/test_cli_byte_chr_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let src = dir.join("bc.llir");
    fs::write(
        &src,
        r#"(P (Str (ByteAt "ABC" 0)))
(P ",")
(P (Str (ByteAt "ABC" 2)))
(P ",")
(P (Str (ByteAt "ABC" 3)))
(P ",")
(P (Str (ByteAt "ABC" -1)))
(P ",")
(P (Chr 65))
(P (Chr 90))
(P (Chr 0))
(P (Chr 256))
(Ret 0)
"#,
    )
    .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .args(["run", src.to_str().unwrap(), "--cap=none"])
        .output()
        .expect("run ByteAt/Chr test");
    let _ = fs::remove_dir_all(&dir);
    let stdout = String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n");
    assert!(
        out.status.success(),
        "ByteAt/Chr failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(stdout.trim(), "65,67,-1,-1,AZ");
}

#[test]
fn test_cli_strbuf_growth_and_stale_handle_safety() {
    let dir = PathBuf::from(format!("target/test_cli_strbuf_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let src = dir.join("sb.llir");
    fs::write(
        &src,
        r#"(Set b (SBNew))
(For i 0 200
    (SBPush b "ab"))
(P (Str (SBLen b)))
(P ",")
(P (Str (ByteAt (SBStr b) 0)))
(P ",")
(P (Str (ByteAt (SBStr b) 399)))
(P ",")
(P (Str (SBFree b)))
(P ",")
(P (Str (SBFree b)))
(P ",")
(P (Str (SBPush b "x")))
(P ",")
(P (Str (SBLen b)))
(P ",")
(P (SBStr b))
(Ret 0)
"#,
    )
    .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .args(["run", src.to_str().unwrap(), "--cap=none"])
        .output()
        .expect("run StrBuf test");
    let _ = fs::remove_dir_all(&dir);
    let stdout = String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n");
    assert!(
        out.status.success(),
        "StrBuf failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(stdout.trim(), "400,97,98,1,0,-1,-1,");
}

#[test]
fn test_cli_fsum_ints_streaming_and_cap_gate() {
    let dir = PathBuf::from(format!("target/test_cli_fsum_ints_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let valid = dir.join("valid.txt");
    let empty = dir.join("empty.txt");
    let bad = dir.join("bad.txt");
    let missing = dir.join("missing.txt");
    fs::write(&valid, "10, -3\n  25\t-2\r\n12").unwrap();
    fs::write(&empty, "").unwrap();
    fs::write(&bad, "10 abc 20\n").unwrap();

    let src = dir.join("sum.llir");
    fs::write(
        &src,
        format!(
            r#"(Set rv (FSumInts "{}"))
(Set re (FSumInts "{}"))
(Set rb (FSumInts "{}"))
(Set rm (FSumInts "{}"))
(P (Cat (Str (IsOk rv)) ":" (Str (ResultValue rv)) "|" (Str (IsOk re)) ":" (Str (ResultValue re)) "|" (Str (IsOk rb)) "|" (Str (IsOk rm))))
(Ret 0)
"#,
            valid.to_str().unwrap().replace('\\', "/"),
            empty.to_str().unwrap().replace('\\', "/"),
            bad.to_str().unwrap().replace('\\', "/"),
            missing.to_str().unwrap().replace('\\', "/"),
        ),
    )
    .unwrap();

    // Must fail without --cap=fs
    let denied = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .args(["check", src.to_str().unwrap(), "--cap=none"])
        .output()
        .expect("check denied");
    assert!(!denied.status.success(), "FSumInts must require --cap=fs");

    // Must succeed with --cap=fs
    let out = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .args(["run", src.to_str().unwrap(), "--cap=fs"])
        .output()
        .expect("run FSumInts test");
    let _ = fs::remove_dir_all(&dir);
    let stdout = String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n");
    assert!(
        out.status.success(),
        "FSumInts failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(stdout.trim(), "1:42|1:0|0|0");
}

#[test]
fn test_cli_tagged_union_enum_variant_and_match() {
    let dir = PathBuf::from(format!("target/test_cli_enum_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let src = dir.join("enum.llir");
    fs::write(
        &src,
        r#"(Enum Shape
    (Circle Int)
    (Rect Int Int)
    (Label Str)
    (Empty))

(Set s1 (Variant Shape Circle 7))
(Set s2 (Variant Shape Rect 6 7))
(Set s3 (Variant Shape Label "ok"))
(Set s4 (Variant Shape Empty))

(Match Shape s1
    (Circle r (P (Cat "C:" (Str r))))
    (Rect w h (P (Cat "R:" (Str (* w h)))))
    (Label t (P (Cat "L:" t)))
    (Empty (P "E")))
(Match Shape s2
    (Circle r (P (Cat "C:" (Str r))))
    (Rect w h (P (Cat "R:" (Str (* w h)))))
    (Label t (P (Cat "L:" t)))
    (Empty (P "E")))
(Match Shape s3
    (Label t (P (Cat "L:" t)))
    (Else (P "OTHER")))
(Match Shape s4
    (Empty (P "E"))
    (Else (P "OTHER")))
(Ret 0)
"#,
    )
    .unwrap();

    let out = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .args(["run", src.to_str().unwrap(), "--cap=none"])
        .output()
        .expect("run enum test");
    let stdout = String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n");
    assert!(
        out.status.success(),
        "Enum/Match failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(stdout.trim(), "C:7R:42L:okE");

    // Non-exhaustive Match must be rejected at compile time
    let bad = dir.join("bad_enum.llir");
    fs::write(
        &bad,
        r#"(Enum Bit (Zero) (One))
(Set b (Variant Bit Zero))
(Match Bit b
    (Zero (P 0)))
"#,
    )
    .unwrap();
    let denied = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .args(["check", bad.to_str().unwrap(), "--cap=none"])
        .output()
        .expect("check non-exhaustive match");
    let _ = fs::remove_dir_all(&dir);
    assert!(
        !denied.status.success(),
        "Non-exhaustive Match must fail compile"
    );
}

#[test]
fn test_cli_reference_app_log_analyzer() {
    let dir = PathBuf::from(format!("target/test_log_analyzer_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let data = dir.join("ints.txt");
    let exe = dir.join(if cfg!(windows) {
        "log_analyzer.exe"
    } else {
        "log_analyzer"
    });
    fs::write(&data, "10, -3\n25\t-2\n12\n").unwrap();

    let src =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/log_analyzer/main.llir");
    let build = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .args([
            src.to_str().unwrap(),
            "--cap=fs",
            "-o",
            exe.to_str().unwrap(),
        ])
        .output()
        .expect("build log_analyzer");
    assert!(
        build.status.success(),
        "log_analyzer build failed: {}",
        String::from_utf8_lossy(&build.stderr)
    );

    let run = Command::new(&exe)
        .args(["--file", data.to_str().unwrap()])
        .output()
        .expect("run log_analyzer");
    let _ = fs::remove_dir_all(&dir);
    let stdout = String::from_utf8_lossy(&run.stdout).replace("\r\n", "\n");
    assert!(
        run.status.success(),
        "log_analyzer run failed: {}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert!(stdout.contains("log_analyzer_sum 42"), "stdout={stdout:?}");
}

#[test]
fn test_cli_reference_app_notes_app() {
    let dir = PathBuf::from(format!("target/test_notes_app_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let db = dir.join("notes.db");
    let exe = dir.join(if cfg!(windows) {
        "notes_app.exe"
    } else {
        "notes_app"
    });

    let src = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/notes_app/main.llir");
    let build = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .args([
            src.to_str().unwrap(),
            "--cap=fs,sqlite",
            "-o",
            exe.to_str().unwrap(),
        ])
        .output()
        .expect("build notes_app");
    assert!(
        build.status.success(),
        "notes_app build failed: {}",
        String::from_utf8_lossy(&build.stderr)
    );

    let add = Command::new(&exe)
        .args([
            "--db",
            db.to_str().unwrap(),
            "--cmd",
            "add",
            "--text",
            "hello",
        ])
        .output()
        .expect("notes_app add");
    assert!(
        add.status.success() && String::from_utf8_lossy(&add.stdout).trim() == "saved",
        "add failed: {}",
        String::from_utf8_lossy(&add.stderr)
    );

    let count = Command::new(&exe)
        .args(["--db", db.to_str().unwrap(), "--cmd", "count"])
        .output()
        .expect("notes_app count");
    assert!(
        count.status.success() && String::from_utf8_lossy(&count.stdout).trim() == "1",
        "count failed"
    );

    let list = Command::new(&exe)
        .args(["--db", db.to_str().unwrap(), "--cmd", "list"])
        .output()
        .expect("notes_app list");
    assert!(
        list.status.success() && String::from_utf8_lossy(&list.stdout).contains("1: hello"),
        "list failed"
    );

    let bad = Command::new(&exe)
        .args(["--db", db.to_str().unwrap(), "--cmd", "bogus"])
        .output()
        .expect("notes_app bogus");
    let _ = fs::remove_dir_all(&dir);
    assert!(!bad.status.success(), "unknown cmd must exit nonzero");
}
