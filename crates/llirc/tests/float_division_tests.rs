use llir_syntax::parser::parse;
use llirc::codegen::Compiler;
use std::process::Command;

#[test]
fn float_division_evaluates_side_effecting_divisor_once() {
    let program = parse(
        r#"
        (Fn next_divisor ()
            (P "divisor-evaluated")
            (Ret 2.0))
        (P (/ 10.0 (Call next_divisor)))
        (Ret 0)
        "#,
    )
    .expect("parse floating-point division program");
    let executable = std::env::temp_dir().join(format!(
        "llir_float_division_once_{}{}",
        std::process::id(),
        std::env::consts::EXE_SUFFIX
    ));

    Compiler::compile_to_binary(&program, &executable).expect("compile division program");
    let output = Command::new(&executable)
        .output()
        .expect("run division program");
    let _ = std::fs::remove_file(&executable);

    assert!(
        output.status.success(),
        "program failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(
        stdout.matches("divisor-evaluated").count(),
        1,
        "the divisor expression must execute once; output was {stdout:?}"
    );
}
