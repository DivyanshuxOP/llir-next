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

fn run_both_modes(_dir: &std::path::Path, file: &std::path::Path) -> (String, String) {
    let d = Command::new(llirc_bin())
        .arg("run")
        .arg("--cap=none")
        .arg(file)
        .output()
        .unwrap();
    let f = Command::new(llirc_bin())
        .arg("run")
        .arg("--fast")
        .arg("--cap=none")
        .arg(file)
        .output()
        .unwrap();
    assert!(
        d.status.success(),
        "default failed: {}",
        String::from_utf8_lossy(&d.stderr)
    );
    assert!(
        f.status.success(),
        "fast failed: {}",
        String::from_utf8_lossy(&f.stderr)
    );
    (
        String::from_utf8_lossy(&d.stdout).trim().to_string(),
        String::from_utf8_lossy(&f.stdout).trim().to_string(),
    )
}

#[test]
fn l1_contracts_byteat_strbuf_divzero_dual_syntax_and_fast_parity() {
    let dir = temp_dir("llir_l1");
    let src = r#"(Set b_empty (ByteAt "" 0))
(Set b_0 (ByteAt "AB" 0))
(Set b_1 (ByteAt "AB" 1))
(Set b_end (ByteAt "AB" 2))
(Set b_far (ByteAt "AB" 99))
(Set b_neg (ByteAt "AB" -1))

(Set sb (SBNew))
(SBPush sb "hi")
(Set pre_free (SBStr sb))
(SBFree sb)
(SBPush sb "stale")
(Set post_free (SBStr sb))

(Set ok_div (/ 10 2))

(P (Cat
    (Str b_empty) ":" (Str b_0) ":" (Str b_1) ":" (Str b_end) ":" (Str b_far) ":" (Str b_neg) "|"
    pre_free ":" (Str (Len post_free)) "|"
    (Str ok_div)))
"#;
    let llir_path = dir.join("l1.llir");
    let llh_path = dir.join("l1.llh");
    fs::write(&llir_path, src).unwrap();

    // Convert .llir -> .llh and verify paired behavior
    let conv = Command::new(llirc_bin())
        .args([
            "convert",
            &llir_path.to_string_lossy(),
            "--to",
            "human",
            "-o",
            &llh_path.to_string_lossy(),
        ])
        .output()
        .unwrap();
    assert!(
        conv.status.success(),
        "convert failed: {}",
        String::from_utf8_lossy(&conv.stderr)
    );

    let (llir_def, llir_fast) = run_both_modes(&dir, &llir_path);
    let (llh_def, llh_fast) = run_both_modes(&dir, &llh_path);

    let expected = "-1:65:66:-1:-1:-1|hi:0|5";
    assert_eq!(llir_def, expected);
    assert_eq!(llir_fast, expected);
    assert_eq!(llh_def, expected);
    assert_eq!(llh_fast, expected);

    // Invalid division contracts: both 10/0 and INT_MIN/-1 must deterministically fail
    for (name, expr) in [
        ("divzero", "(P (Str (/ 10 0)))"),
        ("divovf", "(P (Str (/ -2147483648 -1)))"),
    ] {
        let p = dir.join(format!("{name}.llir"));
        fs::write(&p, expr).unwrap();
        for fast in [false, true] {
            let mut cmd = Command::new(llirc_bin());
            cmd.arg("run");
            if fast {
                cmd.arg("--fast");
            }
            let out = cmd
                .args(["--cap=none", &p.to_string_lossy()])
                .output()
                .unwrap();
            assert!(
                !out.status.success(),
                "{name} (fast={fast}) unexpectedly succeeded"
            );
        }
    }

    // Failed conversion must preserve existing destination file bytes intact
    let bad_src = dir.join("bad.llir");
    let keep_dst = dir.join("keep.llh");
    fs::write(&bad_src, "(Unclosed").unwrap();
    fs::write(&keep_dst, "PRESERVE_ME").unwrap();
    let bad_conv = Command::new(llirc_bin())
        .args([
            "convert",
            &bad_src.to_string_lossy(),
            "--to",
            "human",
            "-o",
            &keep_dst.to_string_lossy(),
            "--force",
        ])
        .output()
        .unwrap();
    assert!(!bad_conv.status.success());
    assert_eq!(fs::read_to_string(&keep_dst).unwrap(), "PRESERVE_ME");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn l2_effects_reports_direct_transitive_recursive_and_unknown_edges() {
    let dir = temp_dir("llir_l2");
    let src = r#"(Fn leaf_io () -> Int
    (Set s (Sh "echo hi"))
    (Ret (Len s)))

(Fn rec_a ((n Int)) -> Int
    (If (<= n 0) (Ret (Call leaf_io)))
    (Ret (Call rec_b (- n 1))))

(Fn rec_b ((n Int)) -> Int
    (If (<= n 0) (Ret 0))
    (Ret (Call rec_a (- n 1))))

(P (Str (Call rec_a 2)))
"#;
    let path = dir.join("l2.llir");
    fs::write(&path, src).unwrap();

    let out = Command::new(llirc_bin())
        .args(["effects", &path.to_string_lossy()])
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    assert!(
        out.status.success(),
        "effects cmd failed.\nstdout: {stdout}\nstderr: {stderr}"
    );
    assert!(stdout.contains("\"schema_version\":1"));
    assert!(stdout.contains("never grants capabilities"));
    // leaf_io has direct_caps=["sh"] and unknown_native_edges=["Sh"]
    assert!(stdout.contains("\"leaf_io\":{\"direct_caps\":[\"sh\"],\"transitive_caps\":[\"sh\"]"));
    assert!(stdout.contains("\"unknown_native_edges\":[\"Sh\"]"));
    // rec_a and rec_b transitively inherit "sh" across mutual recursion without looping
    assert!(stdout.contains("\"rec_a\":{\"direct_caps\":[],\"transitive_caps\":[\"sh\"]"));
    assert!(stdout.contains("\"rec_b\":{\"direct_caps\":[],\"transitive_caps\":[\"sh\"]"));
    assert!(stdout.contains("\"top_level\":{\"direct_caps\":[],\"transitive_caps\":[\"sh\"]"));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn l2_inspect_memory_reports_handle_balance_and_disclaimer() {
    let dir = temp_dir("llir_l2_mem");
    let src = r#"(Set sb (SBNew))
(SBPush sb "ok")
(Set s (SBStr sb))
(SBFree sb)
(Set m (MutexNew))
(P s)
"#;
    let path = dir.join("handles.llir");
    fs::write(&path, src).unwrap();

    let out = Command::new(llirc_bin())
        .args(["inspect", "--memory", "--json", &path.to_string_lossy()])
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    assert!(
        out.status.success(),
        "inspect --memory failed.\nstdout: {stdout}\nstderr: {stderr}"
    );
    assert!(stdout.contains("\"SBNew\":1"), "stdout={stdout}");
    assert!(stdout.contains("\"SBFree\":1"), "stdout={stdout}");
    assert!(stdout.contains("\"MutexNew\":1"), "stdout={stdout}");
    assert!(
        stdout.contains("\"strbuf\":{\"acquires\":1,\"releases\":1,\"unbalanced\":false}"),
        "stdout={stdout}"
    );
    assert!(
        stdout.contains("\"mutex\":{\"acquires\":1,\"releases\":0,\"unbalanced\":true}"),
        "stdout={stdout}"
    );
    assert!(stdout.contains("not an ownership proof"), "stdout={stdout}");

    let _ = fs::remove_dir_all(&dir);
}
