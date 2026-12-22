use std::io::Write;
use std::process::{Command, Stdio};
use std::time::Instant;

use llir_syntax::parser::parse_with_spans;
use llirc::ownership::{analyze_ownership_incremental, analyze_strbuf_ownership, OwnershipCache};

#[test]
fn m9_stmt_meta_is_exact_24_bytes() {
    assert_eq!(OwnershipCache::meta_entry_bytes(), 24);
}

#[test]
fn m9_adaptive_checkpoints_cover_10k_25k_and_50k_statements() {
    use llir_syntax::ast::{Expr, Opcode, Program};

    for n in [10_000usize, 25_000, 50_000] {
        let pairs = n / 2;
        let (p1, s1, p2, s2) = if n <= 25_000 {
            let mut base = String::with_capacity(n * 22);
            for i in 0..pairs {
                base.push_str(&format!("(Set h{i} (SBNew))\n(SBFree h{i})\n"));
            }
            let (p1, s1) = parse_with_spans(&format!("{base}(P \"v1\")\n")).unwrap();
            let (p2, s2) = parse_with_spans(&format!("{base}(P \"v2\")\n")).unwrap();
            (p1, Some(s1), p2, Some(s2))
        } else {
            // 50K SBNew/SBFree exceeds the lexer's 262,144-token DoS cap; construct AST directly.
            let mut exprs1 = Vec::with_capacity(n + 1);
            for i in 0..pairs {
                let name = format!("h{i}");
                exprs1.push(Expr::List(vec![
                    Expr::Atom(Opcode::Set),
                    Expr::Ident(name.clone()),
                    Expr::List(vec![Expr::Atom(Opcode::SBNew)]),
                ]));
                exprs1.push(Expr::List(vec![
                    Expr::Atom(Opcode::SBFree),
                    Expr::Ident(name),
                ]));
            }
            let mut exprs2 = exprs1.clone();
            exprs1.push(Expr::List(vec![
                Expr::Atom(Opcode::Print),
                Expr::Atom(Opcode::ConstStr("v1".into())),
            ]));
            exprs2.push(Expr::List(vec![
                Expr::Atom(Opcode::Print),
                Expr::Atom(Opcode::ConstStr("v2".into())),
            ]));
            (
                Program { exprs: exprs1 },
                None,
                Program { exprs: exprs2 },
                None,
            )
        };

        let mut cache = OwnershipCache::new();

        let t0 = Instant::now();
        let r1 = analyze_ownership_incremental(&p1, s1.as_deref(), &mut cache);
        let cold_us = t0.elapsed().as_micros();
        assert!(
            r1.findings.is_empty(),
            "unexpected findings on clean n={n}: {:?}",
            r1.findings
        );

        let t1 = Instant::now();
        let r2 = analyze_ownership_incremental(&p2, s2.as_deref(), &mut cache);
        let warm_us = t1.elapsed().as_micros();
        assert!(
            r2.findings.is_empty(),
            "unexpected warm findings on clean n={n}: {:?}",
            r2.findings
        );

        if n == 10_000 {
            let full2 = analyze_strbuf_ownership(&p2, s2.as_deref());
            assert_eq!(r2, full2, "warm incremental mismatch vs full at n={n}");
        }

        let st = cache.last_stats;
        assert!(st.retained_checkpoints <= 128, "n={n}: {:?}", st);
        assert!(
            st.checkpoint_bytes <= OwnershipCache::max_checkpoint_budget_bytes(),
            "checkpoint byte budget exceeded at n={n}: {:?}",
            st
        );
        assert_eq!(cache.retained_meta_len(), n + 1);
        println!(
            "M9_SCALE n={n} stride={} checkpoints={} bytes={} reused={} recomputed={} cold_us={cold_us} warm_us={warm_us}",
            st.checkpoint_stride,
            st.retained_checkpoints,
            st.checkpoint_bytes,
            st.top_prefix_reused,
            st.top_stmts_recomputed
        );
    }
}

fn lsp_frame(json: &str) -> String {
    format!("Content-Length: {}\r\n\r\n{}", json.len(), json)
}

#[test]
fn m9_lsp_handles_multiple_open_documents_and_clears_on_close() {
    let mut requests =
        vec!["{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{}}".to_string()];
    for i in 0..8 {
        let uri = format!("file:///m9_doc_{i}.llir");
        let text = if i % 2 == 0 {
            "(Set a (SBNew))\\n(SBFree a)\\n(SBFree a)\\n"
        } else {
            "(Set a (SBNew))\\n(SBFree a)\\n"
        };
        requests.push(format!(
            "{{\"jsonrpc\":\"2.0\",\"method\":\"textDocument/didOpen\",\"params\":{{\"textDocument\":{{\"uri\":\"{uri}\",\"languageId\":\"llir\",\"version\":1,\"text\":\"{text}\"}}}}}}"
        ));
    }
    for i in 0..8 {
        let uri = format!("file:///m9_doc_{i}.llir");
        requests.push(format!(
            "{{\"jsonrpc\":\"2.0\",\"method\":\"textDocument/didClose\",\"params\":{{\"textDocument\":{{\"uri\":\"{uri}\"}}}}}}"
        ));
    }
    requests.push("{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"shutdown\"}".to_string());
    requests.push("{\"jsonrpc\":\"2.0\",\"method\":\"exit\"}".to_string());

    let mut child = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .arg("lsp")
        .env("LLIR_LSP_OWNERSHIP", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawn llirc lsp");
    let mut stdin = child.stdin.take().unwrap();
    for req in &requests {
        stdin.write_all(lsp_frame(req).as_bytes()).unwrap();
    }
    drop(stdin);
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);

    for i in 0..8 {
        let uri = format!("file:///m9_doc_{i}.llir");
        if i % 2 == 0 {
            assert!(
                stdout.contains(&format!("\"uri\":\"{uri}\",\"diagnostics\":[{{\"range\":"))
                    && stdout.contains("E_OWN_DOUBLE_FREE"),
                "missing double-free diagnostic for {uri}"
            );
        } else {
            assert!(
                stdout.contains(&format!("\"uri\":\"{uri}\",\"diagnostics\":[]")),
                "unexpected diagnostic for clean {uri}"
            );
        }
    }
}
