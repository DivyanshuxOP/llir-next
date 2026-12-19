use llir_syntax::parser::parse;
use llirc::codegen::Compiler;
use std::fs;
use std::process::Command;

#[test]
fn concurrent_thread_spawns_keep_distinct_joinable_slots() {
    let prog = parse("").expect("parse empty program");
    let mut c_code = Compiler::emit_native_c(&prog).expect("emit native C");
    let harness = r#"
#ifndef _WIN32
#include <sched.h>
#endif
#define LLIR_TEST_SPAWNERS 64
static atomic_int llir_test_start = ATOMIC_VAR_INIT(0);
static atomic_int llir_test_spawners_ready = ATOMIC_VAR_INIT(0);
static atomic_int llir_test_workers_ready = ATOMIC_VAR_INIT(0);
static atomic_int llir_test_release_workers = ATOMIC_VAR_INIT(0);
static atomic_int llir_test_low_started = ATOMIC_VAR_INIT(0);
static atomic_int llir_test_release_low = ATOMIC_VAR_INIT(0);
static atomic_int llir_test_parent_go = ATOMIC_VAR_INIT(0);
static atomic_int llir_test_child_ran = ATOMIC_VAR_INIT(0);

static void llir_test_worker(void) {
    atomic_fetch_add_explicit(&llir_test_workers_ready, 1, memory_order_release);
    while (!atomic_load_explicit(&llir_test_release_workers, memory_order_acquire)) {
#ifdef _WIN32
        SwitchToThread();
#else
        sched_yield();
#endif
    }
}

static void llir_test_low_worker(void) {
    atomic_store_explicit(&llir_test_low_started, 1, memory_order_release);
    while (!atomic_load_explicit(&llir_test_release_low, memory_order_acquire)) {
#ifdef _WIN32
        SwitchToThread();
#else
        sched_yield();
#endif
    }
}

static void llir_test_child_worker(void) {
    atomic_store_explicit(&llir_test_child_ran, 1, memory_order_release);
}

static void llir_test_parent_worker(void) {
    while (!atomic_load_explicit(&llir_test_parent_go, memory_order_acquire)) {
#ifdef _WIN32
        SwitchToThread();
#else
        sched_yield();
#endif
    }
    llir_thread_spawn(llir_test_child_worker);
}

static void llir_test_wait_observer(void) {
    for (;;) {
        llir_threads_lock();
        int low_is_being_joined = g_llir_threads[0].active && g_llir_threads[0].joining;
        llir_threads_unlock();
        if (low_is_being_joined) break;
#ifdef _WIN32
        SwitchToThread();
#else
        sched_yield();
#endif
    }
    atomic_store_explicit(&llir_test_release_low, 1, memory_order_release);
    for (;;) {
        llir_threads_lock();
        int parent_is_being_joined = !g_llir_threads[0].active &&
            g_llir_threads[1].active && g_llir_threads[1].joining;
        llir_threads_unlock();
        if (parent_is_being_joined) break;
#ifdef _WIN32
        SwitchToThread();
#else
        sched_yield();
#endif
    }
    atomic_store_explicit(&llir_test_parent_go, 1, memory_order_release);
}

static atomic_int llir_test_self_wait_child_ran = 0;
static atomic_int llir_test_self_wait_parent_done = 0;

static void llir_test_self_wait_child(void) {
    atomic_store_explicit(&llir_test_self_wait_child_ran, 1, memory_order_release);
}

static void llir_test_self_wait_parent(void) {
    llir_thread_spawn(llir_test_self_wait_child);
    llir_wait_threads();
    atomic_store_explicit(&llir_test_self_wait_parent_done, 1, memory_order_release);
}

static int llir_test_worker_self_wait_does_not_deadlock(void) {
    llir_thread_spawn(llir_test_self_wait_parent);
    llir_wait_threads();
    if (!atomic_load_explicit(&llir_test_self_wait_child_ran, memory_order_acquire) ||
        !atomic_load_explicit(&llir_test_self_wait_parent_done, memory_order_acquire)) {
        return 15;
    }
    return 0;
}

static int llir_test_wait_includes_child_spawned_while_joining_parent(void) {
    llir_thread_spawn(llir_test_low_worker);
    while (!atomic_load_explicit(&llir_test_low_started, memory_order_acquire)) {
#ifdef _WIN32
        SwitchToThread();
#else
        sched_yield();
#endif
    }
    llir_thread_spawn(llir_test_parent_worker);
    llir_thread_spawn(llir_test_wait_observer);
    llir_wait_threads();

    int active_slots = 0;
    llir_threads_lock();
    for (int i = 0; i < LLIR_MAX_THREADS; ++i) active_slots += g_llir_threads[i].active != 0;
    llir_threads_unlock();
    if (active_slots != 0 || !atomic_load_explicit(&llir_test_child_ran, memory_order_acquire)) {
        llir_wait_threads();
        return 14;
    }
    return 0;
}

#ifdef _WIN32
static DWORD WINAPI llir_test_spawn_thread(void* unused) {
    (void)unused;
    atomic_fetch_add_explicit(&llir_test_spawners_ready, 1, memory_order_release);
    while (!atomic_load_explicit(&llir_test_start, memory_order_acquire)) SwitchToThread();
    llir_thread_spawn(llir_test_worker);
    return 0;
}
#else
static void* llir_test_spawn_thread(void* unused) {
    (void)unused;
    atomic_fetch_add_explicit(&llir_test_spawners_ready, 1, memory_order_release);
    while (!atomic_load_explicit(&llir_test_start, memory_order_acquire)) sched_yield();
    llir_thread_spawn(llir_test_worker);
    return NULL;
}
#endif

static int llir_test_concurrent_spawns(void) {
#ifdef _WIN32
    HANDLE starters[LLIR_TEST_SPAWNERS];
#else
    pthread_t starters[LLIR_TEST_SPAWNERS];
#endif
    for (int i = 0; i < LLIR_TEST_SPAWNERS; ++i) {
#ifdef _WIN32
        starters[i] = CreateThread(NULL, 0, llir_test_spawn_thread, NULL, 0, NULL);
        if (!starters[i]) return 10;
#else
        if (pthread_create(&starters[i], NULL, llir_test_spawn_thread, NULL) != 0) return 10;
#endif
    }
    while (atomic_load_explicit(&llir_test_spawners_ready, memory_order_acquire) != LLIR_TEST_SPAWNERS) {
#ifdef _WIN32
        SwitchToThread();
#else
        sched_yield();
#endif
    }
    atomic_store_explicit(&llir_test_start, 1, memory_order_release);
    for (int i = 0; i < LLIR_TEST_SPAWNERS; ++i) {
#ifdef _WIN32
        if (WaitForSingleObject(starters[i], INFINITE) != WAIT_OBJECT_0) return 11;
        CloseHandle(starters[i]);
#else
        if (pthread_join(starters[i], NULL) != 0) return 11;
#endif
    }

    int active_slots = 0;
    for (int i = 0; i < LLIR_MAX_THREADS; ++i) active_slots += g_llir_threads[i].active != 0;
    if (active_slots != LLIR_TEST_SPAWNERS) return 12;

    atomic_store_explicit(&llir_test_release_workers, 1, memory_order_release);
    llir_wait_threads();
    if (atomic_load_explicit(&llir_test_workers_ready, memory_order_acquire) != LLIR_TEST_SPAWNERS) {
        return 13;
    }
    int rc = llir_test_wait_includes_child_spawned_while_joining_parent();
    if (rc != 0) return rc;
    return llir_test_worker_self_wait_does_not_deadlock();
}

"#;
    let marker = "int main(int argc, char** argv) {\n";
    let pos = c_code.find(marker).expect("generated main marker");
    c_code.insert_str(pos, harness);
    let main_pos = c_code.find(marker).unwrap() + marker.len();
    c_code.insert_str(main_pos, "    return llir_test_concurrent_spawns();\n");

    let temp = std::env::temp_dir().join(format!("llir_thread_race_{}", std::process::id()));
    fs::create_dir_all(&temp).expect("create temp directory");
    let source = temp.join("thread_race.c");
    let binary = temp.join(if cfg!(windows) {
        "thread_race.exe"
    } else {
        "thread_race"
    });
    fs::write(&source, c_code).expect("write C harness");

    let compiler = if cfg!(windows) { "clang" } else { "gcc" };
    let mut compile = Command::new(compiler);
    compile
        .arg("-std=c11")
        .arg("-Wall")
        .arg("-Wextra")
        .arg("-Wno-unused-function")
        .arg("-Werror")
        .arg("-O1")
        .arg("-g")
        .arg("-fsanitize=address,undefined")
        .arg(&source)
        .arg("-o")
        .arg(&binary);
    if cfg!(windows) {
        compile.args(["-lws2_32", "-luser32", "-lgdi32"]);
    } else {
        compile.args(["-pthread", "-ldl"]);
    }
    let output = compile.output().expect("run C compiler");
    assert!(
        output.status.success(),
        "C harness compilation failed:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let mut child = Command::new(&binary)
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("spawn C harness");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let status = loop {
        if let Some(status) = child.try_wait().expect("poll C harness") {
            break status;
        }
        if std::time::Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("concurrent spawn harness timed out (possible deadlock)");
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    };
    let output = child.wait_with_output().expect("collect C harness output");
    assert!(
        status.success(),
        "concurrent spawn harness failed: status={:?}, stderr={}",
        status.code(),
        String::from_utf8_lossy(&output.stderr)
    );
    let _ = fs::remove_dir_all(temp);
}
