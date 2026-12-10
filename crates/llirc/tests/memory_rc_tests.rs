use llir_syntax::parser::parse;
use llirc::codegen::Compiler;
use std::fs;
use std::path::Path;
use std::process::Command;

#[test]
fn test_shared_weak_upgrade_and_deterministic_drop_asan() {
    let source = r#"
        (Fn read_upgraded ((w Dyn)) -> Result
            (Set s (Try (Upgrade w)))
            (Set inner (SharedGet s))
            (Set val (Int (MGet inner "n")))
            (Drop s)
            (Ret (Ok val)))

        ; Loop arena allocation promoted cleanly into Shared heap control block
        (Set outer_w (JDec "null"))
        (For i 1 2
            (Set payload (M "n" 42 "tag" "m2_rc"))
            (Set s1 (Shared payload))
            (Set s2 (Share s1))
            (Set w (Weak s1))
            (Set outer_w w)
            (Drop s1)
            (Set v1 (UnwrapOr (Call read_upgraded w) -1))
            (If (!= v1 42) (Ret 1))
            (Drop s2))

        ; All strong refs dropped; Upgrade must fail cleanly without UAF
        (Set expired (Call read_upgraded outer_w))
        (If (IsOk expired) (Ret 2))
        (If (!= (EqS (ResultError expired) "weak reference expired") 1) (Ret 3))
        (Drop outer_w)

        ; Acyclic parent->child (Shared) and child->parent (Weak) graph
        (Set root_box (Shared (M "n" 1)))
        (Set root_weak (Weak root_box))
        (Set child_box (Shared (M "parent" root_weak "id" 2)))
        (Drop root_weak)
        (Set c_inner (SharedGet child_box))
        (Set up (UnwrapOr (Call read_upgraded (MGet c_inner "parent")) -1))
        (If (!= up 1) (Ret 4))
        (Drop root_box)
        (Set up_after (Call read_upgraded (MGet c_inner "parent")))
        (If (IsOk up_after) (Ret 5))
        (Drop child_box)
        (Ret 0)
    "#;
    let program = parse(source).expect("parse M2.2 Shared/Weak program");
    let _ = fs::create_dir_all("target");
    let exe_path = Path::new("target/test_m2_shared_weak.exe");
    if cfg!(windows) {
        Compiler::compile_to_binary(&program, exe_path).expect("compile Shared/Weak binary");
    } else {
        let c = Compiler::emit_native_c(&program).expect("emit C for Shared/Weak");
        let c_path = Path::new("target/test_m2_shared_weak.c");
        fs::write(c_path, c).expect("write C");
        let build_out = Command::new("gcc")
            .args([
                "-std=c11",
                "-Wall",
                "-Wextra",
                "-Werror",
                "-Wno-unused-function",
                "-Wno-unused-parameter",
                "-O1",
                "-g",
                "-fsanitize=address,undefined",
            ])
            .arg(c_path)
            .arg("-o")
            .arg(exe_path)
            .args(["-lpthread", "-ldl"])
            .output()
            .expect("compile Shared/Weak C");
        let _ = fs::remove_file(c_path);
        assert!(
            build_out.status.success(),
            "C11 build failed:\n{}",
            String::from_utf8_lossy(&build_out.stderr)
        );
    }
    let run_out = Command::new(exe_path)
        .env("UBSAN_OPTIONS", "halt_on_error=1")
        .output()
        .expect("run Shared/Weak binary");
    let _ = fs::remove_file(exe_path);
    assert_eq!(
        run_out.status.code(),
        Some(0),
        "runtime failed:\n{}",
        String::from_utf8_lossy(&run_out.stderr)
    );
}

#[test]
fn test_shared_weak_negative_cases() {
    let unused_upgrade = parse(
        r#"
        (Set s (Shared "ok"))
        (Set w (Weak s))
        (Upgrade w)
        (Ret 0)
    "#,
    )
    .unwrap();
    assert!(Compiler::emit_native_c(&unused_upgrade).is_err());

    let bad_arg_type = parse(r#"(Set x (Share 42)) (Ret 0)"#).unwrap();
    assert!(Compiler::emit_native_c(&bad_arg_type).is_err());

    let shared_struct = parse(
        r#"
        (Struct Pair (a Int) (b Int))
        (Set p (New Pair 1 2))
        (Set s (Shared p))
        (Ret 0)
    "#,
    )
    .unwrap();
    assert!(Compiler::emit_native_c(&shared_struct).is_err());
}
