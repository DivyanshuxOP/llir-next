use llir_syntax::parser::parse;
use llir_syntax::ast::{Expr, Opcode};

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
            assert_eq!(items[2], Expr::Atom(Opcode::ConstStr("0.0.0.0".to_string())));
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



