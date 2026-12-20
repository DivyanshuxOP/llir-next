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
fn test_e43_store_and_e45_middleware() {
    let dir = temp_dir("llir_e43_e45");
    let src = r#"(Import "std/ui/state.llir")
(Import "std/web/middleware.llir")

;; E43: Reactive store + dirty flag + bounded undo/redo
(Set st (Call ui_store_new "v0" 4))
(Set d0 (Call ui_store_consume_dirty st))
(Set d1 (Call ui_store_consume_dirty st))
(Set noop (Call ui_store_set st "v0"))
(Set c1 (Call ui_store_set st "v1"))
(Set c2 (Call ui_store_set st "v2"))
(Set u1 (Call ui_store_undo st))
(Set after_u (Call ui_store_get st))
(Set r1 (Call ui_store_redo st))
(Set after_r (Call ui_store_get st))
(Set d2 (Call ui_store_consume_dirty st))

;; E45: Bounded rate limiter + audit log JSON + RBAC
(Set limiter (Call web_rl_new 2 10 2))
(Set a1 (Call web_rl_allow limiter "ip1" 100))
(Set a2 (Call web_rl_allow limiter "ip1" 101))
(Set a3 (Call web_rl_allow limiter "ip1" 102))
(Set a4 (Call web_rl_allow limiter "ip1" 110))
(Set k2 (Call web_rl_allow limiter "ip2" 110))
(Set k3_full (Call web_rl_allow limiter "ip3" 110))
(Set aud (Call web_audit_json "u-1" "delete_issue" "issue:7" 200 "req-9"))
(Set aud_ok (And (== (>= (Idx aud "u-1") 0) 1) (== (>= (Idx aud "req-9") 0) 1)))
(Set rb1 (Call web_rbac_allow "viewer" "read"))
(Set rb2 (Call web_rbac_allow "viewer" "write"))
(Set rb3 (Call web_rbac_allow "editor" "write"))
(Set rb4 (Call web_rbac_allow "admin" "delete"))

(P (Cat
    (Str d0) ":" (Str d1) ":" (Str noop) ":" (Str c1) ":" (Str c2) ":"
    (Str u1) ":" after_u ":" (Str r1) ":" after_r ":" (Str d2) "|"
    (Str a1) ":" (Str a2) ":" (Str a3) ":" (Str a4) ":" (Str k2) ":" (Str k3_full) "|"
    (Str aud_ok) ":" (Str rb1) ":" (Str rb2) ":" (Str rb3) ":" (Str rb4)))
"#;
    let path = dir.join("e43_e45.llir");
    fs::write(&path, src).unwrap();
    let out = Command::new(llirc_bin())
        .arg("run")
        .arg("--cap=none")
        .arg(&path)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
    assert!(
        out.status.success(),
        "e43_e45 failed.\nstdout: {stdout}\nstderr: {stderr}"
    );
    assert_eq!(stdout, "1:0:0:1:1:1:v1:1:v2:1|1:1:0:1:1:0|1:1:0:1:1");
    let _ = fs::remove_dir_all(&dir);
}
