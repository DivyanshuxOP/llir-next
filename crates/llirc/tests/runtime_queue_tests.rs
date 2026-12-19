use std::fs;
use std::path::PathBuf;
use std::process::Command;

#[test]
fn test_event_queue_transfers_complete_request_buffer_and_copies_pipeline_tail() {
    let c_source = r#"
#if !defined(_WIN32)
#define _POSIX_C_SOURCE 200809L
#define _DEFAULT_SOURCE 1
#define _XOPEN_SOURCE 700
#endif
#define LLIR_OS_RUNTIME 1
#define LLIR_RT_EXPORT 1
#include "rt_prelude.h"

static size_t llir_test_malloc_calls;
static size_t llir_test_fail_malloc_size;
static size_t llir_test_free_calls;
static void* llir_test_last_freed;
static int llir_test_track_malloc;
static void* llir_test_malloc(size_t size);
static void llir_test_free(void* ptr);
#define malloc llir_test_malloc
#define free llir_test_free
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
#undef free

static void* llir_test_malloc(size_t size) {
    if (llir_test_track_malloc) {
        llir_test_malloc_calls++;
        if (size == llir_test_fail_malloc_size) return NULL;
    }
    return malloc(size);
}

static void llir_test_free(void* ptr) {
    if (llir_test_track_malloc) {
        llir_test_free_calls++;
        llir_test_last_freed = ptr;
    }
    free(ptr);
}

static void llir_test_server_init(LlirEvServer* ev) {
    ev->max_queue = 1;
    ev->max_ingress = 1024U * 1024U;
    atomic_init(&ev->ingress_bytes, 0);
    ev->wake_r = -1;
    ev->wake_w = -1;
#ifdef __linux__
    ev->epfd = -1;
#endif
#ifdef _WIN32
    InitializeCriticalSection(&ev->mu);
    InitializeConditionVariable(&ev->cv_work);
#else
    pthread_mutex_init(&ev->mu, NULL);
    pthread_cond_init(&ev->cv_work, NULL);
#endif
}

static void llir_test_server_destroy(LlirEvServer* ev) {
#ifdef _WIN32
    DeleteCriticalSection(&ev->mu);
#else
    pthread_cond_destroy(&ev->cv_work);
    pthread_mutex_destroy(&ev->mu);
#endif
}

static int llir_test_transfer_complete_request(void) {
    static const char req[] = "GET / HTTP/1.1\r\nHost: test\r\nX-Request-Id: queue-test-42\r\nConnection: close\r\n\r\n";
    LlirEvServer ev = {0};
    llir_test_server_init(&ev);
    LlirEvConn* c = &ev.conns[0];
    c->sock = 7;
    c->in_buf = (char*)malloc(sizeof(req));
    if (!c->in_buf) return 10;
    memcpy(c->in_buf, req, sizeof(req));
    char* original = c->in_buf;
    c->in_cap = sizeof(req);
    atomic_store(&ev.ingress_bytes, c->in_cap);
    c->in_len = sizeof(req) - 1;

    llir_test_malloc_calls = 0;
    llir_test_fail_malloc_size = sizeof(req);
    llir_test_track_malloc = 1;
    int queued = llir_ev_enqueue_work(&ev, 0, sizeof(req) - 1);
    llir_test_track_malloc = 0;
    if (!queued) return 11;
    if (llir_test_malloc_calls != 0) return 12;
    if (c->in_buf != NULL || c->in_cap != 0 || c->in_len != 0) return 13;
    if (ev.work_q[0].raw_req != original || ev.work_q[0].req_len != sizeof(req) - 1) return 14;
    if (ev.work_q[0].raw_req_cap != sizeof(req)) return 18;
    if (strcmp(ev.work_q[0].req_id, "queue-test-42") != 0) return 15;
    if (memcmp(ev.work_q[0].raw_req, req, sizeof(req) - 1) != 0) return 16;
    if (ev.work_q[0].raw_req[sizeof(req) - 1] != '\0') return 17;

    free(ev.work_q[0].raw_req);
    llir_ev_ingress_release(&ev, ev.work_q[0].raw_req_cap);
    llir_test_server_destroy(&ev);
    return 0;
}

static int llir_test_copies_pipelined_remainder(void) {
    static const char req1[] = "GET /one HTTP/1.1\r\nHost: test\r\n\r\n";
    static const char req2[] = "GET /two HTTP/1.1\r\nHost: test\r\n\r\n";
    char both[sizeof(req1) + sizeof(req2) - 1];
    memcpy(both, req1, sizeof(req1) - 1);
    memcpy(both + sizeof(req1) - 1, req2, sizeof(req2));

    LlirEvServer ev = {0};
    llir_test_server_init(&ev);
    LlirEvConn* c = &ev.conns[0];
    c->sock = 7;
    c->in_buf = (char*)malloc(sizeof(both));
    if (!c->in_buf) return 20;
    memcpy(c->in_buf, both, sizeof(both));
    char* original = c->in_buf;
    c->in_cap = sizeof(both);
    atomic_store(&ev.ingress_bytes, c->in_cap);
    c->in_len = sizeof(both) - 1;

    llir_test_malloc_calls = 0;
    llir_test_fail_malloc_size = 0;
    llir_test_track_malloc = 1;
    int queued = llir_ev_enqueue_work(&ev, 0, sizeof(req1) - 1);
    llir_test_track_malloc = 0;
    if (!queued) return 21;
    if (llir_test_malloc_calls != 1) return 22;
    if (c->in_buf != original || c->in_len != sizeof(req2) - 1) return 23;
    if (memcmp(c->in_buf, req2, sizeof(req2) - 1) != 0) return 24;
    if (ev.work_q[0].raw_req == original || ev.work_q[0].req_len != sizeof(req1) - 1) return 25;
    if (ev.work_q[0].raw_req_cap != sizeof(req1)) return 27;
    if (atomic_load(&ev.ingress_bytes) != c->in_cap + ev.work_q[0].raw_req_cap) return 28;
    if (memcmp(ev.work_q[0].raw_req, req1, sizeof(req1) - 1) != 0) return 26;

    free(ev.work_q[0].raw_req);
    llir_ev_ingress_release(&ev, ev.work_q[0].raw_req_cap);
    free(c->in_buf);
    llir_ev_ingress_release(&ev, c->in_cap);
    llir_test_server_destroy(&ev);
    return 0;
}

static int llir_test_frees_transferred_buffer_when_queue_full(void) {
    static const char req[] = "GET / HTTP/1.1\r\nHost: test\r\n\r\n";
    LlirEvServer ev = {0};
    llir_test_server_init(&ev);
    ev.work_count = 1;
    LlirEvConn* c = &ev.conns[0];
    c->sock = 7;
    c->in_buf = (char*)malloc(sizeof(req));
    if (!c->in_buf) return 30;
    memcpy(c->in_buf, req, sizeof(req));
    char* original = c->in_buf;
    c->in_cap = sizeof(req);
    atomic_store(&ev.ingress_bytes, c->in_cap);
    c->in_len = sizeof(req) - 1;

    llir_test_malloc_calls = 0;
    llir_test_free_calls = 0;
    llir_test_last_freed = NULL;
    llir_test_fail_malloc_size = sizeof(req);
    llir_test_track_malloc = 1;
    int queued = llir_ev_enqueue_work(&ev, 0, sizeof(req) - 1);
    llir_test_track_malloc = 0;
    if (queued) return 31;
    if (llir_test_malloc_calls != 0) return 32;
    if (llir_test_free_calls != 1 || llir_test_last_freed != original) return 33;
    if (c->in_buf != NULL || c->in_cap != 0 || c->in_len != 0) return 34;
    if (atomic_load(&ev.ingress_bytes) != 0) return 35;

    llir_test_server_destroy(&ev);
    return 0;
}

int main(void) {
    int rc = llir_test_transfer_complete_request();
    if (rc) return rc;
    rc = llir_test_copies_pipelined_remainder();
    if (rc) return rc;
    rc = llir_test_frees_transferred_buffer_when_queue_full();
    if (rc) return rc;
    return 0;
}
"#;

    let out_dir = std::env::temp_dir().join(format!("llir_runtime_queue_{}", std::process::id()));
    fs::create_dir_all(&out_dir).expect("create isolated runtime queue test directory");
    let c_path = out_dir.join("runtime_queue_test.c");
    let exe_path = out_dir.join(if cfg!(windows) {
        "runtime_queue_test.exe"
    } else {
        "runtime_queue_test"
    });
    fs::write(&c_path, c_source).expect("write runtime queue C harness");

    let rt_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/rt");
    let compiler = if cfg!(windows) { "clang" } else { "gcc" };
    let mut cmd = Command::new(compiler);
    cmd.args([
        "-std=c11",
        "-Wall",
        "-Wextra",
        "-Wno-unused-function",
        "-Werror",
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

    let build = cmd
        .output()
        .expect("run strict C compiler for queue harness");
    assert!(
        build.status.success(),
        "strict C harness compile failed:\n{}\n{}",
        String::from_utf8_lossy(&build.stdout),
        String::from_utf8_lossy(&build.stderr)
    );
    let run = Command::new(&exe_path)
        .output()
        .expect("run ASan/UBSan queue harness");
    assert!(
        run.status.success(),
        "queue ownership harness exited {:?}:\n{}\n{}",
        run.status.code(),
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );
    fs::remove_dir_all(&out_dir).expect("remove isolated runtime queue test artifacts");
}
