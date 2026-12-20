use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};

fn llirc_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_llirc"))
}

fn send_msg(stdin: &mut impl Write, body: &str) {
    write!(stdin, "Content-Length: {}\r\n\r\n{}", body.len(), body).unwrap();
    stdin.flush().unwrap();
}

fn recv_msg(reader: &mut BufReader<impl Read>) -> String {
    let mut content_len: usize = 0;
    loop {
        let mut line = String::new();
        let n = reader.read_line(&mut line).unwrap();
        assert!(n > 0, "unexpected EOF from llirc lsp");
        let trimmed = line.trim();
        if trimmed.is_empty() {
            break;
        }
        if let Some(rest) = trimmed.strip_prefix("Content-Length:") {
            content_len = rest.trim().parse().unwrap();
        }
    }
    let mut buf = vec![0u8; content_len];
    reader.read_exact(&mut buf).unwrap();
    String::from_utf8(buf).unwrap()
}

fn recv_response_for_id(reader: &mut BufReader<impl Read>, id: u64) -> String {
    let needle = format!("\"id\":{}", id);
    loop {
        let msg = recv_msg(reader);
        if msg.contains(&needle) {
            return msg;
        }
    }
}

#[test]
fn test_lsp_dev05_dev06_dev07_stdio_flow() {
    let mut child = Command::new(llirc_bin())
        .arg("lsp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();

    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());

    // 1. Initialize and verify advertised capabilities
    send_msg(
        &mut stdin,
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
    );
    let init_resp = recv_response_for_id(&mut stdout, 1);
    assert!(init_resp.contains("\"definitionProvider\":true"));
    assert!(init_resp.contains("\"codeActionProvider\":true"));
    assert!(init_resp.contains("\"documentFormattingProvider\":true"));

    // 2. DEV05: cross-import definition jump to embedded std/sqlite.llir symbol
    let doc_uri = "file:///virtual/dev05.llir";
    let text = "(Import \"std/sqlite.llir\")\n(Set v (Call db_schema_version \"a.db\"))\n";
    let open_msg = format!(
        r#"{{"jsonrpc":"2.0","method":"textDocument/didOpen","params":{{"textDocument":{{"uri":"{}","languageId":"llir","version":1,"text":{}}}}}}}"#,
        doc_uri,
        serde_json_escape(text)
    );
    send_msg(&mut stdin, &open_msg);
    let _diag1 = recv_msg(&mut stdout);

    send_msg(
        &mut stdin,
        &format!(
            r#"{{"jsonrpc":"2.0","id":2,"method":"textDocument/definition","params":{{"textDocument":{{"uri":"{}"}},"position":{{"line":1,"character":16}}}}}}"#,
            doc_uri
        ),
    );
    let def_resp = recv_response_for_id(&mut stdout, 2);
    assert!(
        def_resp.contains("std/sqlite.llir"),
        "expected cross-import definition in std/sqlite.llir, got: {}",
        def_resp
    );

    // 3. DEV06: safe codeAction hints (must never emit workspace edit granting permissions)
    send_msg(
        &mut stdin,
        r#"{"jsonrpc":"2.0","id":3,"method":"textDocument/codeAction","params":{"textDocument":{"uri":"file:///virtual/dev05.llir"},"context":{"diagnostics":[{"message":"Unused Result from Call"},{"message":"Capability 'net' is disabled by --cap"},{"message":"SQL expects 3 args"}]}}}"#,
    );
    let ca_resp = recv_response_for_id(&mut stdout, 3);
    assert!(ca_resp.contains("Handle Result explicitly"));
    assert!(ca_resp.contains("never auto-granted"));
    assert!(ca_resp.contains("arity"));
    assert!(
        !ca_resp.contains("\"edit\""),
        "codeAction must never silently emit permission-granting edits: {}",
        ca_resp
    );

    // 4. DEV07: didChange refreshes diagnostics without touching disk
    let bad_text = "(Unclosed (P \"hi\")\n";
    let change_msg = format!(
        r#"{{"jsonrpc":"2.0","method":"textDocument/didChange","params":{{"textDocument":{{"uri":"{}","version":2}},"contentChanges":[{{"text":{}}}]}}}}"#,
        doc_uri,
        serde_json_escape(bad_text)
    );
    send_msg(&mut stdin, &change_msg);
    let diag2 = recv_msg(&mut stdout);
    assert!(
        diag2.contains("publishDiagnostics") && diag2.contains("\"severity\":1"),
        "expected error diagnostic after didChange, got: {}",
        diag2
    );

    // 5. Clean shutdown + exit
    send_msg(
        &mut stdin,
        r#"{"jsonrpc":"2.0","id":4,"method":"shutdown"}"#,
    );
    let _ = recv_response_for_id(&mut stdout, 4);
    send_msg(&mut stdin, r#"{"jsonrpc":"2.0","method":"exit"}"#);
    let status = child.wait().unwrap();
    assert!(status.success(), "lsp exited with {}", status);
}

fn serde_json_escape(s: &str) -> String {
    let mut out = String::from("\"");
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}
