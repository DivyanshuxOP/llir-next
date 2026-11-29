use llir_syntax::ast::{Expr, Opcode, Program};

#[test]
fn test_create_program_ast() {
    let prog = Program {
        exprs: vec![
            Expr::List(vec![
                Expr::Atom(Opcode::Socket),
                Expr::Atom(Opcode::ConstI32(8888)),
            ])
        ]
    };
    assert_eq!(prog.exprs.len(), 1);
}
