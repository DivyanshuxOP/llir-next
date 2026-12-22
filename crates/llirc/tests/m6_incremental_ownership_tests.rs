use std::time::Instant;

use llir_syntax::parser::parse_with_spans;
use llirc::ownership::{analyze_ownership_incremental, OwnershipCache};

#[test]
fn m6_incremental_cache_hits_and_invalidates_dependents_without_stale_diagnostics() {
    let mut cache = OwnershipCache::new();

    // v1: consume does NOT free h yet -> caller is clean
    let v1 = r#"(Fn consume ((h Int)) -> Int (Ret 0))
(Fn caller () -> Int (Set a (SBNew)) (Call consume a) (SBFree a) (Ret 0))
(Fn unrelated () -> Int (Set b (SBNew)) (SBFree b) (Ret 0))
(P "ok")
"#;
    let (p1, s1) = parse_with_spans(v1).unwrap();
    let r1 = analyze_ownership_incremental(&p1, Some(&s1), &mut cache);
    assert!(r1.findings.is_empty(), "v1 findings: {:?}", r1.findings);
    assert_eq!(cache.last_stats.fn_hits, 0);
    assert_eq!(cache.last_stats.fn_misses, 3);
    assert!(!cache.last_stats.top_level_hit);

    // v1 repeated unchanged -> 100% cache hit
    let r1_warm = analyze_ownership_incremental(&p1, Some(&s1), &mut cache);
    assert_eq!(r1_warm, r1);
    assert_eq!(cache.last_stats.fn_hits, 3);
    assert_eq!(cache.last_stats.fn_misses, 0);
    assert!(cache.last_stats.top_level_hit);

    // v2: edit ONLY unrelated -> consume & caller stay cached (2 hits, 1 miss)
    let v2 = r#"(Fn consume ((h Int)) -> Int (Ret 0))
(Fn caller () -> Int (Set a (SBNew)) (Call consume a) (SBFree a) (Ret 0))
(Fn unrelated () -> Int (Set b (SBNew)) (SBPush b "x") (SBFree b) (Ret 0))
(P "ok")
"#;
    let (p2, s2) = parse_with_spans(v2).unwrap();
    let r2 = analyze_ownership_incremental(&p2, Some(&s2), &mut cache);
    assert!(r2.findings.is_empty());
    assert_eq!(cache.last_stats.fn_hits, 2);
    assert_eq!(cache.last_stats.fn_misses, 1);
    assert!(cache.last_stats.top_level_hit);

    // v3: edit consume to free h -> caller MUST invalidate automatically & report E_OWN_DOUBLE_FREE
    let v3 = r#"(Fn consume ((h Int)) -> Int (SBFree h) (Ret 0))
(Fn caller () -> Int (Set a (SBNew)) (Call consume a) (SBFree a) (Ret 0))
(Fn unrelated () -> Int (Set b (SBNew)) (SBPush b "x") (SBFree b) (Ret 0))
(P "ok")
"#;
    let (p3, s3) = parse_with_spans(v3).unwrap();
    let r3 = analyze_ownership_incremental(&p3, Some(&s3), &mut cache);
    assert_eq!(
        cache.last_stats.fn_hits, 1,
        "only unrelated should hit cache: {:?}",
        cache.last_stats
    );
    assert_eq!(cache.last_stats.fn_misses, 2);
    assert!(
        r3.findings
            .iter()
            .any(|f| f.scope == "caller" && f.code == "E_OWN_DOUBLE_FREE"),
        "expected caller E_OWN_DOUBLE_FREE, got {:?}",
        r3.findings
    );

    // v4: delete caller -> stale finding MUST disappear immediately
    let v4 = r#"(Fn consume ((h Int)) -> Int (SBFree h) (Ret 0))
(Fn unrelated () -> Int (Set b (SBNew)) (SBPush b "x") (SBFree b) (Ret 0))
(P "ok")
"#;
    let (p4, s4) = parse_with_spans(v4).unwrap();
    let r4 = analyze_ownership_incremental(&p4, Some(&s4), &mut cache);
    assert!(
        r4.findings.is_empty(),
        "deleted caller left stale findings: {:?}",
        r4.findings
    );
}

#[test]
fn m6_large_multifunction_incremental_edit_reuses_unchanged_functions() {
    let mut src_a = String::new();
    let mut src_b = String::new();
    for i in 0..40 {
        src_a.push_str(&format!(
            "(Fn f{i} () -> Int (Set h (SBNew)) (If (== 1 1) (SBFree h) (SBFree h)) (Ret 0))\n"
        ));
        if i == 20 {
            src_b.push_str(&format!(
                "(Fn f{i} () -> Int (Set h (SBNew)) (SBPush h \"edited\") (If (== 1 1) (SBFree h) (SBFree h)) (Ret 0))\n"
            ));
        } else {
            src_b.push_str(&format!(
                "(Fn f{i} () -> Int (Set h (SBNew)) (If (== 1 1) (SBFree h) (SBFree h)) (Ret 0))\n"
            ));
        }
    }
    src_a.push_str("(P \"done\")\n");
    src_b.push_str("(P \"done\")\n");

    let (pa, sa) = parse_with_spans(&src_a).unwrap();
    let (pb, sb) = parse_with_spans(&src_b).unwrap();
    let mut cache = OwnershipCache::new();

    let t0 = Instant::now();
    let ra = analyze_ownership_incremental(&pa, Some(&sa), &mut cache);
    let cold_us = t0.elapsed().as_micros();
    assert!(ra.findings.is_empty());
    assert_eq!(cache.last_stats.fn_hits, 0);
    assert_eq!(cache.last_stats.fn_misses, 40);

    let t1 = Instant::now();
    let rb = analyze_ownership_incremental(&pb, Some(&sb), &mut cache);
    let warm_us = t1.elapsed().as_micros();
    assert!(rb.findings.is_empty());
    assert_eq!(cache.last_stats.fn_hits, 39);
    assert_eq!(cache.last_stats.fn_misses, 1);
    assert!(cache.last_stats.top_level_hit);

    println!("M6_LARGE_40FN: cold_us={cold_us} warm_1edit_us={warm_us} hits=39/40");
}

fn lsp_frame(json: &str) -> String {
    format!("Content-Length: {}\r\n\r\n{}", json.len(), json)
}

fn lsp_run(enable_ownership: bool, requests: &[String]) -> String {
    use std::io::Write;
    use std::process::{Command, Stdio};

    let mut cmd = Command::new(env!("CARGO_BIN_EXE_llirc"));
    cmd.arg("lsp").stdin(Stdio::piped()).stdout(Stdio::piped());
    if enable_ownership {
        cmd.env("LLIR_LSP_OWNERSHIP", "1");
    } else {
        cmd.env_remove("LLIR_LSP_OWNERSHIP");
    }
    let mut child = cmd.spawn().expect("spawn llirc lsp");
    let mut stdin = child.stdin.take().unwrap();
    for req in requests {
        stdin.write_all(lsp_frame(req).as_bytes()).unwrap();
    }
    drop(stdin);
    let out = child.wait_with_output().unwrap();
    String::from_utf8_lossy(&out.stdout).to_string()
}

#[test]
fn m6_lsp_ownership_is_opt_in_and_clears_stale_diagnostics_on_fix() {
    let uri = "file:///m6_own.llir";
    let bad = "(Set a (SBNew))\\n(Set b (SBNew))\\n(SBFree a)\\n(SBFree a)\\n";
    let fixed = "(Set a (SBNew))\\n(Set b (SBNew))\\n(SBFree a)\\n(SBFree b)\\n";
    let msgs = vec![
        "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{}}".to_string(),
        format!(
            "{{\"jsonrpc\":\"2.0\",\"method\":\"textDocument/didOpen\",\"params\":{{\"textDocument\":{{\"uri\":\"{uri}\",\"languageId\":\"llir\",\"version\":1,\"text\":\"{bad}\"}}}}}}"
        ),
        format!(
            "{{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"textDocument/codeAction\",\"params\":{{\"textDocument\":{{\"uri\":\"{uri}\"}},\"context\":{{\"diagnostics\":[{{\"code\":\"E_OWN_DOUBLE_FREE\",\"message\":\"double free\"}}]}}}}}}"
        ),
        format!(
            "{{\"jsonrpc\":\"2.0\",\"method\":\"textDocument/didChange\",\"params\":{{\"textDocument\":{{\"uri\":\"{uri}\",\"version\":2}},\"contentChanges\":[{{\"text\":\"{fixed}\"}}]}}}}"
        ),
        format!(
            "{{\"jsonrpc\":\"2.0\",\"method\":\"textDocument/didClose\",\"params\":{{\"textDocument\":{{\"uri\":\"{uri}\"}}}}}}"
        ),
        "{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"shutdown\"}".to_string(),
        "{\"jsonrpc\":\"2.0\",\"method\":\"exit\"}".to_string(),
    ];

    // 1. Default LSP (opt-in unset) emits no ownership diagnostics
    let off_out = lsp_run(false, &msgs);
    assert!(
        !off_out.contains("llirc-ownership"),
        "default LSP unexpectedly ran ownership pass: {off_out}"
    );

    // 2. Opt-in LSP emits ownership diagnostics, aligned codeAction, and clears cleanly after fix
    let on_out = lsp_run(true, &msgs);
    assert!(
        on_out.contains("\"code\":\"E_OWN_DOUBLE_FREE\"")
            && on_out.contains("\"source\":\"llirc-ownership\""),
        "missing E_OWN_DOUBLE_FREE in opt-in LSP: {on_out}"
    );
    assert!(
        on_out.contains("\"code\":\"E_OWN_LEAK\""),
        "missing E_OWN_LEAK in opt-in LSP: {on_out}"
    );
    assert!(
        on_out.contains("E_OWN_DOUBLE_FREE: Release each acquired StrBuf handle"),
        "missing E_OWN_DOUBLE_FREE quickfix: {on_out}"
    );
    assert!(
        on_out.contains("\"diagnostics\":[]"),
        "fixed didChange did not clear diagnostics: {on_out}"
    );
}

#[test]
fn m7_top_level_prefix_reuse_matches_full_analysis_exactly() {
    use llirc::ownership::analyze_strbuf_ownership;

    let mut base = String::from("(Set x 1)\n");
    for i in 0..30 {
        base.push_str(&format!(
            "(Set h{i} (SBNew))\n(If (== x 1) (SBFree h{i}) (SBFree h{i}))\n"
        ));
    }
    let v1 = format!("{base}(P \"v1\")\n");
    let v2 = format!("{base}(P \"v2\")\n");
    let v3 = format!("{base}(SBFree h0)\n");

    let mut cache = OwnershipCache::new();
    let (p1, s1) = parse_with_spans(&v1).unwrap();
    let r1 = analyze_ownership_incremental(&p1, Some(&s1), &mut cache);
    assert_eq!(r1, analyze_strbuf_ownership(&p1, Some(&s1)));
    assert_eq!(cache.last_stats.top_prefix_reused, 0);
    assert_eq!(cache.last_stats.top_stmts_recomputed, 62);

    // Edit ONLY the final statement -> reuse nearest sparse stride checkpoint (32 of 62)
    let (p2, s2) = parse_with_spans(&v2).unwrap();
    let r2 = analyze_ownership_incremental(&p2, Some(&s2), &mut cache);
    assert_eq!(r2, analyze_strbuf_ownership(&p2, Some(&s2)));
    assert_eq!(cache.last_stats.top_prefix_reused, 32);
    assert_eq!(cache.last_stats.top_stmts_recomputed, 30);
    assert!(cache.retained_checkpoints() <= 2);

    // Introduce a double-free on the final line -> exact match with full analysis!
    let (p3, s3) = parse_with_spans(&v3).unwrap();
    let r3 = analyze_ownership_incremental(&p3, Some(&s3), &mut cache);
    let full3 = analyze_strbuf_ownership(&p3, Some(&s3));
    assert_eq!(r3, full3);
    assert_eq!(cache.last_stats.top_prefix_reused, 32);
    assert_eq!(cache.last_stats.top_stmts_recomputed, 30);
    assert!(
        r3.findings
            .iter()
            .any(|f| f.code == "E_OWN_DOUBLE_FREE" && f.certainty == "definite"),
        "expected definite E_OWN_DOUBLE_FREE, got {:?}",
        r3.findings
    );

    // Edit an earlier statement -> invalidates from there forward and matches full analysis!
    let v4 = v3.replace("(Set h15 (SBNew))", "(Set h15 (SBNew))\n(Set z 9)");
    let (p4, s4) = parse_with_spans(&v4).unwrap();
    let r4 = analyze_ownership_incremental(&p4, Some(&s4), &mut cache);
    assert_eq!(r4, analyze_strbuf_ownership(&p4, Some(&s4)));
}
