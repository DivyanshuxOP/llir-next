use std::{fs, path::PathBuf, process::Command};

#[test]
fn sqlite_worker_read_reuse_and_fresh_write() {
    let dir = std::env::temp_dir().join(format!("llir_sql_reuse_{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let source = dir.join("check.c");
    let exe = dir.join(if cfg!(windows) { "check.exe" } else { "check" });
    fs::write(
        &source,
        r#"
#define _POSIX_C_SOURCE 200809L
#define _DEFAULT_SOURCE 1
#define LLIR_OS_RUNTIME 1
#define LLIR_RT_EXPORT 1
#include "rt_prelude.h"
#include "rt_core.c"
#include "rt_ffi.c"
#include "rt_base64.c"
#include "rt_fs.c"
#include "rt_json.c"
#include "rt_net_sql.c"
#include "rt_http_client.c"
#include "rt_process.c"
#include "rt_sqlite.c"
#include "rt_ws.c"
#include "rt_gpu.c"
#include "rt_regex_csv.c"
#include "rt_ui.c"
int main(int argc, char** argv) {
    if (argc != 2) return 1;
    const char* path = argv[1];
    if (!llir_s3_ensure()) return 2;
    if (llir_sql_stmt_params(path, "CREATE TABLE notes(value INTEGER)", 0, NULL) < 0) return 3;
    if (llir_sql_stmt_params(path, "INSERT INTO notes VALUES(7)", 0, NULL) != 1) return 4;
    if (llir_sql_worker_read_db) return 5;
    LlirHttpRequest request = {0};
    g_llir_tls_ev_req = &request;
    if (strcmp(llir_sql_exec_params(path, "SELECT value FROM notes", 0, NULL),
               "[{\"value\":7}]") != 0) return 6;
    sqlite3* cached = llir_sql_worker_read_db;
    if (!cached) return 7;
    if (llir_sql_stmt_params(path, "UPDATE notes SET value=9", 0, NULL) != 1) return 8;
    if (strcmp(llir_sql_exec_params(path, "SELECT value FROM notes", 0, NULL),
               "[{\"value\":9}]") != 0 || llir_sql_worker_read_db != cached) return 9;
    sqlite3_stmt* stmt = NULL;
    if (llir_sql_prepare_worker_read_ex(path, "DELETE FROM notes", &stmt, NULL, NULL) || stmt) return 10;
    if (llir_sql_prepare_worker_read_ex(path, "PRAGMA cache_size=9", &stmt, NULL, NULL) || stmt) return 11;

    /* Statement cache hit, reset + clear_bindings with varying params */
    const char* sc_env = getenv("LLIR_SQL_STMT_CACHE");
    int expect_cache = (!sc_env || strcmp(sc_env, "0") != 0);
    LlirSqlBind b1 = llir_sql_bind_int(9);
    if (strcmp(llir_sql_exec_params(path, "SELECT value FROM notes WHERE value = ?", 1, &b1),
               "[{\"value\":9}]") != 0) return 13;
    sqlite3_stmt* first_cached = NULL;
    for (int i = 0; i < LLIR_SQL_STMT_CACHE_CAP; i++) {
        if (llir_sql_worker_stmts[i].stmt && llir_sql_worker_stmts[i].query &&
            strcmp(llir_sql_worker_stmts[i].query, "SELECT value FROM notes WHERE value = ?") == 0) {
            first_cached = llir_sql_worker_stmts[i].stmt;
            break;
        }
    }
    if (expect_cache && !first_cached) return 14;
    if (!expect_cache && first_cached) return 14;

    int from_cache = 0;
    int cacheable = 0;
    sqlite3_stmt* probe = NULL;
    if (!llir_sql_prepare_worker_read_ex(path, "SELECT value FROM notes WHERE value = ?", &probe, &from_cache, &cacheable)) return 15;
    if (expect_cache && (!from_cache || !cacheable || probe != first_cached)) return 16;
    if (!expect_cache && (from_cache || cacheable)) return 16;
    llir_sql_release_worker_read_stmt("SELECT value FROM notes WHERE value = ?", probe, from_cache, cacheable);

    LlirSqlBind b2 = llir_sql_bind_int(999);
    if (strcmp(llir_sql_exec_params(path, "SELECT value FROM notes WHERE value = ?", 1, &b2),
               "[]") != 0) return 17;
    if (strcmp(llir_sql_exec_params(path, "SELECT value FROM notes WHERE value = ?", 1, &b1),
               "[{\"value\":9}]") != 0) return 18;

    /* Multi-statement query is not marked cacheable */
    probe = NULL;
    from_cache = 0;
    cacheable = 0;
    if (!llir_sql_prepare_worker_read_ex(path, "SELECT value FROM notes; SELECT 1", &probe, &from_cache, &cacheable)) return 19;
    if (from_cache || cacheable) return 20;
    llir_sql_release_worker_read_stmt("SELECT value FROM notes; SELECT 1", probe, 0, 0);

    /* Bind range failure sets error and cleans up cleanly */
    llir_err_clr();
    LlirSqlBind bad_binds[2] = { llir_sql_bind_int(9), llir_sql_bind_int(10) };
    if (strcmp(llir_sql_exec_params(path, "SELECT value FROM notes WHERE value = ?", 2, bad_binds),
               "[]") != 0) return 21;
    if (llir_err_get()[0] == '\0') return 22;
    llir_err_clr();
    if (llir_sql_stmt_params(path, "UPDATE notes SET value = ?", 2, bad_binds) != -1) return 23;
    if (llir_err_get()[0] == '\0') return 24;
    llir_err_clr();

    /* LRU eviction beyond LLIR_SQL_STMT_CACHE_CAP */
    for (int i = 0; i < LLIR_SQL_STMT_CACHE_CAP + 4; i++) {
        char qbuf[64];
        snprintf(qbuf, sizeof(qbuf), "SELECT value + %d AS k FROM notes", i);
        char expected[64];
        snprintf(expected, sizeof(expected), "[{\"k\":%d}]", 9 + i);
        if (strcmp(llir_sql_exec_params(path, qbuf, 0, NULL), expected) != 0) return 25;
    }
    int active = 0;
    for (int i = 0; i < LLIR_SQL_STMT_CACHE_CAP; i++) {
        if (llir_sql_worker_stmts[i].stmt) active++;
    }
    if (active != (expect_cache ? LLIR_SQL_STMT_CACHE_CAP : 0)) return 26;

    g_llir_tls_ev_req = NULL;
    llir_sql_close_worker_read_db();
    for (int i = 0; i < LLIR_SQL_STMT_CACHE_CAP; i++) {
        if (llir_sql_worker_stmts[i].stmt || llir_sql_worker_stmts[i].query) return 27;
    }
    if (llir_sql_worker_read_db || llir_sql_worker_read_path) return 12;
    llir_scratch_thread_cleanup();
    return 0;
}
"#,
    )
    .unwrap();
    let rt = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/rt");
    let mut cmd = Command::new(if cfg!(windows) { "clang" } else { "gcc" });
    cmd.args([
        "-std=c11",
        "-Wall",
        "-Wextra",
        "-Werror",
        "-Wno-unused-function",
        "-O1",
        "-g",
        "-fsanitize=address,undefined",
        "-fno-sanitize-recover=all",
        "-I",
    ])
    .arg(rt)
    .arg(source)
    .arg("-o")
    .arg(&exe);
    if cfg!(windows) {
        cmd.args(["-lws2_32", "-luser32", "-lgdi32"]);
    } else {
        cmd.args(["-no-pie", "-lpthread", "-ldl", "-lm"]);
    }
    let build = cmd.output().unwrap();
    assert!(
        build.status.success(),
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );
    let db = dir.join("db.sqlite3");
    let output = Command::new(&exe)
        .arg(&db)
        .env("LLIR_SQL_REUSE_READ_DB", &db)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stmt cache enabled failed {:?}: {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    let _ = fs::remove_file(&db);
    let output_no_cache = Command::new(&exe)
        .arg(&db)
        .env("LLIR_SQL_REUSE_READ_DB", &db)
        .env("LLIR_SQL_STMT_CACHE", "0")
        .output()
        .unwrap();
    let _ = fs::remove_dir_all(dir);
    assert!(
        output_no_cache.status.success(),
        "stmt cache disabled failed {:?}: {}",
        output_no_cache.status,
        String::from_utf8_lossy(&output_no_cache.stderr)
    );
}
