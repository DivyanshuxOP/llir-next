use llir_syntax::parser::parse;
use llirc::codegen::Compiler;
use std::fs;
use std::path::Path;
use std::process::Command;

#[test]
fn test_result_constructors_accessors_and_try_branches() {
    let source = r#"
        (Set count 0)
        (Fn next () -> Int
            (Set count (+ count 1))
            (Ret count))
        (Fn wrapped ((value Int)) -> Result
            (Ret (Ok (+ value 1))))
        (Fn captured () -> Result
            (Try (Call next)
                (Ok value (Ret (Ok value)))
                (Err message (Ret (Fail message)))))
        (Fn stale_try () -> Result
            (Set ignored (TParse "not-a-date"))
            (Try (Call next)
                (Ok value (Ret (Ok value)))
                (Err message (Ret (Fail message)))))
        (Fn stale_capture () -> Result
            (Set ignored (TParse "not-a-date"))
            (Ret (Result (Call next))))
        (Fn failed () -> Result
            (Try (TParse "not-a-date")
                (Ok value (Ret (Ok value)))
                (Err message (Ret (Fail message)))))

        (Set ok (Call wrapped 8))
        (If (!= (IsOk ok) 1) (Ret 1))
        (If (!= (ResultValue ok) 9) (Ret 2))
        (If (!= (Len (ResultError ok)) 0) (Ret 7))
        (Set captured_result (Call captured))
        (If (!= (ResultValue captured_result) 1) (Ret 3))
        (If (!= count 1) (Ret 4))
        (Set stale_result (Call stale_try))
        (If (Not (IsOk stale_result)) (Ret 8))
        (If (!= (ResultValue stale_result) 2) (Ret 9))
        (Set stale_capture_result (Call stale_capture))
        (If (Not (IsOk stale_capture_result)) (Ret 10))
        (If (!= (ResultValue stale_capture_result) 3) (Ret 11))
        (If (!= count 3) (Ret 12))
        (Set failed_result (Call failed))
        (If (IsOk failed_result) (Ret 5))
        (If (== (Len (ResultError failed_result)) 0) (Ret 6))
        (Ret 0)
    "#;
    let program = parse(source).expect("parse Result program");
    let exe = Path::new("target/test_v10_result.exe");
    Compiler::compile_to_binary(&program, exe).expect("compile Result program");
    let output = Command::new(exe).output().expect("run Result program");
    let _ = fs::remove_file(exe);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn test_result_request_payload_promotion_and_immutability() {
    let program = parse(r#"(P "ok")"#).unwrap();
    let mut c = Compiler::emit_native_c(&program).expect("emit standalone C");
    let harness = r#"
static void llir_test_result_promotion(void) {
    LlirDynMap* holder = llir_dynmap_new();
    llir_req_arena_enter();
    LlirVal value = llir_result_ok(llir_val_str(llir_strdup("request-payload")));
    LlirVal failed = llir_result_fail("request-error");
    if (!llir_dynmap_set(holder, "ok", value) || !llir_dynmap_set(holder, "failed", failed)) exit(21);
    llir_req_arena_leave();

    LlirVal promoted = llir_dynmap_get(holder, "ok");
    LlirVal promoted_fail = llir_dynmap_get(holder, "failed");
    if (!llir_result_is_valid(promoted) || !llir_result_is_ok(promoted) ||
        strcmp(llir_val_to_str(llir_result_value(promoted)), "request-payload") != 0) exit(22);
    if (!llir_result_is_valid(promoted_fail) || llir_result_is_ok(promoted_fail) ||
        strcmp(llir_result_error(promoted_fail), "request-error") != 0) exit(23);
    if (llir_dynmap_set(promoted.m, "value", llir_val_int(7)) ||
        llir_dynmap_del(promoted.m, "ok")) exit(24);
    LlirDynMap* lookalike = llir_dynmap_new();
    if (!llir_dynmap_set(lookalike, "ok", llir_val_int(1)) ||
        !llir_dynmap_set(lookalike, "value", llir_val_int(7)) ||
        llir_result_is_valid(llir_val_map(lookalike))) exit(25);
    llir_cleanup();
}
"#;
    let marker = "int main(int argc, char** argv) {\n";
    let pos = c.find(marker).expect("standalone main marker");
    c.insert_str(pos, harness);
    let main_pos = c.find(marker).unwrap() + marker.len();
    c.insert_str(main_pos, "    llir_test_result_promotion();\n");

    let _ = fs::create_dir_all("target");
    let c_path = Path::new("target/test_v10_result_promotion.c");
    let exe = if cfg!(windows) {
        Path::new("target/test_v10_result_promotion.exe")
    } else {
        Path::new("target/test_v10_result_promotion")
    };
    fs::write(c_path, c).unwrap();
    let cc = if cfg!(windows) { "clang" } else { "gcc" };
    let mut cmd = Command::new(cc);
    cmd.args([
        "-std=c11",
        "-Wall",
        "-Wextra",
        "-Werror",
        "-Wno-unused-function",
        "-O1",
        "-g",
        "-fsanitize=address,undefined",
        c_path.to_str().unwrap(),
        "-o",
        exe.to_str().unwrap(),
    ]);
    if cfg!(windows) {
        cmd.args(["-lws2_32", "-luser32", "-lgdi32"]);
    } else {
        cmd.args(["-lpthread", "-ldl"]);
    }
    let build = cmd.output().expect("compile Result promotion harness");
    assert!(
        build.status.success(),
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );
    let output = Command::new(exe)
        .output()
        .expect("run Result promotion harness");
    let _ = fs::remove_file(c_path);
    let _ = fs::remove_file(exe);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn test_try_requires_result_function_and_well_formed_arms() {
    let bad_return = parse(
        r#"
        (Fn bad () -> Int
            (Try 1 (Ok value (Ret value)) (Err message (Ret 0))))
        (Ret 0)
    "#,
    )
    .unwrap();
    assert!(Compiler::emit_native_c(&bad_return).is_err());

    let bad_arms = parse(
        r#"
        (Fn bad () -> Result (Try 1 (Ok value (Ret (Ok value))) (Else message)))
        (Ret 0)
    "#,
    )
    .unwrap();
    assert!(Compiler::emit_native_c(&bad_arms).is_err());

    let mutable_result = parse(
        r#"
        (Fn make () -> Result (Ret (Ok 1)))
        (Set result (Call make))
        (MSet result "ok" 0)
        (Ret 0)
    "#,
    )
    .unwrap();
    assert!(Compiler::emit_native_c(&mutable_result).is_err());
}

#[test]
fn test_try_propagation_unwrap_or_and_loop_arena_cleanup_asan() {
    let source = r#"
        (Fn parse_pos ((x Int)) -> Result
            (If (<= x 0) (Ret (Fail "must be positive")))
            (Ret (Ok (* x 10))))

        (Fn check_unit ((x Int)) -> Result
            (If (< x 0) (Ret (Fail "negative")))
            (Ret (Ok 1)))

        (Fn pipeline ((a Int) (b Int)) -> Result
            (Try (Call check_unit a))
            (Set x (Try (Call parse_pos a)))
            (Set y (Try (Call parse_pos b)))
            (Ret (Ok (+ (Int x) (Int y)))))

        (Fn loop_early_try ((limit Int)) -> Result
            (For i 1 limit
                (Set step (Try (Call parse_pos (- 2 i))))
                (If (== step 999) (Ret (Ok 0))))
            (Ret (Ok 1)))

        (Fn forward ((x Int)) -> Result
            (Ret (Try (Call parse_pos x))))

        (Set ok_sum (UnwrapOr (Call pipeline 2 3) -1))
        (If (!= ok_sum 50) (Ret 1))

        (Set fail_fallback (UnwrapOr (Call pipeline 2 0) 77))
        (If (!= fail_fallback 77) (Ret 2))

        (Set loop_fail (Call loop_early_try 5))
        (If (IsOk loop_fail) (Ret 3))
        (If (!= (EqS (ResultError loop_fail) "must be positive") 1) (Ret 4))

        (Set fwd_ok (UnwrapOr (Call forward 4) 0))
        (If (!= fwd_ok 40) (Ret 5))

        (Set fwd_err (Call forward -1))
        (If (IsOk fwd_err) (Ret 6))

        (Set s_ok (UnwrapOr (Ok "hello") "fallback"))
        (If (!= (EqS s_ok "hello") 1) (Ret 7))

        (Set s_fail (UnwrapOr (Fail "nope") "fallback"))
        (If (!= (EqS s_fail "fallback") 1) (Ret 8))

        (Ret 0)
    "#;
    let program = parse(source).expect("parse Try/UnwrapOr program");
    let _ = fs::create_dir_all("target");
    let exe_path = Path::new("target/test_m2_try_unwrap_or.exe");
    if cfg!(windows) {
        Compiler::compile_to_binary(&program, exe_path).expect("compile Try/UnwrapOr binary");
    } else {
        let c = Compiler::emit_native_c(&program).expect("emit C for Try/UnwrapOr");
        let c_path = Path::new("target/test_m2_try_unwrap_or.c");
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
            .expect("compile Try/UnwrapOr C");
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
        .expect("run Try/UnwrapOr binary");
    let _ = fs::remove_file(exe_path);
    assert_eq!(
        run_out.status.code(),
        Some(0),
        "runtime failed:\n{}",
        String::from_utf8_lossy(&run_out.stderr)
    );
}

#[test]
fn test_unused_result_is_rejected() {
    for bad in [
        "(Fn make () -> Result (Ret (Ok 1)))\n(Call make)\n(Ret 0)",
        "(Ok 1)\n(Ret 0)",
        "(Fail \"err\")\n(Ret 0)",
        "(Result 1)\n(Ret 0)",
        "(UnwrapOr (Ok 1) 0)\n(Ret 0)",
    ] {
        let program = parse(bad).expect("parse unused-Result fixture");
        let err = Compiler::emit_native_c(&program)
            .expect_err("unused Result must be rejected at compile time");
        assert!(
            err.to_string().contains("Unused Result"),
            "unexpected error for {bad:?}: {err}"
        );
    }
}

#[test]
fn test_try_expr_and_unwrap_or_negative_cases() {
    let try_outside_result = parse(
        r#"
        (Fn make () -> Result (Ret (Ok 1)))
        (Fn bad () -> Int
            (Set x (Try (Call make)))
            (Ret x))
        (Ret 0)
    "#,
    )
    .unwrap();
    assert!(Compiler::emit_native_c(&try_outside_result).is_err());

    let unwrap_non_result = parse(r#"(Set x (UnwrapOr 42 0)) (Ret 0)"#).unwrap();
    assert!(Compiler::emit_native_c(&unwrap_non_result).is_err());

    let try_nested_expr = parse(
        r#"
        (Fn make () -> Result (Ret (Ok 1)))
        (Fn bad () -> Result
            (Set x (+ (Try (Call make)) 2))
            (Ret (Ok x)))
        (Ret 0)
    "#,
    )
    .unwrap();
    assert!(Compiler::emit_native_c(&try_nested_expr).is_err());
}
