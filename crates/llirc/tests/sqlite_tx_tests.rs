use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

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

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
}

fn run_llir_with_caps(
    dir: &std::path::Path,
    src_name: &str,
    src: &str,
    caps: &str,
) -> (bool, String, String) {
    let path = dir.join(src_name);
    fs::write(&path, src).unwrap();
    let out = Command::new(llirc_bin())
        .current_dir(repo_root())
        .arg("run")
        .arg(format!("--cap={}", caps))
        .arg(&path)
        .env("LLIR_FS_ROOT", dir)
        .output()
        .unwrap();
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).trim().to_string(),
        String::from_utf8_lossy(&out.stderr).trim().to_string(),
    )
}

#[test]
fn test_sqlite_tx_savepoints_and_lock_release() {
    let dir = temp_dir("llir_db03_tx");

    let src = r#"(Import "std/sqlite.llir")
(Set db "tx_test.db")
(SQLExec db "CREATE TABLE items (id INTEGER PRIMARY KEY, name TEXT NOT NULL)")

;; 1. Nested savepoint rollback leaves only outer + sp1 rows
(Set tx (SQLTxBegin db))
(If (<= tx 0) (Do (P (Cat "BEGIN_FAIL:" (Err))) (Ret 1)))
(SQLTxExec tx "INSERT INTO items (name) VALUES (?)" "outer")
(Set sp1 (Call db_savepoint tx "sp1"))
(If (== (IsOk sp1) 0) (Do (P "SP1_FAIL") (Ret 1)))
(SQLTxExec tx "INSERT INTO items (name) VALUES (?)" "inner_keep")
(Set sp2 (Call db_savepoint tx "sp2"))
(If (== (IsOk sp2) 0) (Do (P "SP2_FAIL") (Ret 1)))
(SQLTxExec tx "INSERT INTO items (name) VALUES (?)" "inner_drop")
(Set rb2 (Call db_rollback_to tx "sp2"))
(If (== (IsOk rb2) 0) (Do (P "RB2_FAIL") (Ret 1)))
(Set rel2 (Call db_release_savepoint tx "sp2"))
(Set rel1 (Call db_release_savepoint tx "sp1"))
(Set committed (SQLTxCommit tx))
(If (== committed 0) (Do (P "COMMIT_FAIL") (Ret 1)))

;; 2. Cancelled transaction rolls back and releases write lock immediately
(Set tx2 (SQLTxBegin db))
(If (<= tx2 0) (Do (P "BEGIN2_FAIL") (Ret 1)))
(SQLTxExec tx2 "INSERT INTO items (name) VALUES (?)" "cancelled")
(Set rolled (SQLTxRollback tx2))
(If (== rolled 0) (Do (P "ROLLBACK_FAIL") (Ret 1)))
(Set lock_check (SQLExec db "INSERT INTO items (name) VALUES (?)" "after_rollback"))

;; 3. Invalid savepoint name rejected
(Set tx3 (SQLTxBegin db))
(Set bad_sp (Call db_savepoint tx3 "bad; DROP TABLE items--"))
(Set bad_ok (IsOk bad_sp))
(SQLTxRollback tx3)

;; 4. Report final rows
(Set rows (Call db_query_rows db "SELECT name FROM items ORDER BY id"))
(Set n (VLen rows))
(Set out "")
(Set i 0)
(While (< i n)
    (If (> i 0) (Set out (Cat out ",")))
    (Set out (Cat out (Str (MGet (VGet rows i) "name"))))
    (Set i (+ i 1)))
(P (Cat (Str lock_check) ":" (Str bad_ok) ":" out))
"#;

    let (ok, stdout, stderr) = run_llir_with_caps(&dir, "tx_test.llir", src, "sqlite");
    assert!(
        ok,
        "tx test failed.\nstdout: {}\nstderr: {}",
        stdout, stderr
    );
    assert_eq!(stdout, "1:0:outer,inner_keep,after_rollback");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_sqlite_tx_capability_denied() {
    let dir = temp_dir("llir_db03_cap");
    let src = r#"(Set tx (SQLTxBegin ":memory:"))
(P (Str tx))
"#;
    let (ok_none, _, stderr_none) = run_llir_with_caps(&dir, "cap_none.llir", src, "none");
    assert!(!ok_none, "expected --cap=none to deny SQLTxBegin");
    assert!(
        stderr_none.contains("sqlite"),
        "expected sqlite cap error, got: {}",
        stderr_none
    );

    let (ok_net, _, stderr_net) = run_llir_with_caps(&dir, "cap_net.llir", src, "net");
    assert!(!ok_net, "expected --cap=net to deny SQLTxBegin");
    assert!(
        stderr_net.contains("sqlite"),
        "expected sqlite cap error, got: {}",
        stderr_net
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_sqlite_online_snapshot_restore_fresh_dir() {
    let src_dir = temp_dir("llir_db06_src");
    let restore_dir = temp_dir("llir_db06_restore");
    let snap_db = src_dir.join("snapshot.db");
    let restored_db = restore_dir.join("restored.db");
    let snap_str = snap_db.to_string_lossy().replace('\\', "/");

    let start = Instant::now();
    // Phase 1: create WAL DB, set schema version, write synthetic batch inside tx, take online VACUUM INTO snapshot
    let create_src = format!(
        r#"(Import "std/sqlite.llir")
(Set db "live.db")
(Set prag (Call db_configure_pragmas db 3000 1))
(SQLExec db "CREATE TABLE events (seq INTEGER PRIMARY KEY, payload TEXT NOT NULL)")
(Set ver_res (Call db_set_schema_version db 7))
(Set tx (SQLTxBegin db))
(Set i 1)
(While (<= i 50)
    (SQLTxExec tx "INSERT INTO events (seq, payload) VALUES (?, ?)" i (Cat "evt-" (Str i)))
    (Set i (+ i 1)))
(SQLTxCommit tx)
(Set snap_rc (SQLExec db "VACUUM INTO '{snap}'"))
(If (< snap_rc 0) (Do (P (Cat "SNAP_ERR:" (Err))) (Ret 1)))
(P "SNAP_OK")
"#,
        snap = snap_str
    );
    let (ok, stdout, stderr) =
        run_llir_with_caps(&src_dir, "create_snap.llir", &create_src, "sqlite");
    assert!(
        ok,
        "snapshot creation failed.\nstdout: {}\nstderr: {}",
        stdout, stderr
    );
    assert_eq!(stdout, "SNAP_OK");

    // Phase 2: copy snapshot bytes to clean isolated directory ("fresh host")
    fs::copy(&snap_db, &restored_db).unwrap();

    // Phase 3: verify integrity, schema version, row count, and acknowledged sequence
    let verify_src = r#"(Import "std/sqlite.llir")
(Set db "restored.db")
(Set ic_rows (Call db_query_rows db "PRAGMA integrity_check"))
(Set ic (Str (MGet (VGet ic_rows 0) "integrity_check")))
(Set ver (Call db_schema_version db))
(Set agg (Call db_query_rows db "SELECT COUNT(*) AS cnt, MAX(seq) AS max_seq FROM events"))
(Set cnt (Int (MGet (VGet agg 0) "cnt")))
(Set max_seq (Int (MGet (VGet agg 0) "max_seq")))
(P (Cat ic ":" (Str ver) ":" (Str cnt) ":" (Str max_seq)))
"#;
    let (ok, stdout, stderr) =
        run_llir_with_caps(&restore_dir, "verify_restore.llir", verify_src, "sqlite");
    let elapsed_ms = start.elapsed().as_millis();
    assert!(
        ok,
        "restore verify failed.\nstdout: {}\nstderr: {}",
        stdout, stderr
    );
    assert_eq!(stdout, "ok:7:50:50");
    assert!(
        elapsed_ms < 60_000,
        "restore check exceeded 60s budget: {} ms",
        elapsed_ms
    );

    let _ = fs::remove_dir_all(&src_dir);
    let _ = fs::remove_dir_all(&restore_dir);
}
