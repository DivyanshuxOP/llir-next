use llir_syntax::parser::{parse, parse_with_imports};
use llirc::codegen::Compiler;
use std::fs;
use std::path::Path;
use std::process::Command;

#[test]
fn test_m3_mutex_bounded_channel_and_wait_tasks_asan() {
    let source = r#"
        (Import "std/sync.llir")
        (Import "std/channel.llir")
        (Import "std/task.llir")

        (Set mu (Call sync_mutex_new))
        (Set ch_res (Call chan_new 2))
        (If (Not (IsOk ch_res)) (Ret 1))
        (Set ch (ResultValue ch_res))
        (Set shared_sum 0)

        (T
            (Call sync_lock mu)
            (Set shared_sum (+ shared_sum 5))
            (Call sync_unlock mu)
            (Set s1 (Call chan_send ch 10))
            (If (Not (IsOk s1)) (Ret))
            (Set s2 (Call chan_send ch "msg-2"))
            (If (Not (IsOk s2)) (Ret))
            (Set s3 (Call chan_send ch (M "k" 30)))
            (If (Not (IsOk s3)) (Ret))
            (Call chan_close ch))

        (Set r1 (Call chan_recv ch))
        (If (Not (IsOk r1)) (Ret 2))
        (If (!= (Int (ResultValue r1)) 10) (Ret 3))

        (Set r2 (Call chan_recv ch))
        (If (Not (IsOk r2)) (Ret 4))
        (If (Not (EqS (Str (ResultValue r2)) "msg-2")) (Ret 5))

        (Set r3 (Call chan_recv ch))
        (If (Not (IsOk r3)) (Ret 6))
        (If (!= (Int (MGet (ResultValue r3) "k")) 30) (Ret 7))

        (Set r4 (Call chan_recv ch))
        (If (IsOk r4) (Ret 8))
        (If (Not (EqS (ResultError r4) "channel closed")) (Ret 9))

        (Set s_closed (Call chan_send ch 99))
        (If (IsOk s_closed) (Ret 10))

        (Call task_wait_all)
        (Call sync_lock mu)
        (If (!= shared_sum 5)
            (Do
                (Call sync_unlock mu)
                (Ret 11)))
        (Call sync_unlock mu)

        (Set zero_cap (Call chan_new 0))
        (If (IsOk zero_cap) (Ret 12))

        (Call chan_drop ch)
        (Call sync_mutex_drop mu)
        (Ret 0)
    "#;
    let (program, _) =
        parse_with_imports(source, Some(Path::new("."))).expect("parse M3.2 concurrency program");
    let _ = fs::create_dir_all("target");
    let exe_path = Path::new("target/test_m3_sync_chan.exe");
    if cfg!(windows) {
        Compiler::compile_to_binary(&program, exe_path).expect("compile M3.2 binary");
    } else {
        let c = Compiler::emit_native_c(&program).expect("emit C for M3.2");
        let c_path = Path::new("target/test_m3_sync_chan.c");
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
            .expect("compile M3.2 C");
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
        .expect("run M3.2 binary");
    let _ = fs::remove_file(exe_path);
    assert_eq!(
        run_out.status.code(),
        Some(0),
        "runtime failed:\n{}",
        String::from_utf8_lossy(&run_out.stderr)
    );
}

#[test]
fn test_m3_sync_channel_negative_cases() {
    let unused_send = parse(
        r#"
        (Set ch (ChanNew 2))
        (ChanSend ch 1)
        (Ret 0)
    "#,
    )
    .unwrap();
    assert!(Compiler::emit_native_c(&unused_send).is_err());

    let unused_recv = parse(
        r#"
        (Set ch (ChanNew 2))
        (ChanRecv ch)
        (Ret 0)
    "#,
    )
    .unwrap();
    assert!(Compiler::emit_native_c(&unused_recv).is_err());

    let bad_cap = parse(r#"(Set ch (ChanNew "bad")) (Ret 0)"#).unwrap();
    assert!(Compiler::emit_native_c(&bad_cap).is_err());

    let send_struct = parse(
        r#"
        (Struct Pair (a Int) (b Int))
        (Set ch (ChanNew 2))
        (Set p (New Pair 1 2))
        (Set r (ChanSend ch p))
        (Ret 0)
    "#,
    )
    .unwrap();
    assert!(Compiler::emit_native_c(&send_struct).is_err());
}
