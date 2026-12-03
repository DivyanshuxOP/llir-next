use llir_syntax::parser::parse;
use llirc::codegen::{Capabilities, Compiler};
use std::collections::HashSet;
use std::fs;
use std::process::Command;

fn is_valid_uuid_v4(s: &str) -> bool {
    let bytes = s.as_bytes();
    if bytes.len() != 36 {
        return false;
    }
    for (i, &b) in bytes.iter().enumerate() {
        if i == 8 || i == 13 || i == 18 || i == 23 {
            if b != b'-' {
                return false;
            }
        } else if !(b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) {
            return false;
        }
    }
    // RFC 4122 version 4 and variant 10xx
    if bytes[14] != b'4' {
        return false;
    }
    matches!(bytes[19], b'8' | b'9' | b'a' | b'b')
}

#[test]
fn test_uuid_arity_and_cap_none_compat() {
    let bad = parse(r#"(Set u (UUID "extra"))"#).unwrap();
    let err = Compiler::emit_native_c(&bad).unwrap_err();
    let msg = format!("{}", err);
    assert!(
        msg.contains("UUID takes no arguments"),
        "Unexpected arity error: {}",
        msg
    );

    let ok = parse(r#"(Set u (UUID))"#).unwrap();
    let c_code = Compiler::emit_native_c_with_caps(&ok, None, Capabilities::none())
        .expect("UUID should compile under --cap=none");
    assert!(c_code.contains("llir_uuid_v4()"));
}

#[test]
fn test_uuid_v4_format_bits_and_repeat_uniqueness() {
    let src = r#"
        (Set pair (Cat (UUID) "\n" (UUID) "\n"))
        (P pair)
        (For i 0 64
            (P (Cat (UUID) "\n")))
    "#;
    let prog = parse(src).unwrap();
    let exe_path = std::env::temp_dir().join(if cfg!(windows) {
        format!("llir_uuid_bin_{}.exe", std::process::id())
    } else {
        format!("llir_uuid_bin_{}", std::process::id())
    });
    Compiler::compile_to_binary(&prog, &exe_path).expect("compile UUID test binary");

    let out = Command::new(&exe_path).output().expect("run UUID binary");
    let _ = fs::remove_file(&exe_path);
    assert!(
        out.status.success(),
        "UUID binary failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    let stdout = String::from_utf8_lossy(&out.stdout);
    let uuids: Vec<&str> = stdout.lines().filter(|l| !l.is_empty()).collect();
    assert_eq!(
        uuids.len(),
        66,
        "Expected 66 UUIDs, got {}: {:?}",
        uuids.len(),
        uuids
    );

    let mut seen = HashSet::new();
    for u in uuids {
        assert!(is_valid_uuid_v4(u), "Invalid RFC 4122 UUID v4: {:?}", u);
        assert!(
            seen.insert(u.to_string()),
            "Duplicate UUID generated: {:?}",
            u
        );
    }
}

#[test]
fn test_uuid_standalone_asan_and_csprng_failure_fails_closed() {
    let src = r#"
        (Set bad (TParse "not-a-date"))
        (Set u (UUID))
        (Set e (Err))
        (If (<= bad 0) (P (Cat "U:" u "|E:" e)) (P "unexpected"))
    "#;
    let prog = parse(src).unwrap();
    let c_code = Compiler::emit_native_c(&prog).expect("emit standalone C for UUID");

    let tmp_dir = std::env::temp_dir();
    let pid = std::process::id();
    let c_path = tmp_dir.join(format!("llir_uuid_fail_{}.c", pid));
    fs::write(&c_path, &c_code).unwrap();

    let compiler = if cfg!(windows) { "clang" } else { "gcc" };

    // 1. Normal standalone ASan+UBSan run -> valid UUID, clears stale prior error
    let exe_ok = tmp_dir.join(if cfg!(windows) {
        format!("llir_uuid_ok_{}.exe", pid)
    } else {
        format!("llir_uuid_ok_{}", pid)
    });
    let mut cmd_ok = Command::new(compiler);
    cmd_ok.args([
        "-std=c11",
        "-Wall",
        "-Wextra",
        "-Wno-unused-function",
        "-Werror",
        "-O1",
        "-g",
        "-fsanitize=address,undefined",
        c_path.to_str().unwrap(),
        "-o",
        exe_ok.to_str().unwrap(),
    ]);
    if cfg!(windows) {
        cmd_ok.args(["-lws2_32", "-luser32", "-lgdi32"]);
    } else {
        cmd_ok.args(["-lpthread", "-ldl"]);
    }
    let build_ok = cmd_ok.output().expect("build normal UUID ASan harness");
    assert!(
        build_ok.status.success(),
        "Normal UUID build failed:\n{}",
        String::from_utf8_lossy(&build_ok.stderr)
    );
    let run_ok = Command::new(&exe_ok)
        .output()
        .expect("run normal UUID ASan harness");
    let _ = fs::remove_file(&exe_ok);
    assert!(
        run_ok.status.success(),
        "Normal UUID run failed: {}",
        String::from_utf8_lossy(&run_ok.stderr)
    );
    let out_ok = String::from_utf8_lossy(&run_ok.stdout);
    let rest = out_ok.strip_prefix("U:").expect("expected U: prefix");
    let (uuid_str, err_str) = rest.split_once("|E:").expect("expected |E: separator");
    assert!(
        is_valid_uuid_v4(uuid_str),
        "Expected valid UUID v4, got {:?}",
        uuid_str
    );
    assert_eq!(
        err_str, "",
        "Expected empty error on success, got {:?}",
        err_str
    );

    // 2. Injected CSPRNG failure (-DLLIR_TEST_FAIL_CSPRNG) -> fails closed with empty UUID and error set
    let exe_fail = tmp_dir.join(if cfg!(windows) {
        format!("llir_uuid_rng_fail_{}.exe", pid)
    } else {
        format!("llir_uuid_rng_fail_{}", pid)
    });
    let mut cmd_fail = Command::new(compiler);
    cmd_fail.args([
        "-std=c11",
        "-Wall",
        "-Wextra",
        "-Wno-unused-function",
        "-Werror",
        "-O1",
        "-g",
        "-fsanitize=address,undefined",
        "-DLLIR_TEST_FAIL_CSPRNG",
        c_path.to_str().unwrap(),
        "-o",
        exe_fail.to_str().unwrap(),
    ]);
    if cfg!(windows) {
        cmd_fail.args(["-lws2_32", "-luser32", "-lgdi32"]);
    } else {
        cmd_fail.args(["-lpthread", "-ldl"]);
    }
    let build_fail = cmd_fail.output().expect("build RNG-fail UUID ASan harness");
    let _ = fs::remove_file(&c_path);
    assert!(
        build_fail.status.success(),
        "RNG-fail UUID build failed:\n{}",
        String::from_utf8_lossy(&build_fail.stderr)
    );
    let run_fail = Command::new(&exe_fail)
        .output()
        .expect("run RNG-fail UUID harness");
    let _ = fs::remove_file(&exe_fail);
    assert!(
        run_fail.status.success(),
        "RNG-fail UUID ASan failed: {}",
        String::from_utf8_lossy(&run_fail.stderr)
    );
    let out_fail = String::from_utf8_lossy(&run_fail.stdout);
    assert_eq!(
        out_fail, "U:|E:OS cryptographic random generator unavailable",
        "Expected fail-closed empty UUID + CSPRNG error, got {:?}",
        out_fail
    );
}
