use std::fs;
use std::process::Command;

#[test]
fn test_runtime_once_serializes_concurrent_initialization() {
    let temp = std::env::temp_dir().join(format!(
        "llir_runtime_once_{}_{}",
        std::process::id(),
        std::thread::current().name().unwrap_or("test")
    ));
    fs::create_dir_all(&temp).expect("create test directory");
    let source = temp.join("runtime_once.c");
    let binary = temp.join(if cfg!(windows) {
        "runtime_once.exe"
    } else {
        "runtime_once"
    });
    fs::write(
        &source,
        r#"
#define LLIR_OS_RUNTIME 1
#define LLIR_RT_EXPORT 1
#include "rt_prelude.h"

#define WORKER_COUNT 32
static atomic_int init_calls = ATOMIC_VAR_INIT(0);

static void initialize_once(void) {
    atomic_fetch_add_explicit(&init_calls, 1, memory_order_relaxed);
#ifdef _WIN32
    Sleep(25);
#else
    const struct timespec delay = {0, 25 * 1000 * 1000};
    (void)nanosleep(&delay, NULL);
#endif
}

LLIR_ONCE_DEFINE(test_once, initialize_once)

#ifdef _WIN32
static DWORD WINAPI run_once(void* unused) {
    (void)unused;
    return test_once_run() ? 0u : 1u;
}
#else
static void* run_once(void* unused) {
    (void)unused;
    return (void*)(uintptr_t)(test_once_run() ? 0u : 1u);
}
#endif

int main(void) {
#ifdef _WIN32
    HANDLE workers[WORKER_COUNT];
    for (int i = 0; i < WORKER_COUNT; ++i) {
        workers[i] = CreateThread(NULL, 0, run_once, NULL, 0, NULL);
        if (!workers[i]) return 10;
    }
    for (int i = 0; i < WORKER_COUNT; ++i) {
        DWORD result = 1;
        if (WaitForSingleObject(workers[i], INFINITE) != WAIT_OBJECT_0 ||
            !GetExitCodeThread(workers[i], &result) || result != 0) return 11;
        CloseHandle(workers[i]);
    }
#else
    pthread_t workers[WORKER_COUNT];
    for (int i = 0; i < WORKER_COUNT; ++i) {
        if (pthread_create(&workers[i], NULL, run_once, NULL) != 0) return 10;
    }
    for (int i = 0; i < WORKER_COUNT; ++i) {
        void* result = NULL;
        if (pthread_join(workers[i], &result) != 0 || (uintptr_t)result != 0) return 11;
    }
#endif
    for (int i = 0; i < 1000; ++i) {
        if (!test_once_run()) return 12;
    }
    return atomic_load_explicit(&init_calls, memory_order_relaxed) == 1 ? 0 : 13;
}
"#,
    )
    .expect("write C harness");

    let include = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/rt");
    let compiler = if cfg!(windows) { "clang" } else { "gcc" };
    let mut compile = Command::new(compiler);
    compile
        .arg("-std=c11")
        .arg("-Wall")
        .arg("-Wextra")
        .arg("-Werror")
        .arg("-O1")
        .arg("-g")
        .arg("-fsanitize=address,undefined")
        .arg("-I")
        .arg(include)
        .arg(&source)
        .arg("-o")
        .arg(&binary);
    if !cfg!(windows) {
        compile.arg("-pthread");
    }
    let output = compile.output().expect("run clang for once harness");
    assert!(
        output.status.success(),
        "strict C harness compilation failed:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );

    let output = Command::new(&binary).output().expect("run once harness");
    assert!(
        output.status.success(),
        "once harness failed: status={:?}, stdout={}, stderr={}",
        output.status.code(),
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let _ = fs::remove_dir_all(temp);
}
