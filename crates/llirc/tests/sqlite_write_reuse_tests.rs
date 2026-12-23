use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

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

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

fn http_get(port: u16, path: &str) -> String {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    let req = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n");
    stream.write_all(req.as_bytes()).unwrap();
    let mut buf = String::new();
    stream.read_to_string(&mut buf).unwrap();
    buf
}

struct ChildGuard(Child);
impl Drop for ChildGuard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn test_sqlite_worker_write_reuse_correctness_and_error_recovery() {
    let dir = temp_dir("llir_sql_wreuse");
    let port = free_port();
    let db_path = dir.join("wreuse.db");
    let src_path = dir.join("srv.llir");
    let exe_path = dir.join(if cfg!(windows) { "srv.exe" } else { "srv" });

    let src = format!(
        r#"(Import "std/sqlite.llir")
(Set db "wreuse.db")
(Set pr (Call db_configure_pragmas db 3000 1))
(If (Not (IsOk pr)) (Do (P "PRAGMA_FAIL") (Ret 1)))
(SQLExec db "CREATE TABLE IF NOT EXISTS items (id INTEGER PRIMARY KEY AUTOINCREMENT, k TEXT UNIQUE NOT NULL)")
(Serve "127.0.0.1" {port}
    (Route "GET" "/health"
        (Resp 200 "text/plain" "ok"))
    (Route "GET" "/add"
        (Set k (ReqQuery "k"))
        (ErrClr)
        (SQLExec db "INSERT INTO items (k) VALUES (?)" k)
        (Set e (Err))
        (If (> (Len e) 0)
            (Resp 409 "text/plain" e)
            (Resp 200 "text/plain" (Str (SQLId)))))
    (Route "GET" "/count"
        (Set rows (Call db_query_rows db "SELECT COUNT(*) AS n FROM items"))
        (Resp 200 "text/plain" (Str (MGet (VGet rows 0) "n")))))
"#
    );
    fs::write(&src_path, src).unwrap();

    let comp = Command::new(llirc_bin())
        .args([
            src_path.to_str().unwrap(),
            "--cap=fs,net,sqlite",
            "-o",
            exe_path.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        comp.status.success(),
        "compile failed: {}",
        String::from_utf8_lossy(&comp.stderr)
    );

    let abs_db = fs::canonicalize(&dir).unwrap().join("wreuse.db");
    let _ = fs::remove_file(&db_path);
    let child = Command::new(&exe_path)
        .current_dir(&dir)
        .env("LLIR_FS_ROOT", fs::canonicalize(&dir).unwrap())
        .env("LLIR_SQL_REUSE_WRITE_DB", &abs_db)
        .env("LLIR_SQL_REUSE_READ_DB", &abs_db)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let _guard = ChildGuard(child);

    let mut ready = false;
    for _ in 0..50 {
        if let Ok(mut s) = TcpStream::connect(("127.0.0.1", port)) {
            let _ = s
                .write_all(b"GET /health HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n");
            let mut b = String::new();
            let _ = s.read_to_string(&mut b);
            if b.starts_with("HTTP/1.1 200") {
                ready = true;
                break;
            }
        }
        thread::sleep(Duration::from_millis(50));
    }
    assert!(ready, "server never became ready on port {port}");

    // 1. Insert 3 distinct keys -> HTTP 200 with incrementing rowids
    for (i, k) in ["alpha", "beta", "gamma"].iter().enumerate() {
        let resp = http_get(port, &format!("/add?k={k}"));
        assert!(
            resp.starts_with("HTTP/1.1 200"),
            "insert {k} failed: {resp}"
        );
        let body = resp.split("\r\n\r\n").nth(1).unwrap_or("").trim();
        assert_eq!(
            body,
            (i + 1).to_string(),
            "unexpected SQLId for {k}: {body}"
        );
    }

    // 2. Duplicate key -> HTTP 409 (UNIQUE constraint error must NOT poison reused connection)
    let dup = http_get(port, "/add?k=beta");
    assert!(
        dup.starts_with("HTTP/1.1 409"),
        "expected 409 on dup: {dup}"
    );

    // 3. Subsequent valid insert succeeds -> rowid 4, count 4
    let after = http_get(port, "/add?k=delta");
    assert!(
        after.starts_with("HTTP/1.1 200"),
        "insert after dup failed: {after}"
    );
    let cnt = http_get(port, "/count");
    let cnt_body = cnt.split("\r\n\r\n").nth(1).unwrap_or("").trim();
    assert_eq!(cnt_body, "4", "expected 4 rows, got: {cnt}");

    drop(_guard);
    let _ = fs::remove_dir_all(&dir);
}
