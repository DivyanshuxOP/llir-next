use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

#[test]
fn test_m2_std_env_path_strings_result_edge_cases() {
    let dir = PathBuf::from(format!("target/test_m1_m3_cov_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    let app = dir.join("m2_cov.llir");
    let exe = dir.join(if cfg!(windows) {
        "m2_cov.exe"
    } else {
        "m2_cov"
    });
    fs::write(
        &app,
        r#"(Import "std/env.llir")
(Import "std/path.llir")
(Import "std/strings.llir")
(Import "std/result.llir")
(Import "std/test.llir")

(If (!= (Call assert_eq_str (Call env_or "LLIR_TEST_SET_VAR" "def") "hello_env" "env_or set") 0) (Ret 1))
(If (!= (Call assert_eq_str (Call env_or "LLIR_TEST_UNSET_VAR_999" "def") "def" "env_or unset") 0) (Ret 2))
(If (!= (Call assert_eq (Call env_int_or "LLIR_TEST_INT_VAR" 99) 42 "env_int_or set") 0) (Ret 3))
(If (!= (Call assert_eq (Call env_int_or "LLIR_TEST_UNSET_VAR_999" 99) 99 "env_int_or unset") 0) (Ret 4))
(If (!= (Call assert_eq (Call env_is_set "LLIR_TEST_SET_VAR") 1 "env_is_set 1") 0) (Ret 5))
(If (!= (Call assert_eq (Call env_is_set "LLIR_TEST_UNSET_VAR_999") 0 "env_is_set 0") 0) (Ret 6))

(If (!= (Call assert_eq_str (Call path_join "" "b.txt") "b.txt" "path_join empty a") 0) (Ret 7))
(If (!= (Call assert_eq_str (Call path_join "dir/" "/file.llir") "dir/file.llir" "path_join slashes") 0) (Ret 8))
(If (!= (Call assert_eq_str (Call path_basename "a\\b\\c.txt") "c.txt" "path_basename win") 0) (Ret 9))
(If (!= (Call assert_eq_str (Call path_ext "a/b/c.llir") "llir" "path_ext hit") 0) (Ret 10))
(If (!= (Call assert_eq_str (Call path_ext "a/b/README") "" "path_ext none") 0) (Ret 11))

(If (!= (Call assert_eq_str (Call str_trim_prefix "pre_val" "pre_") "val" "trim_prefix hit") 0) (Ret 12))
(If (!= (Call assert_eq_str (Call str_trim_prefix "val" "pre_") "val" "trim_prefix miss") 0) (Ret 13))
(If (!= (Call assert_eq_str (Call str_trim_suffix "val.llir" ".llir") "val" "trim_suffix hit") 0) (Ret 14))
(If (!= (Call assert_eq_str (Call str_trim_suffix "val" ".llir") "val" "trim_suffix miss") 0) (Ret 15))

(Set r_ok (Call str_non_empty "abc" "field"))
(Set r_err (Call str_non_empty "" "field"))
(If (!= (Call assert_eq_str (Str (Call res_ok_or r_ok "fb")) "abc" "res_ok_or ok") 0) (Ret 16))
(If (!= (Call assert_eq_str (Str (Call res_ok_or r_err "fb")) "fb" "res_ok_or err") 0) (Ret 17))
(If (!= (Call assert_eq_str (Call res_err_or r_ok "none") "none" "res_err_or ok") 0) (Ret 18))
(If (!= (Call assert_eq_str (Call res_err_or r_err "none") "empty string: field" "res_err_or err") 0) (Ret 19))

(P "M2_COV_OK\n")
(Ret 0)
"#,
    )
    .unwrap();

    let build = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .args([
            app.to_str().unwrap(),
            "--cap=none",
            "-o",
            exe.to_str().unwrap(),
        ])
        .output()
        .expect("compile m2_cov");
    assert!(
        build.status.success(),
        "build failed: {}",
        String::from_utf8_lossy(&build.stderr)
    );

    let run = Command::new(&exe)
        .env("LLIR_TEST_SET_VAR", "hello_env")
        .env("LLIR_TEST_INT_VAR", "42")
        .output()
        .expect("run m2_cov");
    let stdout = String::from_utf8_lossy(&run.stdout);
    let _ = fs::remove_dir_all(&dir);
    assert!(
        run.status.success(),
        "m2_cov failed ({:?}): stdout={stdout}, stderr={}",
        run.status.code(),
        String::from_utf8_lossy(&run.stderr)
    );
    assert!(stdout.contains("M2_COV_OK"), "stdout={stdout}");
}

#[test]
fn test_m3_http_client_ssrf_and_cap_gating() {
    let dir = PathBuf::from(format!("target/test_m3_hc_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    let app = dir.join("hc.llir");
    let exe = dir.join(if cfg!(windows) { "hc.exe" } else { "hc" });
    fs::write(
        &app,
        r#"(Import "std/http_client.llir")
(Set body (Call http_get_body "http://169.254.169.254/latest/meta-data/"))
(If (!= (Call http_last_ok) 0) (Ret 1))
(P "HC_SSRF_BLOCKED\n")
(Ret 0)
"#,
    )
    .unwrap();

    let denied = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .args(["check", app.to_str().unwrap(), "--cap=none"])
        .output()
        .expect("check --cap=none");
    assert!(
        !denied.status.success(),
        "http_client must require --cap=net"
    );

    let build = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .args([
            app.to_str().unwrap(),
            "--cap=net",
            "-o",
            exe.to_str().unwrap(),
        ])
        .output()
        .expect("compile hc");
    assert!(
        build.status.success(),
        "build failed: {}",
        String::from_utf8_lossy(&build.stderr)
    );

    let run = Command::new(&exe).output().expect("run hc");
    let stdout = String::from_utf8_lossy(&run.stdout);
    let _ = fs::remove_dir_all(&dir);
    assert!(run.status.success(), "hc failed: stdout={stdout}");
    assert!(stdout.contains("HC_SSRF_BLOCKED"), "stdout={stdout}");
}

#[test]
fn test_m3_lsp_includes_ffi_and_http_completions() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .arg("lsp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawn llirc lsp");

    let mut stdin = child.stdin.take().unwrap();
    let send_msg = |w: &mut std::process::ChildStdin, body: &str| {
        let frame = format!("Content-Length: {}\r\n\r\n{}", body.len(), body);
        w.write_all(frame.as_bytes()).unwrap();
        w.flush().unwrap();
    };

    send_msg(
        &mut stdin,
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
    );
    send_msg(
        &mut stdin,
        r#"{"jsonrpc":"2.0","id":2,"method":"textDocument/completion","params":{"textDocument":{"uri":"file:///a.llir"},"position":{"line":0,"character":0}}}"#,
    );
    send_msg(
        &mut stdin,
        r#"{"jsonrpc":"2.0","id":3,"method":"shutdown"}"#,
    );
    send_msg(&mut stdin, r#"{"jsonrpc":"2.0","method":"exit"}"#);
    drop(stdin);

    let out = child.wait_with_output().expect("wait lsp");
    assert!(out.status.success(), "lsp exited nonzero");
    let stdout = String::from_utf8_lossy(&out.stdout);
    for expected in [
        "\"label\":\"FFIOpen\"",
        "\"label\":\"FFISym\"",
        "\"label\":\"FFICall0\"",
        "\"label\":\"FFICall1\"",
        "\"label\":\"FFICall2\"",
        "\"label\":\"FFIClose\"",
        "\"label\":\"std/ffi.llir\"",
        "\"label\":\"std/http.llir\"",
    ] {
        assert!(stdout.contains(expected), "missing {expected} in {stdout}");
    }
}
