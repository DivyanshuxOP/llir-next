use std::fs;
use std::path::PathBuf;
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

#[test]
fn test_gpu02_cpu_fallback_and_capability_gate() {
    let dir = temp_dir("llir_gpu02");
    let src = r#"(Set avail (GPUAvailable))
(Set info (GPUInfo))
(Set a (V))
(Push a 1.0)
(Push a 2.0)
(Push a 3.0)
(Set b (V))
(Push b 4.0)
(Push b 5.0)
(Push b 6.0)
(Set sum (GPUAdd a b))
(Set dot (GPUDot a b))
(Set has_backend (== (>= (Idx info "backend") 0) 1))
(P (Cat (Str avail) ":" (Str has_backend) ":" (Str (VLen sum)) ":" (Str (Int (VGet sum 0))) ":" (Str (Int (VGet sum 2))) ":" (Str (Int dot))))
"#;
    let path = dir.join("gpu02.llir");
    fs::write(&path, src).unwrap();

    // 1. Denied without --cap=gpu
    let denied = Command::new(llirc_bin())
        .arg("run")
        .arg("--cap=none")
        .arg(&path)
        .output()
        .unwrap();
    assert!(
        !denied.status.success(),
        "expected --cap=none to deny GPU opcodes"
    );
    assert!(
        String::from_utf8_lossy(&denied.stderr).contains("gpu"),
        "expected gpu capability error, got: {}",
        String::from_utf8_lossy(&denied.stderr)
    );

    // 2. Runs cleanly with --cap=gpu on OpenCL or CPU fallback
    let ok = Command::new(llirc_bin())
        .arg("run")
        .arg("--cap=gpu")
        .arg(&path)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&ok.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&ok.stderr).trim().to_string();
    assert!(
        ok.status.success(),
        "gpu02 failed.\nstdout: {stdout}\nstderr: {stderr}"
    );
    // Format: <avail>:1:3:5:9:32  (avail is 0 on CPU-only or 1 with OpenCL)
    assert!(
        stdout == "0:1:3:5:9:32" || stdout == "1:1:3:5:9:32",
        "unexpected gpu02 output: {stdout}"
    );

    let _ = fs::remove_dir_all(&dir);
}
