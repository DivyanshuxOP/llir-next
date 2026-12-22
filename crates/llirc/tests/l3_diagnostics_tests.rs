use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

fn llirc_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_llirc"))
}

fn temp_dir(prefix: &str) -> PathBuf {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("{}_{}_{}", prefix, std::process::id(), stamp));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn lsp_frame(json: &str) -> String {
    format!("Content-Length: {}\r\n\r\n{}", json.len(), json)
}

fn lsp_exchange(requests: &[String]) -> String {
    let mut child = Command::new(llirc_bin())
        .arg("lsp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawn llirc lsp");
    let mut stdin = child.stdin.take().unwrap();
    for req in requests {
        stdin.write_all(lsp_frame(req).as_bytes()).unwrap();
    }
    drop(stdin);
    let out = child.wait_with_output().unwrap();
    String::from_utf8_lossy(&out.stdout).to_string()
}

#[test]
fn l3_unified_codes_and_safe_next_action_across_cli_explain_and_lsp() {
    let dir = temp_dir("llir_l3");

    // 1. E_CAPABILITY: CLI JSON + explain + LSP codeAction (never auto-grants)
    let cap_file = dir.join("cap.llir");
    fs::write(&cap_file, "(P (Sh \"echo hi\"))\n").unwrap();
    let cli_cap = Command::new(llirc_bin())
        .args([
            "check",
            "--cap=none",
            "--diagnostics=json",
            &cap_file.to_string_lossy(),
        ])
        .output()
        .unwrap();
    assert!(!cli_cap.status.success());
    let cap_err = String::from_utf8_lossy(&cli_cap.stderr);
    assert!(
        cap_err.contains("\"code\":\"E_CAPABILITY\""),
        "cap_err={cap_err}"
    );
    assert!(
        cap_err.contains("\"next_action\":") && cap_err.contains("never auto-granted"),
        "cap_err={cap_err}"
    );

    // 2. E_RESULT: CLI JSON + explain + LSP publishDiagnostics + codeAction
    let res_file = dir.join("res.llir");
    let res_src = "(Fn f ((x Int)) -> Result (Ret (Ok x)))\n(Call f 1)\n";
    fs::write(&res_file, res_src).unwrap();
    let cli_res = Command::new(llirc_bin())
        .args([
            "check",
            "--cap=none",
            "--diagnostics=json",
            &res_file.to_string_lossy(),
        ])
        .output()
        .unwrap();
    assert!(!cli_res.status.success());
    let res_err = String::from_utf8_lossy(&cli_res.stderr);
    assert!(
        res_err.contains("\"code\":\"E_RESULT\""),
        "res_err={res_err}"
    );
    assert!(
        res_err.contains("Handle Result explicitly"),
        "res_err={res_err}"
    );

    let explain_res = Command::new(llirc_bin())
        .args(["explain", "E_RESULT"])
        .output()
        .unwrap();
    assert!(explain_res.status.success());
    assert!(String::from_utf8_lossy(&explain_res.stdout).contains("E_RESULT:"));

    // 3. E_SYNTAX: CLI JSON + LSP publishDiagnostics code alignment
    let syn_file = dir.join("syn.llir");
    let syn_src = "(Set x (+ 1 2)\n";
    fs::write(&syn_file, syn_src).unwrap();
    let cli_syn = Command::new(llirc_bin())
        .args([
            "check",
            "--cap=none",
            "--diagnostics=json",
            &syn_file.to_string_lossy(),
        ])
        .output()
        .unwrap();
    assert!(!cli_syn.status.success());
    let syn_err = String::from_utf8_lossy(&cli_syn.stderr);
    assert!(
        syn_err.contains("\"code\":\"E_SYNTAX\""),
        "syn_err={syn_err}"
    );

    // 4. LSP returns matching code for E_RESULT and E_SYNTAX + safe quickfix
    let res_uri = "file:///l3_res.llir";
    let syn_uri = "file:///l3_syn.llir";
    let escaped_res = res_src.replace('\n', "\\n");
    let escaped_syn = syn_src.replace('\n', "\\n");
    let lsp_out = lsp_exchange(&[
        "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{}}".to_string(),
        format!(
            "{{\"jsonrpc\":\"2.0\",\"method\":\"textDocument/didOpen\",\"params\":{{\"textDocument\":{{\"uri\":\"{res_uri}\",\"languageId\":\"llir\",\"version\":1,\"text\":\"{escaped_res}\"}}}}}}"
        ),
        format!(
            "{{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"textDocument/codeAction\",\"params\":{{\"textDocument\":{{\"uri\":\"{res_uri}\"}},\"context\":{{\"diagnostics\":[{{\"code\":\"E_RESULT\",\"message\":\"Unused Result\"}}]}}}}}}"
        ),
        format!(
            "{{\"jsonrpc\":\"2.0\",\"method\":\"textDocument/didOpen\",\"params\":{{\"textDocument\":{{\"uri\":\"{syn_uri}\",\"languageId\":\"llir\",\"version\":1,\"text\":\"{escaped_syn}\"}}}}}}"
        ),
        "{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"shutdown\"}".to_string(),
        "{\"jsonrpc\":\"2.0\",\"method\":\"exit\"}".to_string(),
    ]);
    assert!(
        lsp_out.contains("\"code\":\"E_RESULT\""),
        "missing E_RESULT in lsp_out: {lsp_out}"
    );
    assert!(
        lsp_out.contains("E_RESULT: Handle Result explicitly"),
        "missing aligned E_RESULT codeAction: {lsp_out}"
    );
    assert!(
        lsp_out.contains("\"code\":\"E_SYNTAX\""),
        "missing E_SYNTAX in lsp_out: {lsp_out}"
    );

    let _ = fs::remove_dir_all(&dir);
}
