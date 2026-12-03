use llir_syntax::parser::parse;
use llirc::codegen::Compiler;
use std::fs;
use std::path::Path;
use std::process::Command;

#[test]
fn test_struct_constructor_fields_alias_and_typed_function() {
    let source = r#"
        (Struct Point ((x Int) (y Str)))
        (Fn move_x ((point Point) (delta Int)) -> Point
            (FieldSet point x (+ (Field point x) delta))
            (Ret point))

        (Set point (New Point 4 "origin"))
        (Set alias point)
        (FieldSet alias y "shared")
        (If (Not (EqS (Field point y) "shared")) (Ret 1))
        (Set moved (Call move_x point 3))
        (If (!= (Field moved x) 7) (Ret 2))
        (If (!= (Field point x) 7) (Ret 3))
        (If (Not (EqS (Field alias y) "shared")) (Ret 4))
        (Ret 0)
    "#;
    let program = parse(source).expect("parse Struct program");
    let exe = Path::new("target/test_v10_struct.exe");
    Compiler::compile_to_binary(&program, exe).expect("compile Struct program");
    let output = Command::new(exe).output().expect("run Struct program");
    let _ = fs::remove_file(exe);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn test_struct_constructor_and_field_type_errors_are_rejected() {
    let invalid_programs = [
        r#"(Struct Point ((x Int) (y Str))) (Set p (New Point 1)) (Ret 0)"#,
        r#"(Struct Point ((x Int) (y Str))) (Set p (New Point "wrong" "y")) (Ret 0)"#,
        r#"(Struct Point ((x Int) (y Str))) (Set p (New Missing 1 "y")) (Ret 0)"#,
        r#"(Struct Point ((x Int) (y Str))) (Set p (New Point 1 "y")) (Field p z) (Ret 0)"#,
        r#"(Struct Point ((x Int) (y Str))) (Set p (New Point 1 "y")) (FieldSet p z 2) (Ret 0)"#,
        r#"(Struct Point ((x Int) (y Str))) (Set p (New Point 1 "y")) (FieldSet p x "wrong") (Ret 0)"#,
        r#"(Struct Point ((x Int) (y Str))) (Fn use ((p Point)) -> Point (Ret p)) (Call use 1) (Ret 0)"#,
        r#"(Struct Point ((x Int) (y Str))) (Field 1 x) (Ret 0)"#,
        r#"(Struct Point ((x Int) (y Str))) (Set p (New Point 1 "y")) (JEnc p) (Ret 0)"#,
        r#"(Struct Point ((x Int) (y Str))) (Set p (New Point 1 "y")) (JEnc (V p)) (Ret 0)"#,
        r#"
            (Struct Point ((x Int)))
            (Set value (JDec "{}"))
            (Set value (New Point 1))
            (Ret 0)
        "#,
        r#"
            (Struct Point ((x Int)))
            (Fn leak () -> Dyn
                (Set point (New Point 1))
                (Ret point))
            (Call leak)
            (Ret 0)
        "#,
        r#"
            (Struct Point ((x Int)))
            (Fn sink ((value Dyn)) -> Int (Ret 0))
            (Set point (New Point 1))
            (Call sink point)
            (Ret 0)
        "#,
        r#"
            (Struct Point ((x Int)))
            (Set value (If 1 (New Point 1) (JDec "{}")))
            (Ret 0)
        "#,
        r#"
            (Struct Point ((x Int)))
            (Set holder (New Point 1))
            (Serve "127.0.0.1" 0
                (Route "GET" "/" (Set holder (New Point 2))))
            (Ret 0)
        "#,
        r#"
            (Struct Point ((x Int)))
            (Fn start () -> Int (T (P 1)) (Ret 0))
            (Call start)
            (Ret 0)
        "#,
        r#"
            (Struct Point ((x Int)))
            (Fn start () -> Int
                (Serve 0 (Route "GET" "/" (Ret 0)))
                (Ret 0))
            (Call start)
            (Ret 0)
        "#,
        r#"
            (Struct Point ((x Int)))
            (Set holder (New Point 1))
            (While 1 (T (P 1)))
            (Ret 0)
        "#,
        r#"
            (Struct Point ((x Int)))
            (For i 0 2 (Serve 0 (Route "GET" "/" (Ret 0))))
            (Ret 0)
        "#,
        r#"
            (Struct Point ((x Int)))
            (Loop (T (P 1)))
            (Ret 0)
        "#,
        r#"
            (Win "worker callback" 160 100
                (UIButton "start" 8 8 80 24 (T (P 1))))
            (Ret 0)
        "#,
        r#"
            (Struct Point ((x Int)))
            (Fn shadow ((shared Point)) -> Int (Ret 0))
            (Set shared (New Point 1))
            (Serve 0 (Route "GET" "/" (Ret 0)))
            (Ret 0)
        "#,
        r#"
            (Struct Point ((x Int)))
            (Fn get_result () -> Result (Ret (Fail "failure")))
            (Fn try_shared () -> Result
                (Try (Call get_result)
                    (Ok shared (Ret (Fail "ok")))
                    (Err message (Ret (Fail message)))))
            (Set shared (New Point 1))
            (Serve 0 (Route "GET" "/" (Ret 0)))
            (Ret 0)
        "#,
        r#"
            (Struct Point ((x Int)))
            (Set holder (New Point 1))
            (T (Set worker_value 1))
            (Set holder (New Point 2))
            (Serve "127.0.0.1" 0
                (Route "GET" "/" (Ret 0)))
            (Ret 0)
        "#,
        r#"
            (Struct Point ((x Int)))
            (Set holder (New Point 1))
            (T (Set worker_value 1))
            (FieldSet holder x 2)
            (Serve "127.0.0.1" 0
                (Route "GET" "/" (Ret 0)))
            (Ret 0)
        "#,
        r#"
            (Struct Point ((x Int)))
            (Set holder (New Point 1))
            (Serve "127.0.0.1" 0
                (Route "GET" "/" (FieldSet holder x 2)))
            (Ret 0)
        "#,
        r#"(Struct Point ((x Int) (y Str) (x Int))) (Ret 0)"#,
        r#"(Struct Point ((x Bool))) (Ret 0)"#,
    ];
    for source in invalid_programs {
        let program = parse(source).expect("invalid Struct example should parse");
        assert!(
            Compiler::emit_native_c(&program).is_err(),
            "expected Struct program to be rejected: {source}"
        );
    }
}

#[test]
fn test_worker_launch_and_shadowing_errors_are_specific() {
    let worker_cases = [
        (
            r#"(Fn start () -> Int (T (P 1)) (Ret 0)) (Call start) (Ret 0)"#,
            "Thread, Serve, and ServeTLS cannot be started",
        ),
        (
            r#"(Fn start () -> Int (Serve 0 (Route "GET" "/" (Ret 0))) (Ret 0)) (Call start) (Ret 0)"#,
            "Thread, Serve, and ServeTLS cannot be started",
        ),
        (
            r#"(While 1 (T (P 1))) (Ret 0)"#,
            "Thread, Serve, and ServeTLS cannot be started",
        ),
        (
            r#"(For i 0 2 (Serve 0 (Route "GET" "/" (Ret 0)))) (Ret 0)"#,
            "Thread, Serve, and ServeTLS cannot be started",
        ),
        (
            r#"(Loop (T (P 1))) (Ret 0)"#,
            "Thread, Serve, and ServeTLS cannot be started",
        ),
        (
            r#"(Each item (V 1 2) (T (P 1))) (Ret 0)"#,
            "Thread, Serve, and ServeTLS cannot be started",
        ),
        (
            r#"(Each item (V 1) (Serve 0 (Route "GET" "/" (Ret 0)))) (Ret 0)"#,
            "Thread, Serve, and ServeTLS cannot be started",
        ),
        (
            r#"(Win "worker callback" 160 100 (UIButton "start" 8 8 80 24 (T (P 1)))) (Ret 0)"#,
            "Thread, Serve, and ServeTLS cannot be started",
        ),
        (
            r#"(Struct Point ((x Int))) (Fn shadow ((shared Point)) -> Int (Ret 0)) (Set shared (New Point 1)) (Serve 0 (Route "GET" "/" (Ret 0))) (Ret 0)"#,
            "Fn parameter 'shared' cannot shadow a promoted global Struct",
        ),
        (
            r#"(Struct Point ((x Int))) (Fn get_result () -> Result (Ret (Fail "failure"))) (Fn try_shared () -> Result (Try (Call get_result) (Ok shared (Ret (Fail "ok"))) (Err message (Ret (Fail message))))) (Set shared (New Point 1)) (Serve 0 (Route "GET" "/" (Ret 0))) (Ret 0)"#,
            "Try binding 'shared' cannot shadow a promoted global Struct",
        ),
    ];
    for (source, expected_error) in worker_cases {
        let program = parse(source).expect("parse worker placement regression");
        let error = Compiler::emit_native_c(&program).unwrap_err().to_string();
        assert!(
            error.contains(expected_error),
            "expected '{expected_error}' in error, got: {error}"
        );
    }
}

#[test]
fn test_struct_values_cannot_escape_through_dyn() {
    let sources = [
        r#"
            (Struct Point ((x Int)))
            (Fn leak () -> Dyn
                (Set point (New Point 1))
                (Ret point))
            (Call leak)
            (Ret 0)
        "#,
        r#"
            (Struct Point ((x Int)))
            (Fn sink ((value Dyn)) -> Int (Ret 0))
            (Set point (New Point 1))
            (Call sink point)
            (Ret 0)
        "#,
        r#"
            (Struct Point ((x Int)))
            (Set value (If 1 (New Point 1) (JDec "{}")))
            (Ret 0)
        "#,
    ];
    for source in sources {
        let program = parse(source).expect("parse dynamic Struct escape regression");
        let error = Compiler::emit_native_c(&program).unwrap_err().to_string();
        assert!(
            error.contains("Typed Struct values cannot be boxed into Dyn"),
            "expected a typed Struct boxing error, got: {error}"
        );
    }
}

#[test]
fn test_struct_globals_freeze_before_concurrent_workers() {
    let program = parse(
        r#"
            (Struct Point ((x Int)))
            (Set shared (New Point 1))
            (T
                (Set local (New Point 3))
                (FieldSet local x 4))
            (Serve "127.0.0.1" 0
                (Route "GET" "/" (Ret 0)))
            (Ret 0)
        "#,
    )
    .expect("parse concurrent Struct program");
    let c = Compiler::emit_native_c(&program).expect("emit concurrent Struct C");
    let assign = c
        .find("llir_struct_global_assign(&llir_v_shared, llir_struct_new(")
        .expect("assign promoted Struct through lifetime-checked helper");
    assert!(c.contains(
        "static void llir_freeze_promoted_structs(void) {\n    llir_struct_freeze(llir_v_shared);"
    ));
    let freeze = c
        .find("llir_freeze_promoted_structs();")
        .expect("invoke the shadow-proof promoted Struct freeze helper");
    let spawn = c
        .find("llir_thread_spawn(llir_thread_1);")
        .expect("emit thread launch");
    assert!(
        assign < freeze && freeze < spawn,
        "assign global Struct before calling its shadow-proof freeze helper ahead of thread creation"
    );
}

#[test]
fn test_struct_request_payload_promotes_into_global_holder() {
    let program = parse(
        r#"
        (Struct Point ((x Int) (y Str)))
        (P "ok")
    "#,
    )
    .expect("parse Struct promotion program");
    let mut c = Compiler::emit_native_c(&program).expect("emit standalone Struct C");
    let harness = r#"
static int llir_test_mutate_struct_parameter(LlirDynMap* record) {
    return llir_struct_set(record, 1u, 0u, llir_val_int(29));
}

static void llir_test_struct_promotion(void) {
    LlirDynMap* holder = llir_dynmap_new();
    int field_tags[2] = { LLIR_VAL_INT, LLIR_VAL_STR };
    LlirVal fields[2];

    llir_req_arena_enter();
    fields[0] = llir_val_int(17);
    fields[1] = llir_val_str("request-string");
    char* request_string = fields[1].s;
    LlirDynMap* point = llir_struct_new(1u, 2u, fields, field_tags);
    if (!point || llir_struct_get(point, 1u, 1u).s != request_string) exit(49);
    if (!llir_dynmap_set(holder, "point", llir_val_map(point))) exit(31);
    llir_req_arena_leave();

    LlirVal promoted = llir_dynmap_get(holder, "point");
    if (promoted.tag != LLIR_VAL_MAP || !promoted.m) exit(32);
    LlirVal x = llir_struct_get(promoted.m, 1u, 0u);
    LlirVal y = llir_struct_get(promoted.m, 1u, 1u);
    if (x.tag != LLIR_VAL_INT || x.i != 17) exit(33);
    if (y.tag != LLIR_VAL_STR || !y.s || strcmp(y.s, "request-string") != 0) exit(34);
    if (!promoted.m->struct_field_owned || !promoted.m->struct_field_owned[1]) exit(37);
    char* stable_string = y.s;
    for (int i = 0; i < 256; i++) {
        if (!llir_struct_set(promoted.m, 1u, 1u, y)) exit(38);
        y = llir_struct_get(promoted.m, 1u, 1u);
        if (y.tag != LLIR_VAL_STR || !y.s || strcmp(y.s, "request-string") != 0) exit(39);
        if (y.s != stable_string) exit(48);
        if (!promoted.m->struct_field_owned[1]) exit(40);
    }
    llir_req_arena_enter();
    if (llir_struct_set(promoted.m, 1u, 0u, llir_val_int(99)) != 0) exit(43);
    if (strcmp(llir_err_get(), "cannot mutate a shared Struct during a request") != 0) exit(44);
    llir_err_clr();
    if (llir_struct_set(promoted.m, 1u, 1u, y) != 0) exit(55);
    if (strcmp(llir_err_get(), "cannot mutate a shared Struct during a request") != 0) exit(56);
    llir_err_clr();
    if (llir_struct_set(promoted.m, 1u, 1u, llir_val_str("request-replacement")) != 0) exit(45);
    if (strcmp(llir_err_get(), "cannot mutate a shared Struct during a request") != 0) exit(46);
    llir_err_clr();
    llir_req_arena_leave();
    y = llir_struct_get(promoted.m, 1u, 1u);
    if (!y.s || strcmp(y.s, "request-string") != 0 || !promoted.m->struct_field_owned[1]) exit(47);
    if (!llir_struct_set(promoted.m, 1u, 0u, llir_val_int(23))) exit(35);
    if (llir_struct_get(promoted.m, 1u, 0u).i != 23) exit(36);

    llir_req_arena_enter();
    fields[0] = llir_val_int(9);
    fields[1] = llir_val_str("json-request-string");
    LlirDynMap* nested_point = llir_struct_new(1u, 2u, fields, field_tags);
    LlirDynVec* nested = llir_dynvec_new();
    if (!nested_point || !nested || !llir_dynvec_push(nested, llir_val_map(nested_point))) exit(41);
    const char* json = llir_json_encode_val(llir_val_vec(nested));
    if (!json || json[0] != '\0' || strcmp(llir_err_get(), "typed Struct cannot be encoded as JSON") != 0) exit(42);
    llir_err_clr();
    llir_req_arena_leave();
    llir_struct_freeze(promoted.m);
    if (llir_test_mutate_struct_parameter(promoted.m) != 0) exit(50);
    if (strcmp(llir_err_get(), "cannot mutate a Struct after concurrent workers start") != 0) exit(51);
    llir_err_clr();
    if (llir_struct_get(promoted.m, 1u, 0u).i != 23) exit(52);
    LlirDynMap* original_record = promoted.m;
    if (llir_struct_global_assign(&promoted.m, NULL) != 0) exit(53);
    if (promoted.m != original_record || strcmp(llir_err_get(), "cannot replace a promoted Struct after concurrent workers start") != 0) exit(54);
    llir_err_clr();
    llir_cleanup();
}
"#;
    let marker = "int main(int argc, char** argv) {\n";
    let pos = c.find(marker).expect("standalone main marker");
    c.insert_str(pos, harness);
    let main_pos = c.find(marker).unwrap() + marker.len();
    c.insert_str(main_pos, "    llir_test_struct_promotion();\n");

    let _ = fs::create_dir_all("target");
    let c_path = Path::new("target/test_v10_struct_promotion.c");
    let exe = if cfg!(windows) {
        Path::new("target/test_v10_struct_promotion.exe")
    } else {
        Path::new("target/test_v10_struct_promotion")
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
    let build = cmd.output().expect("compile Struct promotion harness");
    assert!(
        build.status.success(),
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );
    let output = Command::new(exe)
        .output()
        .expect("run Struct promotion harness");
    let _ = fs::remove_file(c_path);
    let _ = fs::remove_file(exe);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn test_struct_field_string_is_copied_before_mutating_call() {
    let source = r#"
        (Struct Record ((name Str)))
        (Fn replace_name ((record Record) (borrowed Str)) -> Str
            (FieldSet record name "new")
            (Ret borrowed))
        (Set record (New Record "old"))
        (Set observed (Call replace_name record (Field record name)))
        (If (Not (EqS observed "old")) (Ret 1))
        (If (Not (EqS (Field record name) "new")) (Ret 2))
        (Ret 0)
    "#;
    let program = parse(source).expect("parse Struct borrowed-field regression");
    let c = Compiler::emit_native_c(&program).expect("emit Struct borrowed-field regression C");
    let c_path = Path::new("target/test_v10_struct_field_borrow.c");
    let exe = if cfg!(windows) {
        Path::new("target/test_v10_struct_field_borrow.exe")
    } else {
        Path::new("target/test_v10_struct_field_borrow")
    };
    fs::write(c_path, c).expect("write Struct borrowed-field regression C");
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
    let build = cmd
        .output()
        .expect("compile Struct borrowed-field regression");
    assert!(
        build.status.success(),
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );
    let output = Command::new(exe)
        .output()
        .expect("run Struct borrowed-field regression");
    let _ = fs::remove_file(c_path);
    let _ = fs::remove_file(exe);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn test_struct_field_self_assignment_reuses_stored_string() {
    let program = parse(
        r#"
            (Struct Record ((name Str)))
            (Set record (New Record "same"))
            (FieldSet record name (Field record name))
            (Ret 0)
        "#,
    )
    .expect("parse Struct self-assignment program");
    let c = Compiler::emit_native_c(&program).expect("emit Struct self-assignment C");
    assert!(
        c.contains("llir_struct_set(llir_v_record, 1, 0, llir_struct_get(llir_v_record, 1, 0));")
    );
}
