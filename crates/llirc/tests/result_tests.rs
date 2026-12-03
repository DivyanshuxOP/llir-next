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
