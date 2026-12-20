use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

fn llirc_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_llirc"))
}

fn temp_dir(prefix: &str) -> PathBuf {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("{}_{}_{}", prefix, std::process::id(), stamp));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn compile_with_fault_injection(dir: &Path, src: &str, exe_name: &str) -> PathBuf {
    let llir_path = dir.join("fault_probe.llir");
    let c_path = dir.join("fault_probe.c");
    let exe_path = dir.join(exe_name);
    fs::write(&llir_path, src).unwrap();

    let emit = Command::new(llirc_bin())
        .arg("-c")
        .arg("--cap=fs")
        .arg(&llir_path)
        .arg("-o")
        .arg(&c_path)
        .output()
        .unwrap();
    assert!(
        emit.status.success(),
        "emit C failed: {}",
        String::from_utf8_lossy(&emit.stderr)
    );

    let compiler = if cfg!(windows) { "clang" } else { "cc" };
    let mut cmd = Command::new(compiler);
    cmd.arg("-O2")
        .arg("-std=c11")
        .arg("-DLLIR_STORAGE_FAULT_INJECTION")
        .arg(&c_path)
        .arg("-o")
        .arg(&exe_path);
    if cfg!(windows) {
        cmd.args(["-lws2_32", "-lgdi32", "-luser32"]);
    }
    let cc = cmd.output().unwrap();
    assert!(
        cc.status.success(),
        "C compile failed: {}",
        String::from_utf8_lossy(&cc.stderr)
    );
    exe_path
}

#[test]
fn test_atomic_file_write_preserves_existing_on_storage_faults() {
    let dir = temp_dir("llir_qa05_fault");
    let target = dir.join("state.txt");
    let original = "ORIGINAL_DURABLE_STATE_v1";
    fs::write(&target, original).unwrap();

    let src = r#"(ErrClr)
(FW "state.txt" "NEW_PARTIAL_OR_BAD_STATE_v2")
(P (Err))
"#;
    let exe_name = if cfg!(windows) {
        "fault_probe.exe"
    } else {
        "fault_probe"
    };
    let exe = compile_with_fault_injection(&dir, src, exe_name);

    for (fault, expected_substr) in [
        ("enospc", "ENOSPC"),
        ("short_write", "short write"),
        ("flush_fail", "flush failure"),
        ("rename_fail", "interrupted rename"),
    ] {
        let out = Command::new(&exe)
            .env("LLIR_FS_ROOT", &dir)
            .env("LLIR_FS_TEST_FAULT", fault)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "probe failed for fault {}: {}",
            fault,
            String::from_utf8_lossy(&out.stderr)
        );
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(
            stdout.contains(expected_substr),
            "expected '{}' in error output for fault '{}', got: '{}'",
            expected_substr,
            fault,
            stdout.trim()
        );
        let actual = fs::read_to_string(&target).unwrap();
        assert_eq!(
            actual, original,
            "existing file corrupted under fault '{}'",
            fault
        );
        // Ensure no leftover temp files remain
        let leftover: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().to_string())
            .filter(|name| name.contains(".llir.") && name.ends_with(".tmp"))
            .collect();
        assert!(
            leftover.is_empty(),
            "leftover temp files after fault '{}': {:?}",
            fault,
            leftover
        );
    }

    // Finally, verify normal write succeeds atomically
    let ok_out = Command::new(&exe)
        .env("LLIR_FS_ROOT", &dir)
        .env_remove("LLIR_FS_TEST_FAULT")
        .output()
        .unwrap();
    assert!(ok_out.status.success());
    let ok_err = String::from_utf8_lossy(&ok_out.stdout).trim().to_string();
    assert_eq!(ok_err, "", "expected empty error on normal write");
    assert_eq!(
        fs::read_to_string(&target).unwrap(),
        "NEW_PARTIAL_OR_BAD_STATE_v2"
    );

    let _ = fs::remove_dir_all(&dir);
}
