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

fn run_ownership_json(dir: &std::path::Path, name: &str, src: &str) -> String {
    let path = dir.join(name);
    fs::write(&path, src).unwrap();
    let out = Command::new(llirc_bin())
        .args(["inspect", "--ownership", "--json", &path.to_string_lossy()])
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    assert!(
        out.status.success(),
        "inspect --ownership failed for {name}.\nstdout={stdout}\nstderr={stderr}"
    );
    stdout
}

#[test]
fn m1_detects_double_free_leak_alias_uaf_and_ignores_copied_str() {
    let dir = temp_dir("llir_m1_own");

    // 1. Reproduced gap: a freed twice, b leaked
    let gap = run_ownership_json(
        &dir,
        "gap.llir",
        "(Set a (SBNew))\n(Set b (SBNew))\n(SBFree a)\n(SBFree a)\n",
    );
    assert!(
        gap.contains("\"code\":\"E_OWN_DOUBLE_FREE\"")
            && gap.contains("\"certainty\":\"definite\""),
        "gap={gap}"
    );
    assert!(
        gap.contains("\"code\":\"E_OWN_LEAK\"") && gap.contains("\"certainty\":\"possible\""),
        "gap={gap}"
    );

    // 2. Control: a and b each freed once -> clean
    let ok = run_ownership_json(
        &dir,
        "ok.llir",
        "(Set a (SBNew))\n(Set b (SBNew))\n(SBFree a)\n(SBFree b)\n",
    );
    assert!(ok.contains("\"findings\":[]"), "ok={ok}");

    // 3. Direct alias double free
    let alias = run_ownership_json(
        &dir,
        "alias.llir",
        "(Set a (SBNew))\n(Set alias a)\n(SBFree a)\n(SBFree alias)\n",
    );
    assert!(
        alias.contains("\"code\":\"E_OWN_DOUBLE_FREE\"")
            && alias.contains("\"certainty\":\"definite\""),
        "alias={alias}"
    );

    // 4. Copied string via SBStr remains usable after SBFree (no false positive)
    let copy_ok = run_ownership_json(
        &dir,
        "copy_ok.llir",
        "(Set a (SBNew))\n(SBPush a \"hi\")\n(Set s (SBStr a))\n(SBFree a)\n(P s)\n",
    );
    assert!(copy_ok.contains("\"findings\":[]"), "copy_ok={copy_ok}");

    // 5. Definite use-after-free
    let uaf = run_ownership_json(
        &dir,
        "uaf.llir",
        "(Set a (SBNew))\n(SBFree a)\n(SBPush a \"stale\")\n",
    );
    assert!(
        uaf.contains("\"code\":\"E_OWN_USE_AFTER_FREE\"")
            && uaf.contains("\"certainty\":\"definite\""),
        "uaf={uaf}"
    );

    // 6. Dual-syntax parity (.llir vs converted .llh)
    let gap_llir = dir.join("gap.llir");
    let gap_llh = dir.join("gap.llh");
    let conv = Command::new(llirc_bin())
        .args([
            "convert",
            &gap_llir.to_string_lossy(),
            "--to",
            "human",
            "-o",
            &gap_llh.to_string_lossy(),
        ])
        .output()
        .unwrap();
    assert!(conv.status.success());
    let llh_out = Command::new(llirc_bin())
        .args([
            "inspect",
            "--ownership",
            "--json",
            &gap_llh.to_string_lossy(),
        ])
        .output()
        .unwrap();
    assert!(llh_out.status.success());
    let llh_json = String::from_utf8_lossy(&llh_out.stdout);
    assert!(llh_json.contains("\"E_OWN_DOUBLE_FREE\""), "llh={llh_json}");
    assert!(llh_json.contains("\"E_OWN_LEAK\""), "llh={llh_json}");

    // 7. Reassignment replaces only the reassigned binding (alias stays alive)
    let reassign = run_ownership_json(
        &dir,
        "reassign.llir",
        "(Set a (SBNew))\n(Set keep a)\n(Set a (SBNew))\n(SBFree a)\n(SBFree keep)\n",
    );
    assert!(reassign.contains("\"findings\":[]"), "reassign={reassign}");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn m2_branch_joins_and_loop_fixed_point_handle_uncertainty() {
    let dir = temp_dir("llir_m2_own");

    // 1. Release on one branch only, then free again -> possible (not definite) double free
    let one_branch = run_ownership_json(
        &dir,
        "one_branch.llir",
        "(Set x 1)\n(Set a (SBNew))\n(If (== x 1) (SBFree a))\n(SBFree a)\n",
    );
    assert!(
        one_branch.contains("\"code\":\"E_OWN_DOUBLE_FREE\"")
            && one_branch.contains("\"certainty\":\"possible\""),
        "one_branch={one_branch}"
    );
    assert!(
        !one_branch.contains("\"certainty\":\"definite\""),
        "one_branch={one_branch}"
    );

    // 2. Release on both branches -> clean
    let both_branches = run_ownership_json(
        &dir,
        "both_branches.llir",
        "(Set x 1)\n(Set a (SBNew))\n(If (== x 1) (SBFree a) (SBFree a))\n",
    );
    assert!(
        both_branches.contains("\"findings\":[]"),
        "both_branches={both_branches}"
    );

    // 3. Loop allocation + free converges cleanly with coverage_incomplete=false
    let loop_ok = run_ownership_json(
        &dir,
        "loop_ok.llir",
        "(Set i 0)\n(While (< i 3) (Do (Set a (SBNew)) (SBPush a \"x\") (SBFree a) (Set i (+ i 1))))\n",
    );
    assert!(
        loop_ok.contains("\"coverage_incomplete\":false"),
        "loop_ok={loop_ok}"
    );
    assert!(
        !loop_ok.contains("\"certainty\":\"definite\""),
        "loop_ok={loop_ok}"
    );

    // 4. Explain works for all three new ownership codes
    for code in ["E_OWN_DOUBLE_FREE", "E_OWN_USE_AFTER_FREE", "E_OWN_LEAK"] {
        let ex = Command::new(llirc_bin())
            .args(["explain", code])
            .output()
            .unwrap();
        assert!(ex.status.success(), "explain {code} failed");
    }

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn m3_mutex_channel_and_ffi_resource_protocols() {
    let dir = temp_dir("llir_m3_own");

    // 1. Mutex: Unlock does NOT free; clean Drop passes; Lock after Drop flags definite UAF; double Drop flags definite double free
    let mx_ok = run_ownership_json(
        &dir,
        "mx_ok.llir",
        "(Set m (MutexNew))\n(MutexLock m)\n(MutexUnlock m)\n(MutexDrop m)\n",
    );
    assert!(mx_ok.contains("\"findings\":[]"), "mx_ok={mx_ok}");

    let mx_unlock_only = run_ownership_json(
        &dir,
        "mx_unlock_only.llir",
        "(Set m (MutexNew))\n(MutexLock m)\n(MutexUnlock m)\n",
    );
    assert!(
        mx_unlock_only.contains("\"family\":\"mutex\"")
            && mx_unlock_only.contains("\"code\":\"E_OWN_LEAK\""),
        "mx_unlock_only={mx_unlock_only}"
    );

    let mx_bad = run_ownership_json(
        &dir,
        "mx_bad.llir",
        "(Set m (MutexNew))\n(MutexDrop m)\n(MutexLock m)\n(MutexDrop m)\n",
    );
    assert!(
        mx_bad.contains("\"family\":\"mutex\"")
            && mx_bad.contains("\"code\":\"E_OWN_USE_AFTER_FREE\"")
            && mx_bad.contains("\"code\":\"E_OWN_DOUBLE_FREE\""),
        "mx_bad={mx_bad}"
    );

    // 2. Channel: Close does NOT free; clean Drop passes; Send after Drop + double Drop detected
    let ch_ok = run_ownership_json(
        &dir,
        "ch_ok.llir",
        "(Set c (ChanNew 4))\n(ChanSend c \"hi\")\n(ChanRecv c)\n(ChanClose c)\n(ChanDrop c)\n",
    );
    assert!(ch_ok.contains("\"findings\":[]"), "ch_ok={ch_ok}");

    let ch_close_only = run_ownership_json(
        &dir,
        "ch_close_only.llir",
        "(Set c (ChanNew 4))\n(ChanClose c)\n",
    );
    assert!(
        ch_close_only.contains("\"family\":\"channel\"")
            && ch_close_only.contains("\"code\":\"E_OWN_LEAK\""),
        "ch_close_only={ch_close_only}"
    );

    let ch_bad = run_ownership_json(
        &dir,
        "ch_bad.llir",
        "(Set c (ChanNew 4))\n(ChanDrop c)\n(ChanSend c \"x\")\n(ChanDrop c)\n",
    );
    assert!(
        ch_bad.contains("\"family\":\"channel\"")
            && ch_bad.contains("\"code\":\"E_OWN_USE_AFTER_FREE\"")
            && ch_bad.contains("\"code\":\"E_OWN_DOUBLE_FREE\""),
        "ch_bad={ch_bad}"
    );

    // 3. FFI: symbol borrow tracks parent library lifetime separately from ownership
    let ffi_ok = run_ownership_json(
        &dir,
        "ffi_ok.llir",
        "(Set lib (FFIOpen \"libfoo.so\"))\n(Set sym (FFISym lib \"fn0\"))\n(FFICall0 sym)\n(FFIClose lib)\n",
    );
    assert!(ffi_ok.contains("\"findings\":[]"), "ffi_ok={ffi_ok}");

    let ffi_sym_uaf = run_ownership_json(
        &dir,
        "ffi_sym_uaf.llir",
        "(Set lib (FFIOpen \"libfoo.so\"))\n(Set sym (FFISym lib \"fn0\"))\n(FFIClose lib)\n(FFICall0 sym)\n",
    );
    assert!(
        ffi_sym_uaf.contains("\"family\":\"ffi\"")
            && ffi_sym_uaf.contains("\"code\":\"E_OWN_USE_AFTER_FREE\"")
            && ffi_sym_uaf.contains("\"certainty\":\"definite\""),
        "ffi_sym_uaf={ffi_sym_uaf}"
    );

    let ffi_double = run_ownership_json(
        &dir,
        "ffi_double.llir",
        "(Set lib (FFIOpen \"libfoo.so\"))\n(FFIClose lib)\n(FFIClose lib)\n",
    );
    assert!(
        ffi_double.contains("\"family\":\"ffi\"")
            && ffi_double.contains("\"code\":\"E_OWN_DOUBLE_FREE\"")
            && ffi_double.contains("\"certainty\":\"definite\""),
        "ffi_double={ffi_double}"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn m4_cross_function_consume_return_and_recursion_summaries() {
    let dir = temp_dir("llir_m4_own");

    // 1. Callee consumes parameter -> caller double free detected
    let consume_double = run_ownership_json(
        &dir,
        "consume_double.llir",
        "(Fn drop_sb ((h Int)) -> Int (SBFree h) (Ret 0))\n(Set a (SBNew))\n(Call drop_sb a)\n(SBFree a)\n",
    );
    assert!(
        consume_double.contains("\"code\":\"E_OWN_DOUBLE_FREE\"")
            && consume_double.contains("\"certainty\":\"definite\""),
        "consume_double={consume_double}"
    );

    // 2. Callee consumes parameter once -> clean
    let consume_ok = run_ownership_json(
        &dir,
        "consume_ok.llir",
        "(Fn drop_sb ((h Int)) -> Int (SBFree h) (Ret 0))\n(Set a (SBNew))\n(Call drop_sb a)\n",
    );
    assert!(
        consume_ok.contains("\"findings\":[]"),
        "consume_ok={consume_ok}"
    );

    // 3. Callee returns newly allocated StrBuf -> caller leak detected if not freed
    let ret_leak = run_ownership_json(
        &dir,
        "ret_leak.llir",
        "(Fn make_sb () -> Int (Set b (SBNew)) (Ret b))\n(Set x (Call make_sb))\n",
    );
    assert!(
        ret_leak.contains("\"family\":\"strbuf\"")
            && ret_leak.contains("\"code\":\"E_OWN_LEAK\"")
            && ret_leak.contains("\"scope\":\"top_level\""),
        "ret_leak={ret_leak}"
    );

    // 4. Callee returns newly allocated StrBuf and caller frees it -> clean
    let ret_ok = run_ownership_json(
        &dir,
        "ret_ok.llir",
        "(Fn make_sb () -> Int (Set b (SBNew)) (Ret b))\n(Set x (Call make_sb))\n(SBFree x)\n",
    );
    assert!(ret_ok.contains("\"findings\":[]"), "ret_ok={ret_ok}");

    // 5. Recursive helper stays conservative (no false definite error)
    let rec = run_ownership_json(
        &dir,
        "rec.llir",
        "(Fn rec_fn ((n Int) (h Int)) -> Int (If (<= n 0) (Ret 0)) (SBFree h) (Ret (Call rec_fn (- n 1) h)))\n(Set a (SBNew))\n(Call rec_fn 2 a)\n",
    );
    assert!(!rec.contains("\"certainty\":\"definite\""), "rec={rec}");

    let _ = fs::remove_dir_all(&dir);
}
