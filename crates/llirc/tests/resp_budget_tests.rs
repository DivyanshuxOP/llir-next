use std::fs;
use std::process::Command;

#[test]
fn static_error_responses_obey_aggregate_response_budget() {
    let c_source = r#"
#if !defined(_WIN32)
#define _POSIX_C_SOURCE 200809L
#define _DEFAULT_SOURCE 1
#define _XOPEN_SOURCE 700
#endif
#define LLIR_OS_RUNTIME 1
#define LLIR_RT_EXPORT 1
#include "rt_prelude.h"
static size_t llir_test_fail_malloc_size;
static void* llir_test_malloc(size_t size);
#define malloc llir_test_malloc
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
#undef malloc

static void* llir_test_malloc(size_t size) {
    if (llir_test_fail_malloc_size == size) return NULL;
    return malloc(size);
}

int main(void) {
    enum { CONN_COUNT = 8 };
    LlirEvServer ev;
    memset(&ev, 0, sizeof(ev));
    atomic_init(&ev.m_active_conns, CONN_COUNT);
    atomic_init(&ev.ingress_bytes, 0);
    atomic_init(&g_llir_resp_capture_bytes, 0);
#ifdef _WIN32
    InitializeCriticalSection(&ev.mu);
#else
    if (pthread_mutex_init(&ev.mu, NULL) != 0) return 10;
#endif

    for (int i = 0; i < CONN_COUNT; i++) {
        LlirEvConn* c = &ev.conns[i];
        c->sock = -1;
        c->state = LLIR_CONN_READING_HEADERS;
        llir_ev_set_static_resp(&ev, i, 503, "Service Unavailable", 0);
    }

    size_t tracked = atomic_load_explicit(&g_llir_resp_capture_bytes, memory_order_relaxed);
    if (tracked == 0 || tracked > llir_resp_buffer_max()) return 11;
    int accepted = 0;
    int rejected = 0;
    for (int i = 0; i < CONN_COUNT; i++) {
        LlirEvConn* c = &ev.conns[i];
        if (c->state == LLIR_CONN_WRITING) {
            accepted++;
            if (c->out_cap == 0 || !c->out_buf) return 12;
            if (c->out_len == 0 || strstr(c->out_buf, "503 Service Unavailable") == NULL) return 13;
        } else if (c->state == LLIR_CONN_FREE) {
            rejected++;
            if (c->out_buf || c->out_cap) return 14;
        } else {
            return 15;
        }
    }
    if (accepted == 0 || rejected == 0) return 16;
    if (atomic_load_explicit(&g_llir_resp_capture_bytes, memory_order_relaxed) != tracked) return 17;

    for (int i = 0; i < CONN_COUNT; i++) llir_ev_close_conn(&ev, i);
    if (atomic_load_explicit(&g_llir_resp_capture_bytes, memory_order_relaxed) != 0) return 18;

    atomic_store(&ev.m_active_conns, 1);
    LlirEvConn* c = &ev.conns[0];
    c->state = LLIR_CONN_READING_HEADERS;
    llir_ev_set_static_resp(&ev, 0, 404, "not found", 0);
    size_t old_cap = c->out_cap;
    llir_ev_set_static_resp(&ev, 0, 503, "Service Unavailable", 0);
    if (c->state != LLIR_CONN_WRITING || c->out_cap == 0 || c->out_cap == old_cap) return 19;
    if (atomic_load(&g_llir_resp_capture_bytes) != c->out_cap) return 20;
    llir_ev_close_conn(&ev, 0);
    if (atomic_load(&g_llir_resp_capture_bytes) != 0) return 21;

    atomic_store(&ev.m_active_conns, 1);
    c->state = LLIR_CONN_READING_HEADERS;
    llir_test_fail_malloc_size = strlen("Service Unavailable") + 192;
    llir_ev_set_static_resp(&ev, 0, 503, "Service Unavailable", 0);
    llir_test_fail_malloc_size = 0;
    if (c->state != LLIR_CONN_FREE || c->out_buf || c->out_cap) return 22;
    if (atomic_load(&g_llir_resp_capture_bytes) != 0) return 23;
#ifdef _WIN32
    DeleteCriticalSection(&ev.mu);
#else
    pthread_mutex_destroy(&ev.mu);
#endif
    return 0;
}
"#;

    let out_dir = std::env::temp_dir().join(format!("llir_resp_budget_{}", std::process::id()));
    fs::create_dir_all(&out_dir).expect("create isolated response budget test directory");
    let c_path = out_dir.join("resp_budget_test.c");
    let exe_path = out_dir.join(if cfg!(windows) {
        "resp_budget_test.exe"
    } else {
        "resp_budget_test"
    });
    fs::write(&c_path, c_source).expect("write response budget C harness");

    let rt_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/rt");
    let compiler = if cfg!(windows) { "clang" } else { "gcc" };
    let mut cmd = Command::new(compiler);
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
    .arg(&rt_dir)
    .arg(&c_path)
    .arg("-o")
    .arg(&exe_path);
    if cfg!(windows) {
        cmd.args(["-lws2_32", "-luser32", "-lgdi32"]);
    } else {
        cmd.args(["-lpthread", "-ldl", "-lm"]);
    }

    let build = cmd.output().expect("compile response budget C harness");
    assert!(
        build.status.success(),
        "C harness build failed:\n{}",
        String::from_utf8_lossy(&build.stderr)
    );
    let output = Command::new(&exe_path)
        .env("LLIR_RESP_BUFFER_MAX", "1024")
        .output()
        .expect("run response budget C harness");
    let _ = fs::remove_dir_all(&out_dir);
    assert_eq!(
        output.status.code(),
        Some(0),
        "response budget harness failed:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
}
