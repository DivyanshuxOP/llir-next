use llir_syntax::ast::{Expr, Opcode};
use llir_syntax::parser::parse;

#[test]
fn test_parse_echo_server_header() {
    let src = "(S) (B last \"0.0.0.0\" 8888)";
    let program = parse(src).expect("Failed to parse S-expression");
    assert_eq!(program.exprs.len(), 2);

    match &program.exprs[0] {
        Expr::List(items) => {
            assert_eq!(items.len(), 1);
            assert_eq!(items[0], Expr::Atom(Opcode::Socket));
        }
        _ => panic!("Expected List for (S)"),
    }

    match &program.exprs[1] {
        Expr::List(items) => {
            assert_eq!(items.len(), 4);
            assert_eq!(items[0], Expr::Atom(Opcode::Bind));
            assert_eq!(items[1], Expr::Ident("last".to_string()));
            assert_eq!(
                items[2],
                Expr::Atom(Opcode::ConstStr("0.0.0.0".to_string()))
            );
            assert_eq!(items[3], Expr::Atom(Opcode::ConstI32(8888)));
        }
        _ => panic!("Expected List for (B ...)"),
    }
}

#[test]
fn test_unbalanced_paren_fails_gracefully() {
    let src = "(S (B last 8888)";
    let result = parse(src);
    assert!(result.is_err());
}

#[test]
fn test_parse_standard_primitives() {
    let src = r#"
        (Set x 10)
        (Set y (+ x 5))
        (If (== y 15) (P "match\n") (P "fail\n"))
        (Sleep 50)
        (Ret 0)
    "#;
    let prog = parse(src).expect("Failed to parse standard primitives");
    assert_eq!(prog.exprs.len(), 5);

    match &prog.exprs[0] {
        Expr::List(items) => {
            assert_eq!(items[0], Expr::Atom(Opcode::Set));
            assert_eq!(items[1], Expr::Ident("x".to_string()));
            assert_eq!(items[2], Expr::Atom(Opcode::ConstI32(10)));
        }
        _ => panic!("Expected List for Set"),
    }
}

#[test]
fn test_parse_without_spans_matches_span_aware_ast() {
    let src = r#"
        (Set value (+ 8 34))
        (If (== value 42) (P "ok") (P "bad"))
    "#;
    let plain = parse(src).expect("plain parser failed");
    let (with_spans, spans) =
        llir_syntax::parser::parse_with_spans(src).expect("span-aware parser failed");
    assert_eq!(plain, with_spans);
    assert_eq!(spans.len(), plain.exprs.len());
}

#[test]
fn test_parser_moves_owned_string_tokens_into_ast() {
    let source = r#"(Set greeting "hello\nworld") (P greeting) (Set greeting "again")"#;
    let plain = parse(source).expect("plain parser failed");
    let (spanned, spans) =
        llir_syntax::parser::parse_with_spans(source).expect("span-aware parser failed");

    assert_eq!(plain, spanned);
    assert_eq!(spans.len(), 3);
    assert_eq!(
        plain.exprs[0],
        Expr::List(vec![
            Expr::Atom(Opcode::Set),
            Expr::Ident("greeting".into()),
            Expr::Atom(Opcode::ConstStr("hello\nworld".into())),
        ])
    );
    assert_eq!(
        plain.exprs[2],
        Expr::List(vec![
            Expr::Atom(Opcode::Set),
            Expr::Ident("greeting".into()),
            Expr::Atom(Opcode::ConstStr("again".into())),
        ])
    );
}

#[test]
fn test_parse_file_gui_and_thread_primitives() {
    let src = r#"
        (FW "data.txt" "hello world")
        (Msg "LLIR Native App" "Zero Electron Bloat!")
        (Win "My Native App" 800 600)
        (T (Loop (Sleep 1000)))
        (Ret 0)
    "#;
    let prog = parse(src).expect("Failed to parse file, GUI, and thread primitives");
    assert_eq!(prog.exprs.len(), 5);
}

#[test]
fn test_parse_rejects_source_over_limit_before_tokenizing() {
    let src = " ".repeat(16 * 1024 * 1024 + 1);
    let result = parse(&src);
    assert!(matches!(
        result,
        Err(llir_syntax::parser::ParseError::SourceLimitExceeded)
    ));
}

#[test]
fn test_parse_file_reports_source_limit_before_partial_utf8_error() {
    let path = std::env::temp_dir().join(format!(
        "llir_parser_source_limit_{}_{}.llir",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    let limit = 16 * 1024 * 1024;
    let mut source = vec![b' '; limit + 2];
    source[limit] = 0xC3;
    source[limit + 1] = 0xA9;
    std::fs::write(&path, source).expect("write oversized UTF-8 source");

    let result = llir_syntax::parser::parse_file_with_spans(&path);
    let _ = std::fs::remove_file(&path);

    assert!(matches!(
        result,
        Err(llir_syntax::parser::ParseError::ImportError(message))
            if message.contains("source and imported files exceed 16 MiB limit")
    ));
}

#[test]
fn test_lexer_rejects_token_count_over_limit() {
    let src = "0 ".repeat(llir_syntax::lexer::MAX_TOKEN_COUNT + 1);
    let result = llir_syntax::lexer::tokenize_with_spans(&src);
    assert!(result.unwrap_err().0.contains("Token count exceeds limit"));
}

#[test]
fn test_imports_share_one_cumulative_token_budget() {
    let import_dir = std::env::temp_dir().join(format!(
        "llir_parser_tokens_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    std::fs::create_dir_all(&import_dir).expect("create parser token-limit directory");
    let root = format!(
        "(Import \"child.llir\")\n{}",
        "0 ".repeat(llir_syntax::lexer::MAX_TOKEN_COUNT / 2 + 1)
    );
    let child = "0 ".repeat(llir_syntax::lexer::MAX_TOKEN_COUNT / 2 + 1);
    std::fs::write(import_dir.join("child.llir"), child).expect("write child source");

    let result = llir_syntax::parser::parse_with_imports(&root, Some(&import_dir));
    let _ = std::fs::remove_dir_all(&import_dir);

    assert!(matches!(
        result,
        Err(llir_syntax::parser::ParseError::LexError(message))
            if message.contains("Token count exceeds limit")
    ));
}

#[test]
fn test_imports_share_one_cumulative_source_byte_budget() {
    let import_dir = std::env::temp_dir().join(format!(
        "llir_parser_source_bytes_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    std::fs::create_dir_all(&import_dir).expect("create parser source-limit directory");

    let limit = 16 * 1024 * 1024;
    let root_prefix = "(Import \"child.llir\")\n";
    let root = format!("{root_prefix}{}", " ".repeat(limit / 2 - root_prefix.len()));
    let child = " ".repeat(limit / 2 + 1);
    assert!(root.len() < limit && child.len() < limit);
    std::fs::write(import_dir.join("child.llir"), child).expect("write child source");

    let result = llir_syntax::parser::parse_with_imports(&root, Some(&import_dir));
    let _ = std::fs::remove_dir_all(&import_dir);

    assert!(matches!(
        result,
        Err(llir_syntax::parser::ParseError::ImportError(message))
            if message.contains("source and imported files exceed 16 MiB limit")
    ));
}

#[test]
fn test_timed_file_parse_counts_imported_sources_and_tokens() {
    let import_dir = std::env::temp_dir().join(format!(
        "llir_parser_timing_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    std::fs::create_dir_all(&import_dir).expect("create parser timing directory");
    let root = "(Import \"child.llir\")\n(Ret 0)";
    let child = "(Set imported 7)";
    let root_path = import_dir.join("root.llir");
    std::fs::write(&root_path, root).expect("write root source");
    std::fs::write(import_dir.join("child.llir"), child).expect("write imported source");

    let result = llir_syntax::parser::parse_file_with_spans_timed(&root_path);
    let _ = std::fs::remove_dir_all(&import_dir);
    let (program, _, measurements) = result.expect("timed parse failed");

    assert_eq!(measurements.source_bytes, root.len() + child.len());
    assert!(measurements.token_count > 0);
    assert!(measurements.lex_ns > 0);
    assert!(measurements.parse_ns > 0);
    assert_eq!(measurements.ast_nodes, 7);
    assert_eq!(program.exprs.len(), 2);
}

#[test]
fn test_bare_filename_import_blocks_parent_traversal() {
    let tmp = std::env::temp_dir().join(format!("llir_bare_root_{}", std::process::id()));
    let sub = tmp.join("sub");
    std::fs::create_dir_all(&sub).unwrap();
    std::fs::write(tmp.join("outside.llir"), "(Ret 0)\n").unwrap();
    std::fs::write(sub.join("main.llir"), "(Import \"../outside.llir\")\n").unwrap();

    let prev = std::env::current_dir().unwrap();
    std::env::set_current_dir(&sub).unwrap();
    let res = llir_syntax::parser::parse_file_with_spans(std::path::Path::new("main.llir"));
    std::env::set_current_dir(prev).unwrap();
    let _ = std::fs::remove_dir_all(&tmp);

    let err = res.expect_err("bare filename must confine Import to current directory");
    assert!(
        err.to_string().contains("escapes project root directory"),
        "unexpected error: {err}"
    );
}

#[test]
fn test_format_source_preserves_header_comment_newline() {
    let src = "(If 1 ; keep header comment separate\n(P \"ok\"))\n";
    let formatted = llir_syntax::formatter::format_source(src).expect("format_source");
    assert!(
        formatted.contains("; keep header comment separate\n"),
        "comment must end with a newline before the body: {formatted:?}"
    );
    assert!(
        !formatted.contains("; keep header comment separate (P"),
        "body must not be commented out onto the comment line: {formatted:?}"
    );
    let formatted_twice =
        llir_syntax::formatter::format_source(&formatted).expect("format_source idempotent");
    assert_eq!(formatted, formatted_twice);
}

#[test]
fn test_parser_and_formatter_fuzz_corpus_no_panic() {
    let seeds = [
        "",
        "(",
        ")",
        "(()))(((",
        "\"unterminated",
        "\"escape\\",
        "; comment only",
        "(If 1 ; hdr\n(P \"a\"))\n",
        "(Fn f (x y) (Ret (+ x y)))",
        "(Set a (- 0 2147483648))",
        "(Import \"\")",
        "(Import \"../etc/passwd\")",
    ];
    for s in seeds {
        let _ = llir_syntax::parser::parse(s);
        let _ = llir_syntax::parser::parse_with_spans(s);
        if let Ok(fmt1) = llir_syntax::formatter::format_source(s) {
            let fmt2 = llir_syntax::formatter::format_source(&fmt1).expect("idempotent format");
            assert_eq!(fmt1, fmt2);
        }
    }

    // Deterministic xorshift64 mutation corpus over LLIR alphabet (500 cases)
    let alphabet = b"() \n\t;\"\\abcdefghijklmnopqrstuvwxyz0123456789+-*/!=<>";
    let mut rng: u64 = 0x9E37_79B9_7F4A_7C15;
    for case_idx in 0..500usize {
        let len = (case_idx * 7) % 192 + 1;
        let mut buf = String::with_capacity(len);
        for _ in 0..len {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            let ch = alphabet[(rng as usize) % alphabet.len()] as char;
            buf.push(ch);
        }
        let _ = llir_syntax::parser::parse(&buf);
        let _ = llir_syntax::parser::parse_with_spans(&buf);
        if let Ok(fmt1) = llir_syntax::formatter::format_source(&buf) {
            let fmt2 =
                llir_syntax::formatter::format_source(&fmt1).expect("idempotent fuzz format");
            assert_eq!(fmt1, fmt2);
        }
    }
}

#[test]
fn import_root_is_resolved_only_when_imported() {
    use llir_syntax::parser::parse_with_imports;
    use std::path::Path;
    assert!(parse_with_imports("(Ret 0)", Some(Path::new(""))).is_ok());
    let missing = std::env::temp_dir().join(format!("llir-missing-root-{}", std::process::id()));
    assert!(parse_with_imports("(Ret 0)", Some(&missing)).is_ok());
    let err = parse_with_imports("(Import \"missing.llir\")", Some(&missing)).unwrap_err();
    assert!(err.to_string().contains("Cannot resolve import root"));
}
