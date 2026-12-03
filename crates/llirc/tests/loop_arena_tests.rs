use llir_syntax::parser::parse;
use llirc::codegen::Compiler;
use std::fs;
use std::path::Path;
use std::process::Command;

fn run_asan(name: &str, source: &str) {
    let program = parse(source).expect("parse program");
    let c = Compiler::emit_native_c(&program).expect("emit C");
    let c_path = Path::new("target").join(format!("{name}.c"));
    let exe_path = if cfg!(windows) {
        Path::new("target").join(format!("{name}.exe"))
    } else {
        Path::new("target").join(name)
    };
    fs::write(&c_path, &c).expect("write C");

    let cc = if cfg!(windows) { "clang" } else { "gcc" };
    let mut cmd = Command::new(cc);
    cmd.args([
        "-std=c11",
        "-Wall",
        "-Wextra",
        "-Werror",
        "-Wno-unused-function",
        "-Wno-unused-but-set-variable",
        "-Wno-parentheses-equality",
        "-O1",
        "-g",
        "-fsanitize=address,undefined",
        c_path.to_str().unwrap(),
        "-o",
        exe_path.to_str().unwrap(),
    ]);
    if cfg!(windows) {
        cmd.args(["-lws2_32", "-luser32", "-lgdi32"]);
    } else {
        cmd.args(["-lpthread", "-ldl"]);
    }
    let build = cmd.output().expect("compile with ASan/UBSan");
    assert!(
        build.status.success(),
        "C compile failed:\n{}",
        String::from_utf8_lossy(&build.stderr)
    );

    let out = Command::new(&exe_path).output().expect("run ASan binary");
    let _ = fs::remove_file(&c_path);
    let _ = fs::remove_file(&exe_path);
    assert_eq!(
        out.status.code(),
        Some(0),
        "runtime failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn test_loop_arena_reclaims_non_escaping_loops_under_asan() {
    let source = r#"
        (Set acc 0)
        (For i 0 500
            (If (== (% i 10) 0) (Continue))
            (Set s (Cat "item-" (Str i)))
            (Set m (M "k" s "n" i))
            (Set j (JEnc m))
            (Set acc (+ acc (Len j))))
        (Set w 0)
        (While (< w 200)
            (Set w (+ w 1))
            (Set tmp (Cat "w-" (Str w)))
            (Set acc (+ acc (Len tmp)))
            (If (== w 150) (Break)))
        (If (<= acc 0) (Ret 1))
        (Ret 0)
    "#;
    let program = parse(source).expect("parse loop arena test");
    let c = Compiler::emit_native_c(&program).expect("emit C");
    assert!(c.contains("llir_req_arena_enter();"));
    assert!(c.contains("llir_req_arena_reset();"));
    assert!(c.contains("llir_req_arena_leave();"));
    run_asan("test_loop_arena_reclaim", source);
}

#[test]
fn test_loop_arena_skips_when_non_primitive_escapes_or_carries() {
    let escaping_source = r#"
        (Set last_val "")
        (For i 0 50
            (Set s (Cat "val-" (Str i)))
            (Set last_val s))
        (If (Not (EqS last_val "val-49")) (Ret 1))
        (Ret 0)
    "#;
    let escaping_prog = parse(escaping_source).expect("parse escaping loop");
    let escaping_c = Compiler::emit_native_c(&escaping_prog).expect("emit escaping C");
    assert!(!escaping_c.contains("llir_req_arena_reset();"));
    run_asan("test_loop_arena_escape", escaping_source);

    let carried_source = r#"
        (Set acc_s "")
        (For i 0 20
            (Set acc_s (Cat acc_s "x")))
        (If (!= (Len acc_s) 20) (Ret 1))
        (Ret 0)
    "#;
    let carried_prog = parse(carried_source).expect("parse carried loop");
    let carried_c = Compiler::emit_native_c(&carried_prog).expect("emit carried C");
    assert!(!carried_c.contains("llir_req_arena_reset();"));
    run_asan("test_loop_arena_carried", carried_source);
}
