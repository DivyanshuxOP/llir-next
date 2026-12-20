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
fn test_db_migrate_apply_idempotent_failure_and_rollback() {
    let dir = temp_dir("llir_db_mig");
    let src = r#"(Import "std/db/migrate.llir")
(Set db "mig.db")
(Set ir (Call db_mig_init db))
(Set m1 (Int (ResultValue (Call db_mig_apply db 1 "create_users" "CREATE TABLE users (id INTEGER PRIMARY KEY, name TEXT)"))))
(Set m1_dup (Int (ResultValue (Call db_mig_apply db 1 "create_users" "CREATE TABLE users (id INTEGER PRIMARY KEY, name TEXT)"))))
(Set bad_ok (IsOk (Call db_mig_apply db 2 "bad_sql" "INVALID SQL SYNTAX")))
(Set v_after_bad (Call db_schema_version db))
(Set m2 (Int (ResultValue (Call db_mig_apply db 2 "add_idx" "CREATE INDEX idx_users_name ON users(name)"))))
(Set v_after_m2 (Call db_schema_version db))
(Set rb2 (Int (ResultValue (Call db_mig_rollback db 2 1 "DROP INDEX idx_users_name"))))
(Set v_after_rb2 (Call db_schema_version db))
(Set pg (Call db_page_bounds 3 500 100))
(P (Cat
    (Str m1) ":" (Str m1_dup) ":" (Str bad_ok) ":" (Str v_after_bad) ":"
    (Str m2) ":" (Str v_after_m2) ":" (Str rb2) ":" (Str v_after_rb2) "|"
    (Str (MGet pg "limit")) ":" (Str (MGet pg "offset"))))
"#;
    let path = dir.join("mig.llir");
    fs::write(&path, src).unwrap();
    let out = Command::new(llirc_bin())
        .arg("run")
        .arg("--cap=sqlite")
        .arg(&path)
        .env("LLIR_FS_ROOT", &dir)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
    assert!(
        out.status.success(),
        "mig test failed.\nstdout: {stdout}\nstderr: {stderr}"
    );
    assert_eq!(stdout, "1:0:0:1:1:2:1:1|100:200");
    let _ = fs::remove_dir_all(&dir);
}
