#include "rt_prelude.h"

#ifdef LLIR_OS_RUNTIME
#define LLIR_MAX_THREADS 256
typedef struct LlirThreadSlot {
    int active;
    int joining;
    atomic_int done;
#ifdef _WIN32
    HANDLE handle;
#else
    pthread_t handle;
#endif
} LlirThreadSlot;

LLIR_GLOBAL LlirThreadSlot g_llir_threads[LLIR_MAX_THREADS];

#ifdef _WIN32
static CRITICAL_SECTION g_llir_threads_cs;
static INIT_ONCE g_llir_threads_once = INIT_ONCE_STATIC_INIT;
static BOOL CALLBACK llir_init_threads_cs(PINIT_ONCE once, PVOID param, PVOID* ctx) {
    (void)once; (void)param; (void)ctx;
    InitializeCriticalSection(&g_llir_threads_cs);
    return TRUE;
}
static void llir_threads_lock(void) {
    InitOnceExecuteOnce(&g_llir_threads_once, llir_init_threads_cs, NULL, NULL);
    EnterCriticalSection(&g_llir_threads_cs);
}
static void llir_threads_unlock(void) {
    LeaveCriticalSection(&g_llir_threads_cs);
}
#else
static pthread_mutex_t g_llir_threads_mtx = PTHREAD_MUTEX_INITIALIZER;
static void llir_threads_lock(void) {
    pthread_mutex_lock(&g_llir_threads_mtx);
}
static void llir_threads_unlock(void) {
    pthread_mutex_unlock(&g_llir_threads_mtx);
}
#endif

typedef void (*LlirThreadFn)(void);
typedef struct LlirThreadCtx {
    LlirThreadFn fn;
    int slot;
} LlirThreadCtx;

#ifdef _WIN32
static DWORD WINAPI llir_win_thread_trampoline(LPVOID p) {
    LlirThreadCtx* ctx = (LlirThreadCtx*)p;
    LlirThreadFn fn = ctx->fn;
    int slot = ctx->slot;
    free(ctx);
    fn();
    llir_scratch_thread_cleanup();
    if (slot >= 0 && slot < LLIR_MAX_THREADS) {
        atomic_store_explicit(&g_llir_threads[slot].done, 1, memory_order_release);
    }
    return 0;
}
#else
static void* llir_posix_thread_trampoline(void* p) {
    LlirThreadCtx* ctx = (LlirThreadCtx*)p;
    LlirThreadFn fn = ctx->fn;
    int slot = ctx->slot;
    free(ctx);
    fn();
    llir_scratch_thread_cleanup();
    if (slot >= 0 && slot < LLIR_MAX_THREADS) {
        atomic_store_explicit(&g_llir_threads[slot].done, 1, memory_order_release);
    }
    return NULL;
}
#endif

static void llir_thread_reap_locked(void) {
    for (int i = 0; i < LLIR_MAX_THREADS; i++) {
        if (g_llir_threads[i].active && !g_llir_threads[i].joining &&
            atomic_load_explicit(&g_llir_threads[i].done, memory_order_acquire)) {
            g_llir_threads[i].joining = 1;
#ifdef _WIN32
            if (g_llir_threads[i].handle != NULL) {
                WaitForSingleObject(g_llir_threads[i].handle, INFINITE);
                CloseHandle(g_llir_threads[i].handle);
                g_llir_threads[i].handle = NULL;
            }
#else
            pthread_join(g_llir_threads[i].handle, NULL);
#endif
            g_llir_threads[i].active = 0;
            g_llir_threads[i].joining = 0;
            atomic_store_explicit(&g_llir_threads[i].done, 0, memory_order_relaxed);
        }
    }
}

LLIR_FN void llir_thread_reap_finished(void) {
    llir_threads_lock();
    llir_thread_reap_locked();
    llir_threads_unlock();
}

LLIR_FN void llir_thread_spawn(void (*fn)(void)) {
    if (!fn) {
        llir_set_err("invalid thread function");
        return;
    }
    llir_threads_lock();
    llir_thread_reap_locked();
    int slot = -1;
    for (int i = 0; i < LLIR_MAX_THREADS; i++) {
        if (!g_llir_threads[i].active) {
            slot = i;
            break;
        }
    }
    if (slot < 0) {
        llir_threads_unlock();
        llir_set_err("Thread pool limit (256) reached");
        return;
    }
    LlirThreadCtx* ctx = (LlirThreadCtx*)malloc(sizeof(LlirThreadCtx));
    if (!ctx) {
        llir_threads_unlock();
        llir_set_err("thread context allocation failed");
        return;
    }
    ctx->fn = fn;
    ctx->slot = slot;
    atomic_store_explicit(&g_llir_threads[slot].done, 0, memory_order_relaxed);
#ifdef _WIN32
    HANDLE ht = CreateThread(NULL, 0, llir_win_thread_trampoline, ctx, 0, NULL);
    if (ht != NULL) {
        g_llir_threads[slot].handle = ht;
        g_llir_threads[slot].active = 1;
    } else {
        free(ctx);
        llir_threads_unlock();
        llir_set_err("thread creation failed");
        return;
    }
#else
    pthread_t pt;
    if (pthread_create(&pt, NULL, llir_posix_thread_trampoline, ctx) == 0) {
        g_llir_threads[slot].handle = pt;
        g_llir_threads[slot].active = 1;
    } else {
        free(ctx);
        llir_threads_unlock();
        llir_set_err("thread creation failed");
        return;
    }
#endif
    llir_threads_unlock();
}

static int llir_slot_is_current_thread(const LlirThreadSlot* slot) {
#ifdef _WIN32
    return slot->handle != NULL && GetThreadId(slot->handle) == GetCurrentThreadId();
#else
    return pthread_equal(slot->handle, pthread_self());
#endif
}

LLIR_FN void llir_wait_threads(void) {
    for (;;) {
        for (int i = 0; i < LLIR_MAX_THREADS; i++) {
            for (;;) {
                llir_threads_lock();
                if (!g_llir_threads[i].active) {
                    llir_threads_unlock();
                    break;
                }
                if (llir_slot_is_current_thread(&g_llir_threads[i])) {
                    llir_threads_unlock();
                    break;
                }
                if (g_llir_threads[i].joining) {
                    llir_threads_unlock();
#ifdef _WIN32
                    SwitchToThread();
#else
                    sched_yield();
#endif
                    continue;
                }
                g_llir_threads[i].joining = 1;
                llir_threads_unlock();
#ifdef _WIN32
                if (g_llir_threads[i].handle != NULL) {
                    WaitForSingleObject(g_llir_threads[i].handle, INFINITE);
                    CloseHandle(g_llir_threads[i].handle);
                    g_llir_threads[i].handle = NULL;
                }
#else
                pthread_join(g_llir_threads[i].handle, NULL);
#endif
                llir_threads_lock();
                g_llir_threads[i].active = 0;
                g_llir_threads[i].joining = 0;
                atomic_store_explicit(&g_llir_threads[i].done, 0, memory_order_relaxed);
                llir_threads_unlock();
                break;
            }
        }

        llir_threads_lock();
        int any_active = 0;
        for (int i = 0; i < LLIR_MAX_THREADS; i++) {
            if (g_llir_threads[i].active && !llir_slot_is_current_thread(&g_llir_threads[i])) {
                any_active = 1;
                break;
            }
        }
        llir_threads_unlock();
        if (!any_active) break;
    }
}

LLIR_FN void llir_exit_cleanup(int last_sock, int client_sock) {
    llir_wait_threads();
#ifndef LLIR_NO_NET
    llir_sock_close(client_sock);
    llir_sock_close(last_sock);
#else
    (void)last_sock;
    (void)client_sock;
#endif
}

#endif /* LLIR_OS_RUNTIME */
