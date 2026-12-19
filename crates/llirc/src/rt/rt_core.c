#include "rt_prelude.h"
#ifndef _WIN32
#include <sched.h>
#endif

/* =========================================================================
 * 1. Tracked Arena Allocator (LlirArena) & Fast Bump Scratch (LlirScratch)
 * ========================================================================= */

struct LlirArena;
typedef struct LlirAllocHeader {
    _Alignas(max_align_t) struct LlirAllocHeader* prev;
    struct LlirAllocHeader* next;
    struct LlirArena* owner;
    size_t size;
} LlirAllocHeader;

typedef struct LlirArena {
    LlirAllocHeader* head;
    LlirAllocHeader* tail;
    size_t alloc_count;
    int atexit_registered;
} LlirArena;

#define LLIR_SLAB_MAGIC ((uintptr_t)0x534C414252455131ULL)
#define LLIR_REQ_INIT_BLOCK (16U * 1024U)
#define LLIR_REQ_GROW_BLOCK (64U * 1024U)
#define LLIR_REQ_LARGE_THRESH (32U * 1024U)
#define LLIR_REQ_DEFAULT_LIMIT (2U * 1024U * 1024U)

typedef struct LlirReqSlab {
    struct LlirReqSlab* next;
    size_t capacity;
    size_t used;
    _Alignas(max_align_t) unsigned char data[];
} LlirReqSlab;

typedef struct LlirReqArena {
    LlirReqSlab* head;
    LlirReqSlab* current;
    LlirAllocHeader* last_hdr;
    size_t total_used;
    size_t total_capacity;
    size_t allocation_count;
    size_t limit;
} LlirReqArena;

#define LLIR_SCRATCH_CAP (32U * 1024U)

typedef struct LlirScratch {
    unsigned char* buf;
    size_t used;
    size_t cap;
} LlirScratch;

LLIR_GLOBAL LlirArena g_llir_arena = {NULL, NULL, 0, 0};
static atomic_int g_llir_atexit_ready = ATOMIC_VAR_INIT(0);
LLIR_GLOBAL int g_llir_argc = 0;
LLIR_GLOBAL char** g_llir_argv = NULL;
LLIR_GLOBAL atomic_int g_llir_struct_workers_started = ATOMIC_VAR_INIT(0);
#ifdef _WIN32
LLIR_GLOBAL CRITICAL_SECTION g_llir_arena_cs;
LLIR_GLOBAL INIT_ONCE g_llir_arena_once = INIT_ONCE_STATIC_INIT;
static BOOL CALLBACK llir_init_arena_cs(PINIT_ONCE once, PVOID param, PVOID* ctx) {
    (void)once; (void)param; (void)ctx;
    InitializeCriticalSection(&g_llir_arena_cs);
    return TRUE;
}
#else
LLIR_GLOBAL pthread_mutex_t g_llir_arena_mtx = PTHREAD_MUTEX_INITIALIZER;
#endif
LLIR_GLOBAL _Thread_local LlirArena g_llir_scratch_overflow = {NULL, NULL, 0, 0};
LLIR_GLOBAL _Thread_local LlirReqArena g_llir_req_arena_storage = {NULL, NULL, NULL, 0, 0, 0, 0};
LLIR_GLOBAL _Thread_local LlirReqArena* g_llir_req_arena = NULL;
LLIR_GLOBAL atomic_uint_fast64_t g_llir_stat_arena_allocs = 0;
LLIR_GLOBAL atomic_uint_fast64_t g_llir_stat_arena_bytes = 0;
LLIR_GLOBAL atomic_uint_fast64_t g_llir_stat_req_slabs = 0;
LLIR_GLOBAL atomic_uint_fast64_t g_llir_stat_req_resets = 0;
LLIR_GLOBAL atomic_uint_fast64_t g_llir_stat_req_trimmed = 0;
LLIR_GLOBAL atomic_uint_fast64_t g_llir_stat_scratch_resets = 0;
LLIR_GLOBAL _Thread_local LlirScratch g_llir_scratch = {NULL, 0, 0};

static LlirVal llir_dynmap_get_raw(const LlirDynMap* dm, const char* key);
static int llir_struct_key(size_t field_idx, char* out, size_t out_cap);

LLIR_FN void llir_lock_arena(void) {
#ifdef _WIN32
    InitOnceExecuteOnce(&g_llir_arena_once, llir_init_arena_cs, NULL, NULL);
    EnterCriticalSection(&g_llir_arena_cs);
#else
    pthread_mutex_lock(&g_llir_arena_mtx);
#endif
}

LLIR_FN void llir_unlock_arena(void) {
#ifdef _WIN32
    LeaveCriticalSection(&g_llir_arena_cs);
#else
    pthread_mutex_unlock(&g_llir_arena_mtx);
#endif
}

LLIR_FN void llir_arena_cleanup(LlirArena* arena) {
    if (!arena) {
        return;
    }
    LlirAllocHeader* cur = arena->head;
    while (cur != NULL) {
        LlirAllocHeader* next = cur->next;
        free(cur);
        cur = next;
    }
    arena->head = NULL;
    arena->tail = NULL;
    arena->alloc_count = 0;
}

LLIR_FN void llir_req_arena_cleanup(LlirReqArena* ra) {
    if (!ra) return;
    LlirReqSlab* s = ra->head;
    while (s != NULL) {
        LlirReqSlab* nxt = s->next;
        free(s);
        s = nxt;
    }
    ra->head = NULL;
    ra->current = NULL;
    ra->last_hdr = NULL;
    ra->total_used = 0;
    ra->total_capacity = 0;
    ra->allocation_count = 0;
}

static atomic_size_t g_llir_req_memory_limit_cached = 0;

LLIR_FN size_t llir_req_memory_limit(void) {
    size_t cached = atomic_load_explicit(&g_llir_req_memory_limit_cached, memory_order_relaxed);
    if (cached != 0U) return cached;
    size_t limit = LLIR_REQ_DEFAULT_LIMIT;
    const char* env = getenv("LLIR_REQ_MEMORY_LIMIT");
    if (env && env[0] >= '1' && env[0] <= '9') {
        size_t v = (size_t)strtoull(env, NULL, 10);
        if (v >= 65536U && v <= 512U * 1024U * 1024U) limit = v;
    }
    atomic_store_explicit(&g_llir_req_memory_limit_cached, limit, memory_order_relaxed);
    return limit;
}

LLIR_FN int llir_req_arena_owns(const LlirReqArena* ra, const void* ptr) {
    if (!ra || !ptr) return 0;
    uintptr_t p = (uintptr_t)ptr;
    for (const LlirReqSlab* s = ra->head; s != NULL; s = s->next) {
        uintptr_t lo = (uintptr_t)s->data;
        uintptr_t hi = lo + s->used;
        if (p >= lo && p < hi) return 1;
    }
    return 0;
}

LLIR_FN int llir_scratch_owns(const void* ptr) {
    if (!ptr) return 0;
    uintptr_t p = (uintptr_t)ptr;
    if (g_llir_scratch.buf != NULL) {
        uintptr_t lo = (uintptr_t)g_llir_scratch.buf;
        uintptr_t hi = lo + g_llir_scratch.cap;
        if (p >= lo && p < hi) return 1;
    }
    for (const LlirAllocHeader* h = g_llir_scratch_overflow.head; h != NULL; h = h->next) {
        uintptr_t lo = (uintptr_t)(h + 1);
        uintptr_t hi = lo + h->size;
        if (p >= lo && p < hi) return 1;
    }
    return 0;
}

LLIR_FN void llir_scratch_reset(void) {
    atomic_fetch_add_explicit(&g_llir_stat_scratch_resets, 1, memory_order_relaxed);
    g_llir_scratch.used = 0;
    if (g_llir_scratch_overflow.head != NULL) {
        llir_arena_cleanup(&g_llir_scratch_overflow);
    }
}

LLIR_FN void llir_req_arena_enter(void) {
    if (g_llir_req_arena_storage.head != NULL) {
        llir_req_arena_cleanup(&g_llir_req_arena_storage);
    }
    g_llir_req_arena_storage.limit = llir_req_memory_limit();
    g_llir_req_arena = &g_llir_req_arena_storage;
}

LLIR_FN void llir_req_arena_reset(void) {
    atomic_fetch_add_explicit(&g_llir_stat_req_resets, 1, memory_order_relaxed);
    LlirReqArena* ra = &g_llir_req_arena_storage;
    LlirReqSlab* s = ra->head;
    if (!s) return;
    LlirReqSlab* kept = NULL;
    while (s != NULL) {
        LlirReqSlab* nxt = s->next;
        if (!kept && s->capacity <= LLIR_REQ_INIT_BLOCK) {
            kept = s;
        } else {
            atomic_fetch_add_explicit(&g_llir_stat_req_trimmed, 1, memory_order_relaxed);
            free(s);
        }
        s = nxt;
    }
    if (kept) {
        kept->next = NULL;
        kept->used = 0;
        ra->head = kept;
        ra->current = kept;
        ra->total_capacity = kept->capacity;
    } else {
        ra->head = NULL;
        ra->current = NULL;
        ra->total_capacity = 0;
    }
    ra->last_hdr = NULL;
    ra->total_used = 0;
    ra->allocation_count = 0;
    g_llir_req_arena = ra;
}

LLIR_FN void llir_req_arena_leave(void) {
    g_llir_req_arena = NULL;
    if (g_llir_req_arena_storage.head != NULL) {
        llir_req_arena_cleanup(&g_llir_req_arena_storage);
    }
}

LLIR_FN void* llir_req_arena_alloc(LlirReqArena* ra, size_t size) {
    if (!ra) return NULL;
    size_t actual_size = (size == 0) ? 1 : size;
    size_t align = sizeof(max_align_t);
    if (actual_size > SIZE_MAX - sizeof(LlirAllocHeader) - align) return NULL;
    size_t raw = sizeof(LlirAllocHeader) + actual_size;
    size_t aligned = (raw + (align - 1)) & ~(align - 1);

    size_t lim = ra->limit > 0 ? ra->limit : LLIR_REQ_DEFAULT_LIMIT;
    if (aligned > lim || ra->total_used > lim - aligned) {
        return NULL;
    }

    LlirReqSlab* target = NULL;
    if (aligned <= LLIR_REQ_LARGE_THRESH && ra->current &&
        ra->current->used <= ra->current->capacity &&
        aligned <= ra->current->capacity - ra->current->used) {
        target = ra->current;
    } else {
        size_t cap = (aligned > LLIR_REQ_LARGE_THRESH)
            ? aligned
            : (ra->head == NULL ? LLIR_REQ_INIT_BLOCK : LLIR_REQ_GROW_BLOCK);
        if (cap < aligned) cap = aligned;
        if (cap > SIZE_MAX - sizeof(LlirReqSlab)) return NULL;
        LlirReqSlab* s = (LlirReqSlab*)malloc(sizeof(LlirReqSlab) + cap);
        if (!s) return NULL;
        atomic_fetch_add_explicit(&g_llir_stat_req_slabs, 1, memory_order_relaxed);
        s->next = ra->head;
        s->capacity = cap;
        s->used = 0;
        ra->head = s;
        ra->total_capacity += cap;
        if (aligned <= LLIR_REQ_LARGE_THRESH || ra->current == NULL) {
            ra->current = s;
        }
        target = s;
    }

    LlirAllocHeader* hdr = (LlirAllocHeader*)(target->data + target->used);
    target->used += aligned;
    ra->total_used += aligned;
    ra->allocation_count++;
    hdr->prev = NULL;
    hdr->next = NULL;
    hdr->owner = (LlirArena*)LLIR_SLAB_MAGIC;
    hdr->size = actual_size;
    ra->last_hdr = hdr;
    void* user_ptr = (void*)(hdr + 1);
    memset(user_ptr, 0, actual_size);
    return user_ptr;
}

LLIR_FN void* llir_req_arena_realloc(LlirReqArena* ra, void* ptr, size_t new_size) {
    if (!ra) return NULL;
    if (!ptr) return llir_req_arena_alloc(ra, new_size);
    LlirAllocHeader* old_hdr = ((LlirAllocHeader*)ptr) - 1;
    size_t old_size = old_hdr->size;
    size_t actual_size = (new_size == 0) ? 1 : new_size;
    if (actual_size <= old_size) {
        old_hdr->size = actual_size;
        return ptr;
    }
    size_t align = sizeof(max_align_t);
    if (actual_size <= SIZE_MAX - sizeof(LlirAllocHeader) - align &&
        old_hdr == ra->last_hdr && ra->current != NULL) {
        size_t old_raw = sizeof(LlirAllocHeader) + old_size;
        size_t old_aligned = (old_raw + (align - 1)) & ~(align - 1);
        size_t new_raw = sizeof(LlirAllocHeader) + actual_size;
        size_t new_aligned = (new_raw + (align - 1)) & ~(align - 1);
        size_t delta = new_aligned - old_aligned;
        size_t lim = ra->limit > 0 ? ra->limit : LLIR_REQ_DEFAULT_LIMIT;
        if ((unsigned char*)old_hdr + old_aligned == ra->current->data + ra->current->used &&
            delta <= ra->current->capacity - ra->current->used &&
            delta <= lim &&
            ra->total_used <= lim - delta) {
            ra->current->used += delta;
            ra->total_used += delta;
            memset((unsigned char*)ptr + old_size, 0, actual_size - old_size);
            old_hdr->size = actual_size;
            return ptr;
        }
    }
    void* np = llir_req_arena_alloc(ra, actual_size);
    if (!np) return NULL;
    memcpy(np, ptr, old_size);
    return np;
}

LLIR_FN void llir_scratch_thread_cleanup(void) {
#ifndef LLIR_NO_NET
    llir_http_thread_cleanup();
#endif
    llir_req_arena_leave();
    llir_scratch_reset();
    if (g_llir_scratch.buf != NULL) {
        free(g_llir_scratch.buf);
        g_llir_scratch.buf = NULL;
        g_llir_scratch.cap = 0;
    }
}

LLIR_FN void llir_cleanup(void) {
    const char* stats_env = getenv("LLIR_ALLOC_STATS");
    if (stats_env && stats_env[0] == '1') {
        fprintf(stderr,
            "LLIR_ALLOC_STATS arena_allocs=%llu arena_bytes=%llu req_slabs=%llu req_resets=%llu req_trimmed=%llu scratch_resets=%llu\n",
            (unsigned long long)atomic_load_explicit(&g_llir_stat_arena_allocs, memory_order_relaxed),
            (unsigned long long)atomic_load_explicit(&g_llir_stat_arena_bytes, memory_order_relaxed),
            (unsigned long long)atomic_load_explicit(&g_llir_stat_req_slabs, memory_order_relaxed),
            (unsigned long long)atomic_load_explicit(&g_llir_stat_req_resets, memory_order_relaxed),
            (unsigned long long)atomic_load_explicit(&g_llir_stat_req_trimmed, memory_order_relaxed),
            (unsigned long long)atomic_load_explicit(&g_llir_stat_scratch_resets, memory_order_relaxed));
    }
    llir_scratch_thread_cleanup();
    llir_lock_arena();
    llir_arena_cleanup(&g_llir_arena);
    llir_unlock_arena();
}

LLIR_FN void llir_args_set(int argc, char** argv) {
    g_llir_argc = (argc > 0 && argv) ? argc : 0;
    g_llir_argv = g_llir_argc ? argv : NULL;
}

LLIR_FN int llir_arg_count(void) {
    return g_llir_argc;
}

LLIR_FN const char* llir_arg_get(int idx) {
    if (idx < 0 || idx >= g_llir_argc || !g_llir_argv || !g_llir_argv[idx]) return "";
    return g_llir_argv[idx];
}

LLIR_FN void llir_ensure_atexit(LlirArena* arena) {
    if (arena == &g_llir_arena && !arena->atexit_registered) {
        arena->atexit_registered = 1;
        atexit(llir_cleanup);
        atomic_store_explicit(&g_llir_atexit_ready, 1, memory_order_release);
    }
}

LLIR_FN void* llir_arena_alloc_nolock(LlirArena* arena, size_t size) {
    if (!arena) {
        return NULL;
    }
    llir_ensure_atexit(arena);

    size_t actual_size = (size == 0) ? 1 : size;
    if (actual_size > SIZE_MAX - sizeof(LlirAllocHeader)) {
        return NULL;
    }

    LlirAllocHeader* hdr = (LlirAllocHeader*)calloc(1, sizeof(LlirAllocHeader) + actual_size);
    if (!hdr) {
        return NULL;
    }
    atomic_fetch_add_explicit(&g_llir_stat_arena_allocs, 1, memory_order_relaxed);
    atomic_fetch_add_explicit(&g_llir_stat_arena_bytes, (uint64_t)actual_size, memory_order_relaxed);

    hdr->prev = arena->tail;
    hdr->next = NULL;
    hdr->owner = arena;
    hdr->size = actual_size;

    if (arena->tail != NULL) {
        arena->tail->next = hdr;
    } else {
        arena->head = hdr;
    }
    arena->tail = hdr;
    arena->alloc_count++;

    return (void*)(hdr + 1);
}

LLIR_FN void* llir_arena_alloc(LlirArena* arena, size_t size) {
    if (arena == &g_llir_arena) {
        llir_lock_arena();
        void* p = llir_arena_alloc_nolock(arena, size);
        llir_unlock_arena();
        return p;
    }
    return llir_arena_alloc_nolock(arena, size);
}

LLIR_FN void* llir_arena_realloc_nolock(LlirArena* arena, void* ptr, size_t new_size) {
    if (!arena) {
        return NULL;
    }
    if (!ptr) {
        return llir_arena_alloc_nolock(arena, new_size);
    }

    size_t actual_size = (new_size == 0) ? 1 : new_size;
    if (actual_size > SIZE_MAX - sizeof(LlirAllocHeader)) {
        return NULL;
    }

    LlirAllocHeader* old_hdr = ((LlirAllocHeader*)ptr) - 1;
    size_t old_size = old_hdr->size;

    LlirAllocHeader* new_hdr = (LlirAllocHeader*)realloc(old_hdr, sizeof(LlirAllocHeader) + actual_size);
    if (!new_hdr) {
        return NULL;
    }

    if (new_hdr != old_hdr) {
        if (new_hdr->prev != NULL) {
            new_hdr->prev->next = new_hdr;
        } else {
            arena->head = new_hdr;
        }
        if (new_hdr->next != NULL) {
            new_hdr->next->prev = new_hdr;
        } else {
            arena->tail = new_hdr;
        }
    }

    if (actual_size > old_size) {
        memset((char*)(new_hdr + 1) + old_size, 0, actual_size - old_size);
    }
    new_hdr->size = actual_size;
    return (void*)(new_hdr + 1);
}

LLIR_FN void* llir_arena_realloc(LlirArena* arena, void* ptr, size_t new_size) {
    if (arena == &g_llir_arena) {
        llir_lock_arena();
        void* p = llir_arena_realloc_nolock(arena, ptr, new_size);
        llir_unlock_arena();
        return p;
    }
    return llir_arena_realloc_nolock(arena, ptr, new_size);
}

LLIR_FN void llir_arena_free(LlirArena* arena, void* ptr) {
    if (!arena || !ptr) {
        return;
    }
    if (arena == &g_llir_arena) {
        llir_lock_arena();
    }
    LlirAllocHeader* hdr = ((LlirAllocHeader*)ptr) - 1;
    if (hdr->prev != NULL) {
        hdr->prev->next = hdr->next;
    } else {
        arena->head = hdr->next;
    }
    if (hdr->next != NULL) {
        hdr->next->prev = hdr->prev;
    } else {
        arena->tail = hdr->prev;
    }
    if (arena->alloc_count > 0) {
        arena->alloc_count--;
    }
    free(hdr);
    if (arena == &g_llir_arena) {
        llir_unlock_arena();
    }
}

#ifdef LLIR_RUNTIME_COUNTERS
static _Atomic uint64_t g_llir_cnt_alloc_calls = 0;
static _Atomic uint64_t g_llir_cnt_alloc_bytes = 0;
static _Atomic uint64_t g_llir_cnt_realloc_calls = 0;
static _Atomic uint64_t g_llir_cnt_free_calls = 0;
static _Atomic uint64_t g_llir_cnt_slab_alloc_calls = 0;
static _Atomic uint64_t g_llir_cnt_slab_alloc_bytes = 0;

LLIR_FN void llir_rt_counters_reset(void) {
    atomic_store_explicit(&g_llir_cnt_alloc_calls, 0, memory_order_relaxed);
    atomic_store_explicit(&g_llir_cnt_alloc_bytes, 0, memory_order_relaxed);
    atomic_store_explicit(&g_llir_cnt_realloc_calls, 0, memory_order_relaxed);
    atomic_store_explicit(&g_llir_cnt_free_calls, 0, memory_order_relaxed);
    atomic_store_explicit(&g_llir_cnt_slab_alloc_calls, 0, memory_order_relaxed);
    atomic_store_explicit(&g_llir_cnt_slab_alloc_bytes, 0, memory_order_relaxed);
}

LLIR_FN void llir_rt_counters_print_json(FILE* out) {
    if (!out) return;
    fprintf(
        out,
        "{\"alloc_calls\":%llu,\"alloc_bytes\":%llu,\"realloc_calls\":%llu,"
        "\"free_calls\":%llu,\"slab_alloc_calls\":%llu,\"slab_alloc_bytes\":%llu}\n",
        (unsigned long long)atomic_load_explicit(&g_llir_cnt_alloc_calls, memory_order_relaxed),
        (unsigned long long)atomic_load_explicit(&g_llir_cnt_alloc_bytes, memory_order_relaxed),
        (unsigned long long)atomic_load_explicit(&g_llir_cnt_realloc_calls, memory_order_relaxed),
        (unsigned long long)atomic_load_explicit(&g_llir_cnt_free_calls, memory_order_relaxed),
        (unsigned long long)atomic_load_explicit(&g_llir_cnt_slab_alloc_calls, memory_order_relaxed),
        (unsigned long long)atomic_load_explicit(&g_llir_cnt_slab_alloc_bytes, memory_order_relaxed));
}
#endif

LLIR_FN void* llir_alloc(size_t size) {
#ifdef LLIR_RUNTIME_COUNTERS
    atomic_fetch_add_explicit(&g_llir_cnt_alloc_calls, 1, memory_order_relaxed);
    atomic_fetch_add_explicit(&g_llir_cnt_alloc_bytes, (uint64_t)size, memory_order_relaxed);
#endif
    if (g_llir_req_arena != NULL) {
#ifdef LLIR_RUNTIME_COUNTERS
        atomic_fetch_add_explicit(&g_llir_cnt_slab_alloc_calls, 1, memory_order_relaxed);
        atomic_fetch_add_explicit(&g_llir_cnt_slab_alloc_bytes, (uint64_t)size, memory_order_relaxed);
#endif
        return llir_req_arena_alloc(g_llir_req_arena, size);
    }
    return llir_arena_alloc(&g_llir_arena, size);
}

LLIR_FN void* llir_realloc(void* ptr, size_t new_size) {
    if (!ptr) {
        return llir_alloc(new_size);
    }
#ifdef LLIR_RUNTIME_COUNTERS
    atomic_fetch_add_explicit(&g_llir_cnt_realloc_calls, 1, memory_order_relaxed);
#endif
    LlirAllocHeader* hdr = ((LlirAllocHeader*)ptr) - 1;
    if ((uintptr_t)hdr->owner == LLIR_SLAB_MAGIC) {
        if (g_llir_req_arena != NULL) {
            return llir_req_arena_realloc(g_llir_req_arena, ptr, new_size);
        }
        return NULL;
    }
    LlirArena* owner = hdr->owner ? hdr->owner : &g_llir_arena;
    return llir_arena_realloc(owner, ptr, new_size);
}

LLIR_FN void llir_free(void* ptr) {
    if (!ptr) {
        return;
    }
#ifdef LLIR_RUNTIME_COUNTERS
    atomic_fetch_add_explicit(&g_llir_cnt_free_calls, 1, memory_order_relaxed);
#endif
    LlirAllocHeader* hdr = ((LlirAllocHeader*)ptr) - 1;
    if ((uintptr_t)hdr->owner == LLIR_SLAB_MAGIC) {
        return; /* Request slab allocations are reclaimed in bulk on leave */
    }
    LlirArena* owner = hdr->owner ? hdr->owner : &g_llir_arena;
    llir_arena_free(owner, ptr);
}

LLIR_FN void* llir_scratch_alloc(size_t size) {
    if (!atomic_load_explicit(&g_llir_atexit_ready, memory_order_acquire)) {
        llir_lock_arena();
        llir_ensure_atexit(&g_llir_arena);
        llir_unlock_arena();
    }
    size_t actual_size = (size == 0) ? 1 : size;
    if (g_llir_scratch.buf == NULL) {
        g_llir_scratch.buf = (unsigned char*)malloc(LLIR_SCRATCH_CAP);
        if (g_llir_scratch.buf != NULL) {
            g_llir_scratch.cap = LLIR_SCRATCH_CAP;
            g_llir_scratch.used = 0;
        }
    }
    if (g_llir_scratch.buf != NULL) {
        size_t align = sizeof(max_align_t);
        size_t aligned = (g_llir_scratch.used + (align - 1)) & ~(align - 1);
        if (actual_size <= g_llir_scratch.cap && aligned <= g_llir_scratch.cap - actual_size) {
            void* p = g_llir_scratch.buf + aligned;
            memset(p, 0, actual_size);
            g_llir_scratch.used = aligned + actual_size;
            return p;
        }
    }
    return llir_arena_alloc(&g_llir_scratch_overflow, actual_size);
}

LLIR_FN char* llir_strndup(const char* s, size_t n) {
    if (!s) {
        return NULL;
    }
    size_t len = 0;
    while (len < n && s[len] != '\0') {
        len++;
    }
    char* out = (char*)llir_alloc(len + 1);
    if (!out) {
        return NULL;
    }
    if (len > 0) {
        memcpy(out, s, len);
    }
    out[len] = '\0';
    return out;
}

LLIR_FN char* llir_scratch_strndup(const char* s, size_t n) {
    if (!s) {
        return NULL;
    }
    size_t len = 0;
    while (len < n && s[len] != '\0') {
        len++;
    }
    char* out = (char*)llir_scratch_alloc(len + 1);
    if (!out) {
        return NULL;
    }
    if (len > 0) {
        memcpy(out, s, len);
    }
    out[len] = '\0';
    return out;
}

LLIR_FN char* llir_strdup(const char* s) {
    if (!s) {
        return NULL;
    }
    size_t len = strlen(s);
    char* out = (char*)llir_alloc(len + 1);
    if (!out) {
        return NULL;
    }
    memcpy(out, s, len + 1);
    return out;
}

LLIR_FN void llir_str_assign(const char** var, char** owned_slot, const char* val) {
    const char* src = val ? val : "";
    if (*var == src && *owned_slot == src) {
        return;
    }
    char* copy = llir_strdup(src);
    if (!copy) {
        return;
    }
    if (*owned_slot != NULL) {
        llir_free(*owned_slot);
    }
    *owned_slot = g_llir_req_arena ? NULL : copy;
    *var = copy;
}

/* Only accepts the fresh buffer from an owned file or KV read. */
LLIR_FN void llir_str_take_read(const char** var, char** owned_slot, char* read) {
    if (*owned_slot) llir_free(*owned_slot);
    *owned_slot = read;
    *var = read ? read : "";
}

/* =========================================================================
 * 2. Dynamic Strings
 * ========================================================================= */

LLIR_FN size_t llir_str_len(const char* s) {
    return s ? strlen(s) : 0;
}

LLIR_FN char* llir_str_concat(const char* a, const char* b) {
    size_t la = a ? strlen(a) : 0;
    size_t lb = b ? strlen(b) : 0;
    if (la == SIZE_MAX || lb > SIZE_MAX - la - 1) {
        return NULL;
    }
    char* out = (char*)llir_scratch_alloc(la + lb + 1);
    if (!out) {
        return NULL;
    }
    if (la > 0) {
        memcpy(out, a, la);
    }
    if (lb > 0) {
        memcpy(out + la, b, lb);
    }
    out[la + lb] = '\0';
    return out;
}

LLIR_FN char* llir_str_concat_many(size_t count, const char* const* parts) {
    size_t total = 0;
    for (size_t i = 0; i < count; i++) {
        size_t len = llir_str_len(parts[i]);
        if (len > SIZE_MAX - total - 1) return NULL;
        total += len;
    }
    char* out = (char*)llir_scratch_alloc(total + 1);
    if (!out) return NULL;
    size_t offset = 0;
    for (size_t i = 0; i < count; i++) {
        size_t len = llir_str_len(parts[i]);
        if (len) memcpy(out + offset, parts[i], len);
        offset += len;
    }
    out[offset] = 0;
    return out;
}

LLIR_FN int llir_str_eq(const char* a, const char* b) {
    if (a == b) {
        return 1;
    }
    if (!a || !b) {
        return 0;
    }
    return strcmp(a, b) == 0 ? 1 : 0;
}

/*
 * Constant-time with respect to equal-length contents. Length is public and
 * mismatched lengths return early; for MAC/digest checks, compare fixed-size
 * values of the same length. NULL is treated as an empty string.
 */
LLIR_FN int llir_str_eq_ct(const char* a, const char* b) {
    const unsigned char* ua = (const unsigned char*)(a ? a : "");
    const unsigned char* ub = (const unsigned char*)(b ? b : "");
    size_t len_a = strlen((const char*)ua);
    size_t len_b = strlen((const char*)ub);
    if (len_a != len_b) return 0;

    volatile unsigned int diff = 0;
    for (size_t i = 0; i < len_a; i++) {
        diff |= (unsigned int)(ua[i] ^ ub[i]);
    }
    return diff == 0 ? 1 : 0;
}

LLIR_FN int llir_str_contains(const char* haystack, const char* needle) {
    if (!haystack || !needle) {
        return 0;
    }
    if (needle[0] == '\0') {
        return 1;
    }
    return strstr(haystack, needle) != NULL ? 1 : 0;
}

LLIR_FN char* llir_int_to_str(int val) {
    char buf[32];
    snprintf(buf, sizeof(buf), "%d", val);
    size_t len = strlen(buf);
    char* out = (char*)llir_scratch_alloc(len + 1);
    if (!out) {
        return NULL;
    }
    memcpy(out, buf, len + 1);
    return out;
}

/* =========================================================================
 * 3. Dynamic Vectors (LlirVec)
 * ========================================================================= */

#ifndef LLIR_RT_EXPORT
typedef struct LlirVec {
    int64_t* data;
    size_t len;
    size_t cap;
} LlirVec;
#endif

LLIR_FN LlirVec* llir_vec_new(void) {
    LlirVec* v = (LlirVec*)llir_alloc(sizeof(LlirVec));
    if (!v) {
        return NULL;
    }
    v->cap = 8;
    v->len = 0;
    v->data = (int64_t*)llir_alloc(v->cap * sizeof(int64_t));
    if (!v->data) {
        llir_free(v);
        return NULL;
    }
    return v;
}

LLIR_FN int llir_vec_push(LlirVec* v, int64_t val) {
    if (!v) {
        return 0;
    }
    if (v->len >= v->cap) {
        size_t new_cap = (v->cap > 0) ? (v->cap * 2) : 8;
        if (new_cap < v->cap || new_cap > SIZE_MAX / sizeof(int64_t)) {
            return 0;
        }
        int64_t* new_data = (int64_t*)llir_realloc(v->data, new_cap * sizeof(int64_t));
        if (!new_data) {
            return 0;
        }
        v->data = new_data;
        v->cap = new_cap;
    }
    v->data[v->len++] = val;
    return 1;
}

LLIR_FN int64_t llir_vec_get(const LlirVec* v, size_t idx) {
    if (!v || idx >= v->len) {
        return 0;
    }
    return v->data[idx];
}

LLIR_FN int llir_vec_set(LlirVec* v, size_t idx, int64_t val) {
    if (!v || idx >= v->len) {
        return 0;
    }
    v->data[idx] = val;
    return 1;
}

LLIR_FN size_t llir_vec_len(const LlirVec* v) {
    return v ? v->len : 0;
}

/* =========================================================================
 * 4. String Key-Value HashMap (LlirMap)
 * ========================================================================= */

#ifndef LLIR_RT_EXPORT
typedef struct LlirMapEntry {
    char* key;
    char* val;
    uint64_t hash;
    struct LlirMapEntry* next;
} LlirMapEntry;

typedef struct LlirMap {
    LlirMapEntry** buckets;
    size_t cap;
    size_t len;
} LlirMap;
#endif

LLIR_FN uint64_t llir_fnv1a_hash(const char* key) {
    uint64_t h = 14695981039346656037ULL;
    const unsigned char* p = (const unsigned char*)key;
    while (*p != '\0') {
        h ^= (uint64_t)(*p++);
        h *= 1099511628211ULL;
    }
    return h;
}

LLIR_FN LlirMap* llir_map_new(void) {
    LlirMap* m = (LlirMap*)llir_alloc(sizeof(LlirMap));
    if (!m) {
        return NULL;
    }
    m->cap = 16;
    m->len = 0;
    m->buckets = (LlirMapEntry**)llir_alloc(m->cap * sizeof(LlirMapEntry*));
    if (!m->buckets) {
        llir_free(m);
        return NULL;
    }
    return m;
}

LLIR_FN int llir_map_rehash(LlirMap* m, size_t new_cap) {
    if (!m || new_cap == 0 || new_cap > SIZE_MAX / sizeof(LlirMapEntry*)) {
        return 0;
    }
    LlirMapEntry** new_buckets = (LlirMapEntry**)llir_alloc(new_cap * sizeof(LlirMapEntry*));
    if (!new_buckets) {
        return 0;
    }
    for (size_t i = 0; i < m->cap; i++) {
        LlirMapEntry* e = m->buckets[i];
        while (e != NULL) {
            LlirMapEntry* next = e->next;
            size_t idx = (size_t)(e->hash & (uint64_t)(new_cap - 1));
            e->next = new_buckets[idx];
            new_buckets[idx] = e;
            e = next;
        }
    }
    llir_free(m->buckets);
    m->buckets = new_buckets;
    m->cap = new_cap;
    return 1;
}

LLIR_FN int llir_map_set(LlirMap* m, const char* key, const char* val) {
    if (!m || !key) {
        return 0;
    }
    if (g_llir_req_arena != NULL && !llir_req_arena_owns(g_llir_req_arena, m)) {
        LlirReqArena* saved = g_llir_req_arena;
        g_llir_req_arena = NULL;
        int rc = llir_map_set(m, key, val);
        g_llir_req_arena = saved;
        return rc;
    }
    if (m->cap == 0) {
        m->cap = 16;
        m->buckets = (LlirMapEntry**)llir_alloc(m->cap * sizeof(LlirMapEntry*));
        if (!m->buckets) {
            m->cap = 0;
            return 0;
        }
    }
    if ((m->len + 1) * 4 >= m->cap * 3) {
        size_t new_cap = m->cap * 2;
        if (new_cap > m->cap && new_cap <= SIZE_MAX / sizeof(LlirMapEntry*)) {
            if (!llir_map_rehash(m, new_cap)) {
                return 0;
            }
        }
    }

    uint64_t hash = llir_fnv1a_hash(key);
    size_t idx = (size_t)(hash & (uint64_t)(m->cap - 1));

    LlirMapEntry* cur = m->buckets[idx];
    while (cur != NULL) {
        if (cur->hash == hash && strcmp(cur->key, key) == 0) {
            char* new_val = llir_strdup(val ? val : "");
            if (!new_val) {
                return 0;
            }
            llir_free(cur->val);
            cur->val = new_val;
            return 1;
        }
        cur = cur->next;
    }

    LlirMapEntry* entry = (LlirMapEntry*)llir_alloc(sizeof(LlirMapEntry));
    if (!entry) {
        return 0;
    }
    entry->key = llir_strdup(key);
    entry->val = llir_strdup(val ? val : "");
    if (!entry->key || !entry->val) {
        llir_free(entry->key);
        llir_free(entry->val);
        llir_free(entry);
        return 0;
    }
    entry->hash = hash;
    entry->next = m->buckets[idx];
    m->buckets[idx] = entry;
    m->len++;
    return 1;
}

LLIR_FN const char* llir_map_get(const LlirMap* m, const char* key) {
    if (!m || !key || m->cap == 0 || !m->buckets) {
        return NULL;
    }
    uint64_t hash = llir_fnv1a_hash(key);
    size_t idx = (size_t)(hash & (uint64_t)(m->cap - 1));
    const LlirMapEntry* cur = m->buckets[idx];
    while (cur != NULL) {
        if (cur->hash == hash && strcmp(cur->key, key) == 0) {
            return cur->val;
        }
        cur = cur->next;
    }
    return NULL;
}

LLIR_FN int llir_map_del(LlirMap* m, const char* key) {
    if (!m || !key || m->cap == 0 || !m->buckets) {
        return 0;
    }
    uint64_t hash = llir_fnv1a_hash(key);
    size_t idx = (size_t)(hash & (uint64_t)(m->cap - 1));
    LlirMapEntry* prev = NULL;
    LlirMapEntry* cur = m->buckets[idx];
    while (cur != NULL) {
        if (cur->hash == hash && strcmp(cur->key, key) == 0) {
            if (prev != NULL) {
                prev->next = cur->next;
            } else {
                m->buckets[idx] = cur->next;
            }
            llir_free(cur->key);
            llir_free(cur->val);
            llir_free(cur);
            if (m->len > 0) {
                m->len--;
            }
            return 1;
        }
        prev = cur;
        cur = cur->next;
    }
    return 0;
}

static int32_t llir_i32_from_u32(uint32_t value) {
    if (value <= (uint32_t)INT32_MAX) {
        return (int32_t)value;
    }
    return INT32_MIN + (int32_t)(value - UINT32_C(0x80000000));
}

LLIR_FN int llir_add(int a, int b) {
    return (int)llir_i32_from_u32((uint32_t)a + (uint32_t)b);
}

LLIR_FN int llir_sub(int a, int b) {
    return (int)llir_i32_from_u32((uint32_t)a - (uint32_t)b);
}

LLIR_FN int llir_mul(int a, int b) {
    return (int)llir_i32_from_u32((uint32_t)a * (uint32_t)b);
}

LLIR_FN int llir_div(int a, int b) {
    if (b == 0 || (a == INT_MIN && b == -1)) {
        fprintf(stderr, "LLIR arithmetic error: invalid division (%d / %d)\n", a, b);
        abort();
    }
    return a / b;
}

LLIR_FN double llir_fdiv(double a, double b) {
    return b != 0.0 ? a / b : 0.0;
}

LLIR_FN int llir_mod(int a, int b) {
    if (b == 0 || (a == INT_MIN && b == -1)) {
        fprintf(stderr, "LLIR arithmetic error: invalid modulo (%d %% %d)\n", a, b);
        abort();
    }
    return a % b;
}

#ifndef LLIR_RT_EXPORT
typedef struct LlirArr {
    int* data;
    size_t len;
} LlirArr;
#endif

LLIR_FN LlirArr* llir_arr_new(int size) {
    if (size <= 0 || size > 10000000) {
        llir_set_err("invalid array size");
        return NULL;
    }
    LlirArr* arr = (LlirArr*)llir_alloc(sizeof(LlirArr));
    if (!arr) {
        llir_set_err("array allocation failed");
        return NULL;
    }
    arr->len = (size_t)size;
    arr->data = (int*)llir_alloc((size_t)size * sizeof(int));
    if (!arr->data) {
        llir_free(arr);
        llir_set_err("array allocation failed");
        return NULL;
    }
    return arr;
}

LLIR_FN void llir_arr_put(LlirArr* arr, int idx, int val) {
    if (!arr) {
        if (!llir_err_get()[0]) llir_set_err("array allocation failed");
        return;
    }
    if (idx < 0 || (size_t)idx >= arr->len) {
        fprintf(stderr, "LLIR array out-of-bounds write: idx=%d\n", idx);
        abort();
    }
    arr->data[idx] = val;
}

LLIR_FN int llir_arr_get(const LlirArr* arr, int idx) {
    if (!arr) {
        if (!llir_err_get()[0]) llir_set_err("array allocation failed");
        return 0;
    }
    if (idx < 0 || (size_t)idx >= arr->len) {
        fprintf(stderr, "LLIR array out-of-bounds read: idx=%d\n", idx);
        abort();
    }
    return arr->data[idx];
}

LLIR_FN int llir_kv_valid_key(const char* key) {
    if (!key || key[0] == '\0') {
        return 0;
    }
    size_t len = 0;
    for (; key[len] != '\0'; len++) {
        unsigned char c = (unsigned char)key[len];
        if (!((c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') ||
              (c >= '0' && c <= '9') || c == '_' || c == '-')) {
            return 0;
        }
        if (len >= 128) {
            return 0;
        }
    }
    return 1;
}

/* FIPS 180-4 SHA-256 & RFC 2104 HMAC-SHA256 */
static const uint32_t LLIR_SHA256_K[64] = {
    0x428a2f98u,0x71374491u,0xb5c0fbcfu,0xe9b5dba5u,0x3956c25bu,0x59f111f1u,0x923f82a4u,0xab1c5ed5u,
    0xd807aa98u,0x12835b01u,0x243185beu,0x550c7dc3u,0x72be5d74u,0x80deb1feu,0x9bdc06a7u,0xc19bf174u,
    0xe49b69c1u,0xefbe4786u,0x0fc19dc6u,0x240ca1ccu,0x2de92c6fu,0x4a7484aau,0x5cb0a9dcu,0x76f988dau,
    0x983e5152u,0xa831c66du,0xb00327c8u,0xbf597fc7u,0xc6e00bf3u,0xd5a79147u,0x06ca6351u,0x14292967u,
    0x27b70a85u,0x2e1b2138u,0x4d2c6dfcu,0x53380d13u,0x650a7354u,0x766a0abbu,0x81c2c92eu,0x92722c85u,
    0xa2bfe8a1u,0xa81a664bu,0xc24b8b70u,0xc76c51a3u,0xd192e819u,0xd6990624u,0xf40e3585u,0x106aa070u,
    0x19a4c116u,0x1e376c08u,0x2748774cu,0x34b0bcb5u,0x391c0cb3u,0x4ed8aa4au,0x5b9cca4fu,0x682e6ff3u,
    0x748f82eeu,0x78a5636fu,0x84c87814u,0x8cc70208u,0x90befffau,0xa4506cebu,0xbef9a3f7u,0xc67178f2u
};

#define LLIR_ROTR32(x, n) (((x) >> (n)) | ((x) << (32 - (n))))

typedef struct {
    uint32_t h[8];
    uint64_t total_len;
    unsigned char block[64];
    size_t block_len;
} LlirSha256;

static void llir_sha256_init(LlirSha256* ctx) {
    static const uint32_t initial[8] = {
        0x6a09e667u, 0xbb67ae85u, 0x3c6ef372u, 0xa54ff53au,
        0x510e527fu, 0x9b05688cu, 0x1f83d9abu, 0x5be0cd19u
    };
    memcpy(ctx->h, initial, sizeof(initial));
    ctx->total_len = 0;
    ctx->block_len = 0;
}

static void llir_sha256_compress(LlirSha256* ctx, const unsigned char block[64]) {
    uint32_t w[64];
    for (int i = 0; i < 16; i++) {
        const unsigned char* p = block + (size_t)i * 4;
        w[i] = ((uint32_t)p[0] << 24) | ((uint32_t)p[1] << 16) | ((uint32_t)p[2] << 8) | (uint32_t)p[3];
    }
    for (int i = 16; i < 64; i++) {
        uint32_t s0 = LLIR_ROTR32(w[i - 15], 7) ^ LLIR_ROTR32(w[i - 15], 18) ^ (w[i - 15] >> 3);
        uint32_t s1 = LLIR_ROTR32(w[i - 2], 17) ^ LLIR_ROTR32(w[i - 2], 19) ^ (w[i - 2] >> 10);
        w[i] = w[i - 16] + s0 + w[i - 7] + s1;
    }
    uint32_t a = ctx->h[0], b = ctx->h[1], c = ctx->h[2], d = ctx->h[3];
    uint32_t e = ctx->h[4], f = ctx->h[5], g = ctx->h[6], hh = ctx->h[7];
    for (int i = 0; i < 64; i++) {
        uint32_t S1 = LLIR_ROTR32(e, 6) ^ LLIR_ROTR32(e, 11) ^ LLIR_ROTR32(e, 25);
        uint32_t ch = (e & f) ^ ((~e) & g);
        uint32_t t1 = hh + S1 + ch + LLIR_SHA256_K[i] + w[i];
        uint32_t S0 = LLIR_ROTR32(a, 2) ^ LLIR_ROTR32(a, 13) ^ LLIR_ROTR32(a, 22);
        uint32_t maj = (a & b) ^ (a & c) ^ (b & c);
        uint32_t t2 = S0 + maj;
        hh = g; g = f; f = e; e = d + t1;
        d = c; c = b; b = a; a = t1 + t2;
    }
    ctx->h[0] += a; ctx->h[1] += b; ctx->h[2] += c; ctx->h[3] += d;
    ctx->h[4] += e; ctx->h[5] += f; ctx->h[6] += g; ctx->h[7] += hh;
}

static void llir_sha256_update(LlirSha256* ctx, const unsigned char* data, size_t len) {
    if (!data || len == 0) return;
    ctx->total_len += (uint64_t)len;
    if (ctx->block_len > 0) {
        size_t take = sizeof(ctx->block) - ctx->block_len;
        if (take > len) take = len;
        memcpy(ctx->block + ctx->block_len, data, take);
        ctx->block_len += take;
        data += take;
        len -= take;
        if (ctx->block_len == sizeof(ctx->block)) {
            llir_sha256_compress(ctx, ctx->block);
            ctx->block_len = 0;
        }
    }
    while (len >= sizeof(ctx->block)) {
        llir_sha256_compress(ctx, data);
        data += sizeof(ctx->block);
        len -= sizeof(ctx->block);
    }
    if (len > 0) {
        memcpy(ctx->block, data, len);
        ctx->block_len = len;
    }
}

static void llir_sha256_final(LlirSha256* ctx, unsigned char out[32]) {
    uint64_t bitlen = ctx->total_len * 8ULL;
    ctx->block[ctx->block_len++] = 0x80u;
    if (ctx->block_len > 56) {
        memset(ctx->block + ctx->block_len, 0, sizeof(ctx->block) - ctx->block_len);
        llir_sha256_compress(ctx, ctx->block);
        ctx->block_len = 0;
    }
    memset(ctx->block + ctx->block_len, 0, 56 - ctx->block_len);
    for (int i = 0; i < 8; i++) {
        ctx->block[63 - i] = (unsigned char)((bitlen >> (i * 8)) & 0xFFu);
    }
    llir_sha256_compress(ctx, ctx->block);
    for (int i = 0; i < 8; i++) {
        out[i * 4 + 0] = (unsigned char)((ctx->h[i] >> 24) & 0xFFu);
        out[i * 4 + 1] = (unsigned char)((ctx->h[i] >> 16) & 0xFFu);
        out[i * 4 + 2] = (unsigned char)((ctx->h[i] >> 8) & 0xFFu);
        out[i * 4 + 3] = (unsigned char)(ctx->h[i] & 0xFFu);
    }
}

LLIR_FN void llir_sha256_raw(const unsigned char* data, size_t len, unsigned char out[32]) {
    LlirSha256 ctx;
    llir_sha256_init(&ctx);
    llir_sha256_update(&ctx, data, len);
    llir_sha256_final(&ctx, out);
}

LLIR_FN const char* llir_hex_lower_scratch(const unsigned char* bytes, size_t n) {
    static const char HEX[] = "0123456789abcdef";
    char* out = (char*)llir_scratch_alloc(n * 2 + 1);
    if (!out) return "";
    for (size_t i = 0; i < n; i++) {
        out[i * 2] = HEX[(bytes[i] >> 4) & 0xF];
        out[i * 2 + 1] = HEX[bytes[i] & 0xF];
    }
    out[n * 2] = '\0';
    return out;
}

LLIR_FN const char* llir_sha256_hex(const char* data) {
    unsigned char digest[32];
    const unsigned char* ptr = (const unsigned char*)(data ? data : "");
    llir_sha256_raw(ptr, data ? strlen(data) : 0, digest);
    return llir_hex_lower_scratch(digest, 32);
}

LLIR_FN const char* llir_hmac_sha256_hex(const char* key, const char* data) {
    unsigned char kblock[64];
    memset(kblock, 0, sizeof(kblock));
    size_t klen = key ? strlen(key) : 0;
    if (klen > 64) {
        llir_sha256_raw((const unsigned char*)key, klen, kblock);
    } else if (klen > 0 && key) {
        memcpy(kblock, key, klen);
    }
    size_t dlen = data ? strlen(data) : 0;
    unsigned char pad[64];
    unsigned char ihash[32];
    LlirSha256 inner;
    llir_sha256_init(&inner);
    for (int i = 0; i < 64; i++) pad[i] = (unsigned char)(kblock[i] ^ 0x36u);
    llir_sha256_update(&inner, pad, sizeof(pad));
    llir_sha256_update(&inner, (const unsigned char*)(data ? data : ""), dlen);
    llir_sha256_final(&inner, ihash);

    unsigned char mac[32];
    LlirSha256 outer;
    llir_sha256_init(&outer);
    for (int i = 0; i < 64; i++) pad[i] = (unsigned char)(kblock[i] ^ 0x5cu);
    llir_sha256_update(&outer, pad, sizeof(pad));
    llir_sha256_update(&outer, ihash, sizeof(ihash));
    llir_sha256_final(&outer, mac);
    return llir_hex_lower_scratch(mac, 32);
}

LLIR_FN void llir_kv_set(const char* key, const char* val) {
    if (!llir_kv_valid_key(key)) {
        fprintf(stderr, "LLIR KV error: invalid key\n");
        abort();
    }
    char fname[160];
    int n = snprintf(fname, sizeof(fname), "kv_%s.dat", key);
    if (n < 0 || (size_t)n >= sizeof(fname)) {
        fprintf(stderr, "LLIR KV error: key path truncated\n");
        abort();
    }
#ifndef LLIR_NO_FS
    llir_write_file_str(fname, val ? val : "");
#else
    (void)val;
#endif
}

LLIR_FN char* llir_kv_get_owned(const char* key) {
    if (!llir_kv_valid_key(key)) {
        fprintf(stderr, "LLIR KV error: invalid key\n");
        abort();
    }
    char fname[160];
    int n = snprintf(fname, sizeof(fname), "kv_%s.dat", key);
    if (n < 0 || (size_t)n >= sizeof(fname)) {
        fprintf(stderr, "LLIR KV error: key path truncated\n");
        abort();
    }
#ifndef LLIR_NO_FS
    return llir_read_file_owned(fname);
#else
    return NULL;
#endif
}

LLIR_FN const char* llir_kv_get(const char* key) {
    char* contents = llir_kv_get_owned(key);
    return contents ? contents : "";
}

LLIR_FN const char* llir_map_get_safe(const LlirMap* m, const char* key) {
    const char* res = llir_map_get(m, key);
    return res ? res : "";
}

LLIR_FN void llir_print_str(const char* s) {
    printf("%s", s ? s : "");
    fflush(stdout);
}

LLIR_FN void llir_print_int(int v) {
    printf("%d\n", v);
    fflush(stdout);
}

LLIR_FN void llir_print_flt(double v) {
    printf("%.15g\n", v);
    fflush(stdout);
}

LLIR_FN char* llir_scratch_strdup(const char* s) {
    if (!s) return NULL;
    return llir_scratch_strndup(s, strlen(s));
}

/* =========================================================================
 * 8. v0.2 Error State, TLS Request/Route Params, Strings, Time, DynVal, JSON
 * ========================================================================= */

#include <time.h>

LLIR_GLOBAL _Thread_local char g_llir_err_buf[256] = {0};
LLIR_GLOBAL _Thread_local LlirHttpRequest* g_llir_tls_req = NULL;
LLIR_GLOBAL _Thread_local int g_llir_tls_sock = -1;
LLIR_GLOBAL _Thread_local int g_llir_tls_keep_alive = 0;
LLIR_GLOBAL _Thread_local int g_llir_tls_http_status = 0;
#define LLIR_HTTP_RESP_HDRS_MAX 16384
LLIR_GLOBAL _Thread_local char g_llir_tls_http_resp_hdrs[LLIR_HTTP_RESP_HDRS_MAX];
LLIR_GLOBAL _Thread_local size_t g_llir_tls_http_resp_hdrs_len = 0;
LLIR_GLOBAL _Thread_local int g_llir_tls_sql_last_id = 0;
LLIR_GLOBAL _Thread_local int g_llir_tls_sql_changes = 0;
LLIR_GLOBAL _Thread_local void* g_llir_tls_srv_ssl = NULL;
LLIR_GLOBAL _Thread_local int (*g_llir_tls_srv_read)(void*, void*, int) = NULL;
LLIR_GLOBAL _Thread_local int (*g_llir_tls_srv_write)(void*, const void*, int) = NULL;
LLIR_GLOBAL _Thread_local void (*g_llir_tls_srv_free)(void*) = NULL;

#define LLIR_MAX_ROUTE_PARAMS 16
typedef struct LlirRouteParam {
    char key[64];
    char val[512];
} LlirRouteParam;

LLIR_GLOBAL _Thread_local LlirRouteParam g_llir_route_params[LLIR_MAX_ROUTE_PARAMS];
LLIR_GLOBAL _Thread_local size_t g_llir_route_param_count = 0;

LLIR_FN void llir_set_err(const char* msg) {
    if (!msg) {
        g_llir_err_buf[0] = '\0';
        return;
    }
    size_t i = 0;
    while (i < sizeof(g_llir_err_buf) - 1 && msg[i] != '\0') {
        g_llir_err_buf[i] = msg[i];
        i++;
    }
    g_llir_err_buf[i] = '\0';
}

LLIR_FN const char* llir_err_get(void) {
    return g_llir_err_buf;
}

LLIR_FN void llir_err_clr(void) {
    g_llir_err_buf[0] = '\0';
}

LLIR_FN void llir_tls_set_req(LlirHttpRequest* req, int client_sock) {
#ifndef LLIR_NO_NET
    llir_resp_headers_reset();
#endif
    g_llir_tls_req = req;
    g_llir_tls_sock = client_sock;
    g_llir_route_param_count = 0;
    if (client_sock < 0 && g_llir_tls_srv_ssl && g_llir_tls_srv_free) {
        g_llir_tls_srv_free(g_llir_tls_srv_ssl);
        g_llir_tls_srv_ssl = NULL;
    }
}

LLIR_FN LlirHttpRequest* llir_tls_get_req(void) {
    return g_llir_tls_req;
}

LLIR_FN void llir_tls_set_keep_alive(int ka) {
    g_llir_tls_keep_alive = ka ? 1 : 0;
}

LLIR_FN void llir_sec_log(const char* tag, const char* detail) {
    const char* en = getenv("LLIR_SECURITY_LOG");
    if (en && en[0] == '1') {
        fprintf(stderr, "[llir-sec:%s] %s\n", tag ? tag : "warn", detail ? detail : "");
    }
}

LLIR_FN int llir_tls_get_sock(void) {
    return g_llir_tls_sock;
}

LLIR_FN int llir_http_status(void) {
    return g_llir_tls_http_status;
}

LLIR_FN int llir_sql_last_id(void) {
    return g_llir_tls_sql_last_id;
}

LLIR_FN const char* llir_req_method_safe(LlirHttpRequest* r) {
    LlirHttpRequest* eff = r ? r : g_llir_tls_req;
    return (eff && eff->valid && eff->method) ? eff->method : "";
}

LLIR_FN const char* llir_req_path_safe(LlirHttpRequest* r) {
    LlirHttpRequest* eff = r ? r : g_llir_tls_req;
    return (eff && eff->valid && eff->path) ? eff->path : "";
}

LLIR_FN const char* llir_req_body_safe(LlirHttpRequest* r) {
    LlirHttpRequest* eff = r ? r : g_llir_tls_req;
    return (eff && eff->valid && eff->body) ? eff->body : "";
}

LLIR_FN int llir_hex_val(char c) {
    if (c >= '0' && c <= '9') return c - '0';
    if (c >= 'a' && c <= 'f') return 10 + (c - 'a');
    if (c >= 'A' && c <= 'F') return 10 + (c - 'A');
    return -1;
}

LLIR_FN const char* llir_url_decode_scratch(const char* src, size_t len) {
    if (!src || len == 0) {
        return "";
    }
    char* out = (char*)llir_scratch_alloc(len + 1);
    if (!out) {
        return "";
    }
    size_t wi = 0;
    for (size_t i = 0; i < len; i++) {
        if (src[i] == '+') {
            out[wi++] = ' ';
        } else if (src[i] == '%' && i + 2 < len) {
            int hi = llir_hex_val(src[i + 1]);
            int lo = llir_hex_val(src[i + 2]);
            if (hi >= 0 && lo >= 0) {
                out[wi++] = (char)((hi << 4) | lo);
                i += 2;
                continue;
            }
            out[wi++] = src[i];
        } else {
            out[wi++] = src[i];
        }
    }
    out[wi] = '\0';
    return out;
}

LLIR_FN const char* llir_url_encode(const char* src) {
    if (!src || src[0] == '\0') {
        return "";
    }
    static const char hex[] = "0123456789ABCDEF";
    size_t slen = strlen(src);
    if (slen > (SIZE_MAX - 1) / 3) {
        return "";
    }
    char* out = (char*)llir_scratch_alloc(slen * 3 + 1);
    if (!out) {
        return "";
    }
    size_t wi = 0;
    for (size_t i = 0; i < slen; i++) {
        unsigned char c = (unsigned char)src[i];
        if ((c >= 'A' && c <= 'Z') || (c >= 'a' && c <= 'z') ||
            (c >= '0' && c <= '9') || c == '-' || c == '_' || c == '.' || c == '~') {
            out[wi++] = (char)c;
        } else {
            out[wi++] = '%';
            out[wi++] = hex[(c >> 4) & 0x0F];
            out[wi++] = hex[c & 0x0F];
        }
    }
    out[wi] = '\0';
    return out;
}

LLIR_FN int llir_utf8_is_valid(const unsigned char* s, size_t len) {
    size_t i = 0;
    while (i < len) {
        while (i + 8 <= len) {
            uint64_t w;
            memcpy(&w, s + i, 8);
            if ((w & UINT64_C(0x8080808080808080)) != 0) break;
            i += 8;
        }
        if (i >= len) break;
        unsigned char b0 = s[i];
        if (b0 <= 0x7F) {
            i++;
        } else if (b0 >= 0xC2 && b0 <= 0xDF) {
            if (i + 1 >= len) return 0;
            unsigned char b1 = s[i + 1];
            if (b1 < 0x80 || b1 > 0xBF) return 0;
            i += 2;
        } else if (b0 == 0xE0) {
            if (i + 2 >= len) return 0;
            unsigned char b1 = s[i + 1], b2 = s[i + 2];
            if (b1 < 0xA0 || b1 > 0xBF || b2 < 0x80 || b2 > 0xBF) return 0;
            i += 3;
        } else if ((b0 >= 0xE1 && b0 <= 0xEC) || (b0 >= 0xEE && b0 <= 0xEF)) {
            if (i + 2 >= len) return 0;
            unsigned char b1 = s[i + 1], b2 = s[i + 2];
            if (b1 < 0x80 || b1 > 0xBF || b2 < 0x80 || b2 > 0xBF) return 0;
            i += 3;
        } else if (b0 == 0xED) {
            if (i + 2 >= len) return 0;
            unsigned char b1 = s[i + 1], b2 = s[i + 2];
            if (b1 < 0x80 || b1 > 0x9F || b2 < 0x80 || b2 > 0xBF) return 0;
            i += 3;
        } else if (b0 == 0xF0) {
            if (i + 3 >= len) return 0;
            unsigned char b1 = s[i + 1], b2 = s[i + 2], b3 = s[i + 3];
            if (b1 < 0x90 || b1 > 0xBF || b2 < 0x80 || b2 > 0xBF || b3 < 0x80 || b3 > 0xBF) return 0;
            i += 4;
        } else if (b0 >= 0xF1 && b0 <= 0xF3) {
            if (i + 3 >= len) return 0;
            unsigned char b1 = s[i + 1], b2 = s[i + 2], b3 = s[i + 3];
            if (b1 < 0x80 || b1 > 0xBF || b2 < 0x80 || b2 > 0xBF || b3 < 0x80 || b3 > 0xBF) return 0;
            i += 4;
        } else if (b0 == 0xF4) {
            if (i + 3 >= len) return 0;
            unsigned char b1 = s[i + 1], b2 = s[i + 2], b3 = s[i + 3];
            if (b1 < 0x80 || b1 > 0x8F || b2 < 0x80 || b2 > 0xBF || b3 < 0x80 || b3 > 0xBF) return 0;
            i += 4;
        } else {
            return 0;
        }
    }
    return 1;
}

LLIR_FN int llir_utf8_is_valid_no_nul(const unsigned char* s, size_t len) {
    size_t i = 0;
    while (i < len) {
        while (i + 8 <= len) {
            uint64_t w;
            memcpy(&w, s + i, 8);
            if (((w & UINT64_C(0x8080808080808080)) != 0) ||
                (((w - UINT64_C(0x0101010101010101)) & ~w & UINT64_C(0x8080808080808080)) != 0)) {
                break;
            }
            i += 8;
        }
        if (i >= len) break;
        unsigned char b0 = s[i];
        if (b0 == 0) return 0;
        if (b0 <= 0x7F) {
            i++;
        } else {
            return llir_utf8_is_valid(s + i, len - i) && memchr(s + i, 0, len - i) == NULL;
        }
    }
    return 1;
}

LLIR_FN const char* llir_url_decode_form(const char* src) {
    if (!src || src[0] == '\0') {
        return "";
    }
    size_t slen = strlen(src);
    char* out = (char*)llir_scratch_alloc(slen + 1);
    if (!out) {
        llir_set_err("url decode allocation failed");
        return "";
    }
    size_t wi = 0;
    for (size_t i = 0; i < slen; i++) {
        unsigned char c = (unsigned char)src[i];
        if (c == '+') {
            out[wi++] = ' ';
        } else if (c == '%') {
            if (i + 2 >= slen) {
                llir_set_err("truncated percent escape");
                return "";
            }
            int h1 = llir_hex_val(src[i + 1]);
            int h2 = llir_hex_val(src[i + 2]);
            if (h1 < 0 || h2 < 0) {
                llir_set_err("invalid hex escape");
                return "";
            }
            unsigned int byte_val = (unsigned int)((h1 << 4) | h2);
            if (byte_val == 0) {
                llir_set_err("embedded NUL escape rejected");
                return "";
            }
            out[wi++] = (char)(unsigned char)byte_val;
            i += 2;
        } else {
            out[wi++] = (char)c;
        }
    }
    if (!llir_utf8_is_valid((const unsigned char*)out, wi)) {
        llir_set_err("invalid UTF-8 sequence");
        return "";
    }
    out[wi] = '\0';
    return out;
}

static int llir_core_ascii_strncasecmp(const char* a, const char* b, size_t n) {
    for (size_t i = 0; i < n; i++) {
        unsigned char ca = (unsigned char)a[i];
        unsigned char cb = (unsigned char)b[i];
        if (ca >= 'A' && ca <= 'Z') ca += 'a' - 'A';
        if (cb >= 'A' && cb <= 'Z') cb += 'a' - 'A';
        if (ca != cb) return (int)ca - (int)cb;
        if (ca == '\0') return 0;
    }
    return 0;
}

LLIR_FN void llir_http_resp_headers_reset(void) {
    g_llir_tls_http_resp_hdrs_len = 0;
    g_llir_tls_http_resp_hdrs[0] = '\0';
}

LLIR_FN void llir_http_resp_headers_append(const char* data, size_t len) {
    if (!data || len == 0) return;
    if (len >= 5 && llir_core_ascii_strncasecmp(data, "HTTP/", 5) == 0) {
        llir_http_resp_headers_reset();
    }
    size_t avail = (LLIR_HTTP_RESP_HDRS_MAX - 1) - g_llir_tls_http_resp_hdrs_len;
    size_t take = len < avail ? len : avail;
    if (take > 0) {
        memcpy(g_llir_tls_http_resp_hdrs + g_llir_tls_http_resp_hdrs_len, data, take);
        g_llir_tls_http_resp_hdrs_len += take;
        g_llir_tls_http_resp_hdrs[g_llir_tls_http_resp_hdrs_len] = '\0';
    }
}

LLIR_FN const char* llir_http_resp_header(const char* name) {
    if (!name || name[0] == '\0' || g_llir_tls_http_resp_hdrs_len == 0) {
        return "";
    }
    size_t nlen = strlen(name);
    const char* p = g_llir_tls_http_resp_hdrs;
    const char* end = g_llir_tls_http_resp_hdrs + g_llir_tls_http_resp_hdrs_len;
    while (p < end) {
        const char* nl = (const char*)memchr(p, '\n', (size_t)(end - p));
        size_t line_len = nl ? (size_t)(nl - p) : (size_t)(end - p);
        if (line_len > 0 && p[line_len - 1] == '\r') {
            line_len--;
        }
        if (line_len > nlen && p[nlen] == ':' && llir_core_ascii_strncasecmp(p, name, nlen) == 0) {
            size_t vs = nlen + 1;
            while (vs < line_len && (p[vs] == ' ' || p[vs] == '\t')) {
                vs++;
            }
            size_t ve = line_len;
            while (ve > vs && (p[ve - 1] == ' ' || p[ve - 1] == '\t')) {
                ve--;
            }
            return llir_scratch_strndup(p + vs, ve - vs);
        }
        if (!nl) break;
        p = nl + 1;
    }
    return "";
}

LLIR_FN const char* llir_req_query(LlirHttpRequest* r, const char* key) {
    LlirHttpRequest* eff = r ? r : g_llir_tls_req;
    if (!eff || !eff->valid || !key || key[0] == '\0') {
        return "";
    }
    const LlirHttpRequestExt* ext = (const LlirHttpRequestExt*)eff;
    if (ext->magic != LLIR_HTTP_EXT_MAGIC || !ext->query || ext->query[0] == '\0') {
        return "";
    }
    size_t klen = strlen(key);
    const char* p = ext->query;
    while (*p != '\0') {
        const char* amp = strchr(p, '&');
        size_t seg_len = amp ? (size_t)(amp - p) : strlen(p);
        const char* eq = (const char*)memchr(p, '=', seg_len);
        size_t name_len = eq ? (size_t)(eq - p) : seg_len;
        const char* decoded_name = llir_url_decode_scratch(p, name_len);
        if (strlen(decoded_name) == klen && memcmp(decoded_name, key, klen) == 0) {
            if (!eq) {
                return "";
            }
            size_t vlen = seg_len - name_len - 1;
            return llir_url_decode_scratch(eq + 1, vlen);
        }
        if (!amp) {
            break;
        }
        p = amp + 1;
    }
    return "";
}

LLIR_FN const char* llir_req_header(LlirHttpRequest* r, const char* name) {
    LlirHttpRequest* eff = r ? r : g_llir_tls_req;
    if (!eff || !eff->valid || !name || name[0] == '\0') {
        return "";
    }
    const LlirHttpRequestExt* ext = (const LlirHttpRequestExt*)eff;
    if (ext->magic != LLIR_HTTP_EXT_MAGIC || !ext->headers_raw || ext->headers_len == 0) {
        return "";
    }
    size_t nlen = strlen(name);
    const char* p = ext->headers_raw;
    const char* end = ext->headers_raw + ext->headers_len;
    while (p < end) {
        const char* nl = (const char*)memchr(p, '\n', (size_t)(end - p));
        size_t line_len = nl ? (size_t)(nl - p) : (size_t)(end - p);
        if (line_len > 0 && p[line_len - 1] == '\r') {
            line_len--;
        }
        if (line_len > nlen && p[nlen] == ':' && llir_core_ascii_strncasecmp(p, name, nlen) == 0) {
            size_t vs = nlen + 1;
            while (vs < line_len && (p[vs] == ' ' || p[vs] == '\t')) {
                vs++;
            }
            size_t ve = line_len;
            while (ve > vs && (p[ve - 1] == ' ' || p[ve - 1] == '\t')) {
                ve--;
            }
            return llir_scratch_strndup(p + vs, ve - vs);
        }
        if (!nl) {
            break;
        }
        p = nl + 1;
    }
    return "";
}

LLIR_FN void llir_route_set_param(const char* k, size_t klen, const char* v, size_t vlen) {
    if (klen == 0 || klen >= 64 || vlen >= 512) {
        return;
    }
    if (g_llir_route_param_count >= LLIR_MAX_ROUTE_PARAMS) {
        return;
    }
    LlirRouteParam* rp = &g_llir_route_params[g_llir_route_param_count++];
    memcpy(rp->key, k, klen);
    rp->key[klen] = '\0';
    if (vlen > 0) {
        memcpy(rp->val, v, vlen);
    }
    rp->val[vlen] = '\0';
}

LLIR_FN int llir_route_match(LlirHttpRequest* r, const char* method, const char* pattern) {
    LlirHttpRequest* eff = r ? r : g_llir_tls_req;
    if (!eff || !eff->valid || !method || !pattern) {
        return 0;
    }
    if (strcmp(method, "*") != 0 && strcmp(eff->method, method) != 0) {
        return 0;
    }
    g_llir_route_param_count = 0;
    const char* reqp = eff->path ? eff->path : "";
    const char* pat = pattern;

    if (*reqp == '/') reqp++;
    if (*pat == '/') pat++;

    if (*pat == '\0' && *reqp == '\0') {
        return 1;
    }

    for (;;) {
        if (*pat == '*') {
            return 1;
        }
        if (*pat == '\0' && *reqp == '\0') {
            return 1;
        }
        if (*pat == '\0' || *reqp == '\0') {
            g_llir_route_param_count = 0;
            return 0;
        }

        const char* p_slash = strchr(pat, '/');
        const char* r_slash = strchr(reqp, '/');
        size_t plen = p_slash ? (size_t)(p_slash - pat) : strlen(pat);
        size_t rlen = r_slash ? (size_t)(r_slash - reqp) : strlen(reqp);

        if (plen >= 3 && pat[0] == '{' && pat[plen - 1] == '}') {
            if (rlen == 0) {
                g_llir_route_param_count = 0;
                return 0;
            }
            const char* dec = llir_url_decode_scratch(reqp, rlen);
            llir_route_set_param(pat + 1, plen - 2, dec, strlen(dec));
        } else {
            if (plen != rlen || memcmp(pat, reqp, plen) != 0) {
                g_llir_route_param_count = 0;
                return 0;
            }
        }

        if (!p_slash && !r_slash) {
            return 1;
        }
        if (!p_slash || !r_slash) {
            g_llir_route_param_count = 0;
            return 0;
        }
        pat = p_slash + 1;
        reqp = r_slash + 1;
    }
}

LLIR_FN const char* llir_route_param(const char* name) {
    if (!name || name[0] == '\0') {
        return "";
    }
    for (size_t i = 0; i < g_llir_route_param_count; i++) {
        if (strcmp(g_llir_route_params[i].key, name) == 0) {
            return g_llir_route_params[i].val;
        }
    }
    return "";
}

/* Numeric & String utilities */

LLIR_FN int llir_str_to_int(const char* s) {
    if (!s || s[0] == '\0') {
        return 0;
    }
    char* end = NULL;
    long v = strtol(s, &end, 10);
    if (end == s) {
        return 0;
    }
    if (v > 2147483647L) return 2147483647;
    if (v < (-2147483647L - 1L)) return (-2147483647 - 1);
    return (int)v;
}

LLIR_FN double llir_str_to_flt(const char* s) {
    if (!s || s[0] == '\0') {
        return 0.0;
    }
    char* end = NULL;
    double v = strtod(s, &end);
    return (end == s) ? 0.0 : v;
}

LLIR_FN const char* llir_flt_to_str(double v) {
    char buf[64];
    int n = snprintf(buf, sizeof(buf), "%.15g", v);
    if (n <= 0) {
        return "0";
    }
    return llir_scratch_strdup(buf);
}

LLIR_FN int llir_flt_to_int(double v) {
    if (isnan(v)) return 0;
    if (v >= (double)INT_MAX) return INT_MAX;
    if (v <= (double)INT_MIN) return INT_MIN;
    return (int)v;
}

LLIR_FN int llir_round_int(double v) {
    return llir_flt_to_int(v >= 0.0 ? v + 0.5 : v - 0.5);
}

LLIR_FN double llir_round_digits(double v, int digits) {
    if (digits <= 0) {
        return (double)llir_round_int(v);
    }
    if (digits > 9) digits = 9;
    double scale = 1.0;
    for (int i = 0; i < digits; i++) {
        scale *= 10.0;
    }
    double scaled = v * scale;
    double r = (scaled >= 0.0) ? (scaled + 0.5) : (scaled - 0.5);
    /* With this magnitude, decimal rounding cannot change the input. */
    if (!isfinite(r) || r >= 0x1p63 || r < -0x1p63) return v;
    int64_t ri = (int64_t)r;
    return (double)ri / scale;
}

LLIR_FN const char* llir_str_sub(const char* s, int start, int len) {
    if (!s) return "";
    size_t slen = strlen(s);
    int islen = (slen > 2147483647U) ? 2147483647 : (int)slen;
    int st = start;
    if (st < 0) {
        st = islen + st;
        if (st < 0) st = 0;
    }
    if (st >= islen || len == 0) {
        return "";
    }
    int avail = islen - st;
    int take = (len < 0 || len > avail) ? avail : len;
    return llir_scratch_strndup(s + st, (size_t)take);
}

LLIR_FN int llir_str_idx(const char* s, const char* needle) {
    if (!s || !needle) return -1;
    if (needle[0] == '\0') return 0;
    const char* p = strstr(s, needle);
    if (!p) return -1;
    return (int)(p - s);
}

LLIR_FN int llir_str_starts(const char* s, const char* prefix) {
    if (!s || !prefix) return 0;
    size_t plen = strlen(prefix);
    return strncmp(s, prefix, plen) == 0 ? 1 : 0;
}

LLIR_FN int llir_byte_at(const char* s, int idx) {
    if (!s || idx < 0) return -1;
    size_t len = strlen(s);
    if ((size_t)idx >= len) return -1;
    return (int)(unsigned char)s[idx];
}

LLIR_FN char* llir_chr(int code) {
    if (code <= 0 || code > 255) {
        char* empty = (char*)llir_alloc(1U);
        if (empty) empty[0] = '\0';
        return empty ? empty : (char*)"";
    }
    char* out = (char*)llir_alloc(2U);
    if (!out) return (char*)"";
    out[0] = (char)(unsigned char)code;
    out[1] = '\0';
    return out;
}

#define LLIR_SB_CAP 64U
#define LLIR_SB_INIT_BYTES 128U
#define LLIR_SB_MAX_BYTES (16U * 1024U * 1024U)

typedef struct LlirStrBufSlot {
    unsigned char occupied;
    unsigned int gen;
    char* data;
    size_t len;
    size_t cap;
} LlirStrBufSlot;

_Thread_local static LlirStrBufSlot g_llir_sb_slots[LLIR_SB_CAP];

static int llir_sb_resolve(int handle, LlirStrBufSlot** out_slot) {
    if (handle <= 0) return 0;
    unsigned int slot_idx = (unsigned int)handle & 0x3FU;
    unsigned int gen = (unsigned int)handle >> 6;
    if (slot_idx >= LLIR_SB_CAP || gen == 0U) return 0;
    LlirStrBufSlot* s = &g_llir_sb_slots[slot_idx];
    if (!s->occupied || s->gen != gen) return 0;
    *out_slot = s;
    return 1;
}

LLIR_FN int llir_sb_new(void) {
    for (unsigned int i = 0U; i < LLIR_SB_CAP; i++) {
        LlirStrBufSlot* s = &g_llir_sb_slots[i];
        if (!s->occupied) {
            char* buf = (char*)malloc(LLIR_SB_INIT_BYTES);
            if (!buf) return 0;
            buf[0] = '\0';
            unsigned int gen = s->gen;
            if (gen == 0U) gen = 1U;
            s->occupied = 1U;
            s->gen = gen;
            s->data = buf;
            s->len = 0U;
            s->cap = LLIR_SB_INIT_BYTES;
            return (int)((gen << 6) | i);
        }
    }
    return 0;
}

LLIR_FN int llir_sb_push(int handle, const char* text) {
    LlirStrBufSlot* s = NULL;
    if (!llir_sb_resolve(handle, &s)) return -1;
    if (!text || text[0] == '\0') return (int)s->len;
    size_t add_len = strlen(text);
    if (add_len > LLIR_SB_MAX_BYTES || s->len > LLIR_SB_MAX_BYTES - add_len - 1U) {
        llir_set_err("StrBuf exceeds 16 MiB limit");
        return -1;
    }
    size_t need = s->len + add_len + 1U;
    if (need > s->cap) {
        size_t new_cap = s->cap ? s->cap : LLIR_SB_INIT_BYTES;
        while (new_cap < need) {
            if (new_cap > LLIR_SB_MAX_BYTES / 2U) {
                new_cap = LLIR_SB_MAX_BYTES;
                break;
            }
            new_cap *= 2U;
        }
        char* nb = (char*)realloc(s->data, new_cap);
        if (!nb) {
            llir_set_err("StrBuf allocation failed");
            return -1;
        }
        s->data = nb;
        s->cap = new_cap;
    }
    memcpy(s->data + s->len, text, add_len);
    s->len += add_len;
    s->data[s->len] = '\0';
    return (int)s->len;
}

LLIR_FN char* llir_sb_str(int handle) {
    LlirStrBufSlot* s = NULL;
    if (!llir_sb_resolve(handle, &s)) return (char*)"";
    char* copy = (char*)llir_alloc(s->len + 1U);
    if (!copy) return (char*)"";
    if (s->len) memcpy(copy, s->data, s->len);
    copy[s->len] = '\0';
    return copy;
}

LLIR_FN int llir_sb_len(int handle) {
    LlirStrBufSlot* s = NULL;
    if (!llir_sb_resolve(handle, &s)) return -1;
    return (int)s->len;
}

LLIR_FN int llir_sb_free(int handle) {
    LlirStrBufSlot* s = NULL;
    if (!llir_sb_resolve(handle, &s)) return 0;
    free(s->data);
    s->data = NULL;
    s->len = 0U;
    s->cap = 0U;
    s->occupied = 0U;
    unsigned int next_gen = (s->gen + 1U) & 0x007FFFFFU;
    s->gen = next_gen ? next_gen : 1U;
    return 1;
}

LLIR_FN int llir_str_ends(const char* s, const char* suffix) {
    if (!s || !suffix) return 0;
    size_t slen = strlen(s);
    size_t xlen = strlen(suffix);
    if (xlen > slen) return 0;
    return memcmp(s + slen - xlen, suffix, xlen) == 0 ? 1 : 0;
}

LLIR_FN const char* llir_str_trim(const char* s) {
    if (!s) return "";
    size_t len = strlen(s);
    size_t st = 0;
    while (st < len && (s[st] == ' ' || s[st] == '\t' || s[st] == '\r' || s[st] == '\n')) {
        st++;
    }
    size_t en = len;
    while (en > st && (s[en - 1] == ' ' || s[en - 1] == '\t' || s[en - 1] == '\r' || s[en - 1] == '\n')) {
        en--;
    }
    return llir_scratch_strndup(s + st, en - st);
}

LLIR_FN const char* llir_str_lower(const char* s) {
    if (!s) return "";
    size_t len = strlen(s);
    char* out = (char*)llir_scratch_alloc(len + 1);
    if (!out) return "";
    for (size_t i = 0; i < len; i++) {
        unsigned char c = (unsigned char)s[i];
        out[i] = (c >= 'A' && c <= 'Z') ? (char)(c + 32) : (char)c;
    }
    out[len] = '\0';
    return out;
}

LLIR_FN const char* llir_str_upper(const char* s) {
    if (!s) return "";
    size_t len = strlen(s);
    char* out = (char*)llir_scratch_alloc(len + 1);
    if (!out) return "";
    for (size_t i = 0; i < len; i++) {
        unsigned char c = (unsigned char)s[i];
        out[i] = (c >= 'a' && c <= 'z') ? (char)(c - 32) : (char)c;
    }
    out[len] = '\0';
    return out;
}

LLIR_FN const char* llir_str_replace(const char* s, const char* old_s, const char* new_s) {
    if (!s) return "";
    if (!old_s || old_s[0] == '\0') return s;
    const char* ns = new_s ? new_s : "";
    size_t old_len = strlen(old_s);
    size_t new_len = strlen(ns);
    size_t count = 0;
    const char* cur = s;
    while ((cur = strstr(cur, old_s)) != NULL) {
        count++;
        cur += old_len;
    }
    if (count == 0) {
        return s;
    }
    size_t slen = strlen(s);
    if (new_len > 0 && count > (SIZE_MAX - slen - 1) / new_len) return s;
    size_t add_bytes = count * new_len;
    size_t sub_bytes = count * old_len;
    if (slen + add_bytes < sub_bytes) return s;
    size_t out_len = slen + add_bytes - sub_bytes;
    if (out_len > SIZE_MAX - 1) return s;
    char* out = (char*)llir_scratch_alloc(out_len + 1);
    if (!out) return s;
    char* wp = out;
    cur = s;
    const char* match = NULL;
    while ((match = strstr(cur, old_s)) != NULL) {
        size_t chunk = (size_t)(match - cur);
        if (chunk > 0) {
            memcpy(wp, cur, chunk);
            wp += chunk;
        }
        if (new_len > 0) {
            memcpy(wp, ns, new_len);
            wp += new_len;
        }
        cur = match + old_len;
    }
    size_t tail = strlen(cur);
    if (tail > 0) {
        memcpy(wp, cur, tail);
        wp += tail;
    }
    *wp = '\0';
    return out;
}

/* Portable Civil Calendar <-> Unix Epoch (Hinnant algorithm) */

LLIR_FN int64_t llir_days_from_civil(int y, unsigned m, unsigned d) {
    y -= m <= 2;
    const int era = (y >= 0 ? y : y - 399) / 400;
    const unsigned yoe = (unsigned)(y - era * 400);
    const unsigned doy = (153 * (m + (m > 2 ? (unsigned)-3 : 9)) + 2) / 5 + d - 1;
    const unsigned doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    return (int64_t)era * 146097 + (int64_t)doe - 719468;
}

LLIR_FN int llir_time_epoch(void) {
    return (int)time(NULL);
}

LLIR_FN int llir_parse_uint_digits(const char* p, int count, int* out) {
    int v = 0;
    for (int i = 0; i < count; i++) {
        if (p[i] < '0' || p[i] > '9') return 0;
        v = v * 10 + (p[i] - '0');
    }
    *out = v;
    return 1;
}

LLIR_FN int llir_time_parse(const char* s, const char* fmt) {
    (void)fmt;
    if (!s) return 0;
    while (*s == ' ') s++;
    size_t slen = strlen(s);
    int year = 1970, mon = 1, day = 1, hour = 0, min = 0, sec = 0;
    if (slen < 10 || s[4] != '-' || s[7] != '-') {
        llir_set_err("time parse failed");
        return 0;
    }
    if (!llir_parse_uint_digits(s, 4, &year) ||
        !llir_parse_uint_digits(s + 5, 2, &mon) ||
        !llir_parse_uint_digits(s + 8, 2, &day)) {
        llir_set_err("time parse failed");
        return 0;
    }
    if (mon < 1 || mon > 12 || day < 1 || day > 31) {
        llir_set_err("time out of range");
        return 0;
    }
    size_t pos = 10;
    if (pos + 9 <= slen && (s[pos] == 'T' || s[pos] == ' ') &&
        s[pos + 3] == ':' && s[pos + 6] == ':') {
        if (!llir_parse_uint_digits(s + pos + 1, 2, &hour) ||
            !llir_parse_uint_digits(s + pos + 4, 2, &min) ||
            !llir_parse_uint_digits(s + pos + 7, 2, &sec)) {
            llir_set_err("time clock parse failed");
            return 0;
        }
        pos += 9;
    }
    /* Skip fractional seconds */
    if (pos < slen && s[pos] == '.') {
        pos++;
        while (pos < slen && s[pos] >= '0' && s[pos] <= '9') pos++;
    }
    int tz_offset_sec = 0;
    if (pos < slen && (s[pos] == '+' || s[pos] == '-')) {
        int sign = (s[pos] == '+') ? 1 : -1;
        int tzh = 0, tzm = 0;
        if (pos + 3 <= slen && llir_parse_uint_digits(s + pos + 1, 2, &tzh)) {
            pos += 3;
            if (pos < slen && s[pos] == ':') pos++;
            if (pos + 2 <= slen && llir_parse_uint_digits(s + pos, 2, &tzm)) {
                /* ok */
            }
            tz_offset_sec = sign * (tzh * 3600 + tzm * 60);
        }
    }
    int64_t days = llir_days_from_civil(year, (unsigned)mon, (unsigned)day);
    int64_t epoch = days * 86400LL + (int64_t)hour * 3600LL + (int64_t)min * 60LL + (int64_t)sec - (int64_t)tz_offset_sec;
    return (int)epoch;
}

LLIR_FN const char* llir_time_fmt(int epoch, const char* fmt, const char* tz) {
    int64_t tsec = (int64_t)epoch;
    if (tz && tz[0] != '\0') {
        if (llir_core_ascii_strncasecmp(tz, "IST", 3) == 0) {
            tsec += 330LL * 60LL;
        } else if (tz[0] == '+' || tz[0] == '-' || (tz[0] >= '0' && tz[0] <= '9')) {
            tsec += (int64_t)llir_str_to_int(tz) * 60LL;
        }
    }
    time_t tt = (time_t)tsec;
    struct tm tm_buf;
    struct tm* tm_val = NULL;
#ifdef _WIN32
    if (gmtime_s(&tm_buf, &tt) == 0) tm_val = &tm_buf;
#else
    tm_val = gmtime_r(&tt, &tm_buf);
#endif
    if (!tm_val) {
        return "";
    }
    const char* f = (fmt && fmt[0] != '\0') ? fmt : "%Y-%m-%d %H:%M:%S";
    char buf[128];
    size_t n = strftime(buf, sizeof(buf), f, tm_val);
    if (n == 0) {
        return "";
    }
    return llir_scratch_strdup(buf);
}

/* =========================================================================
 * 9. Polymorphic Values (LlirVal), LlirDynVec, LlirDynMap, JDec, JEnc
 * ========================================================================= */

#ifndef LLIR_RT_EXPORT
typedef struct LlirDynVec LlirDynVec;
typedef struct LlirDynMap LlirDynMap;
typedef struct LlirShared LlirShared;

typedef enum LlirValTag {
    LLIR_VAL_NIL = 0,
    LLIR_VAL_INT = 1,
    LLIR_VAL_FLT = 2,
    LLIR_VAL_STR = 3,
    LLIR_VAL_VEC = 4,
    LLIR_VAL_MAP = 5,
    LLIR_VAL_SHARED = 6,
    LLIR_VAL_WEAK = 7,
    LLIR_VAL_CHAN = 8,
    LLIR_VAL_MUTEX = 9,
    LLIR_VAL_FFI_LIB = 10,
    LLIR_VAL_FFI_FN = 11,
    LLIR_VAL_SDL_WIN = 12
} LlirValTag;

typedef struct LlirVal {
    LlirValTag tag;
    union {
        int64_t i;
        double f;
        char* s;
        LlirDynVec* v;
        LlirDynMap* m;
        LlirShared* sh;
    };
} LlirVal;
_Static_assert(sizeof(LlirVal) == 16U, "LlirVal must remain 16 bytes");

enum { LLIR_VEC_TAGGED, LLIR_VEC_I32, LLIR_VEC_I64, LLIR_VEC_F32 };

struct LlirDynVec {
    union {
        LlirVal* items;
        void* packed;
    };
    size_t len;
    size_t cap;
    int storage;
};
#endif

#ifndef LLIR_RT_EXPORT
typedef struct LlirDynMapEntry {
    char* key;
    LlirVal val;
    uint64_t hash;
    struct LlirDynMapEntry* next;
} LlirDynMapEntry;

struct LlirDynMap {
    LlirDynMapEntry** buckets;
    size_t cap;
    size_t len;
    uint32_t flags;
    uint32_t struct_id;
    size_t struct_field_count;
    int* struct_field_tags;
    unsigned char* struct_field_owned;
};
#endif

LLIR_FN LlirVal llir_val_nil(void) {
    LlirVal v = { .tag = LLIR_VAL_NIL };
    return v;
}

LLIR_FN LlirVal llir_val_int(int64_t x) {
    LlirVal v = { .tag = LLIR_VAL_INT, .i = x };
    return v;
}

LLIR_FN LlirVal llir_val_flt(double x) {
    LlirVal v = { .tag = LLIR_VAL_FLT, .f = x };
    return v;
}

LLIR_FN LlirVal llir_val_str(const char* s) {
    LlirVal v = { .tag = LLIR_VAL_STR, .s = llir_strdup(s ? s : "") };
    return v;
}

LLIR_FN LlirVal llir_val_vec(LlirDynVec* dv) {
    LlirVal v = { .tag = dv ? LLIR_VAL_VEC : LLIR_VAL_NIL, .v = dv };
    return v;
}

LLIR_FN LlirVal llir_val_map(LlirDynMap* dm) {
    LlirVal v = { .tag = dm ? LLIR_VAL_MAP : LLIR_VAL_NIL, .m = dm };
    return v;
}

LLIR_FN LlirDynVec* llir_dynvec_new(void) {
    LlirDynVec* dv = (LlirDynVec*)llir_alloc(sizeof(LlirDynVec));
    if (!dv) return NULL;
    /* Empty vectors are common (including decoded JSON arrays). Defer the
       backing allocation until the first push instead of reserving 8 values. */
    dv->cap = 0;
    dv->len = 0;
    dv->items = NULL;
    dv->storage = LLIR_VEC_TAGGED;
    return dv;
}

static int llir_int_fits_i32(int64_t value) {
    return value >= INT32_MIN && value <= INT32_MAX;
}

static size_t llir_pack_width(int storage) {
    if (storage == LLIR_VEC_I32) return sizeof(int32_t);
    if (storage == LLIR_VEC_I64) return sizeof(int64_t);
    return sizeof(float);
}

static int llir_dynvec_widen(LlirDynVec* dv, size_t capacity) {
    if (capacity > SIZE_MAX / sizeof(int64_t)) return 0;
    int64_t* wide = llir_alloc(capacity * sizeof(*wide));
    if (!wide) return 0;
    const int32_t* narrow = dv->packed;
    for (size_t i = 0; i < dv->len; i++) wide[i] = narrow[i];
    llir_free(dv->packed);
    dv->packed = wide;
    dv->cap = capacity;
    dv->storage = LLIR_VEC_I64;
    return 1;
}

static int llir_dynvec_materialize(LlirDynVec* dv, size_t extra) {
    if (dv->storage == LLIR_VEC_TAGGED) return 1;
    if (dv->len > SIZE_MAX / sizeof(LlirVal) - extra) {
        llir_set_err("Vector materialization allocation overflow");
        return 0;
    }
    size_t capacity = dv->len + extra;
    LlirVal* items = (LlirVal*)llir_alloc(capacity * sizeof(LlirVal));
    if (!items) {
        llir_set_err("Vector materialization allocation failed");
        return 0;
    }
    if (dv->storage == LLIR_VEC_I32) {
        const int32_t* ints = dv->packed;
        for (size_t i = 0; i < dv->len; i++) items[i] = llir_val_int(ints[i]);
    } else if (dv->storage == LLIR_VEC_I64) {
        const int64_t* ints = dv->packed;
        for (size_t i = 0; i < dv->len; i++) items[i] = llir_val_int(ints[i]);
    } else {
        const float* floats = dv->packed;
        for (size_t i = 0; i < dv->len; i++) items[i] = llir_val_flt((double)floats[i]);
    }
    llir_free(dv->packed);
    dv->items = items;
    dv->cap = capacity;
    dv->storage = LLIR_VEC_TAGGED;
    return 1;
}

static void llir_val_release_promoted(LlirVal original, LlirVal promoted, int depth) {
    if (depth > 64) return;
    if (original.tag != promoted.tag) return;
    if (promoted.tag == LLIR_VAL_STR) {
        if (promoted.s && promoted.s != original.s) llir_free(promoted.s);
        return;
    }
    if (promoted.tag == LLIR_VAL_VEC && promoted.v && original.v && promoted.v != original.v) {
        if (promoted.v->storage != LLIR_VEC_TAGGED) {
            llir_free(promoted.v->packed);
            llir_free(promoted.v);
            return;
        }
        size_t n = promoted.v->len < original.v->len ? promoted.v->len : original.v->len;
        for (size_t i = 0; i < n; i++) {
            llir_val_release_promoted(original.v->items[i], promoted.v->items[i], depth + 1);
        }
        llir_free(promoted.v->items);
        llir_free(promoted.v);
        return;
    }
    if (promoted.tag == LLIR_VAL_MAP && promoted.m && original.m && promoted.m != original.m) {
        for (size_t i = 0; i < promoted.m->cap; i++) {
            LlirDynMapEntry* entry = promoted.m->buckets ? promoted.m->buckets[i] : NULL;
            while (entry) {
                LlirDynMapEntry* next = entry->next;
                LlirDynMapEntry* source = NULL;
                if (original.m && original.m->buckets && original.m->cap > 0) {
                    size_t source_bucket = (size_t)(entry->hash & (uint64_t)(original.m->cap - 1));
                    for (LlirDynMapEntry* candidate = original.m->buckets[source_bucket];
                         candidate; candidate = candidate->next) {
                        if (candidate->hash == entry->hash && candidate->key && entry->key &&
                            strcmp(candidate->key, entry->key) == 0) {
                            source = candidate;
                            break;
                        }
                    }
                }
                if (source) {
                    llir_val_release_promoted(source->val, entry->val, depth + 1);
                }
                llir_free(entry->key);
                llir_free(entry);
                entry = next;
            }
        }
        if ((promoted.m->flags & LLIR_DYNMAP_STRUCT) != 0) { llir_free(promoted.m->struct_field_tags); llir_free(promoted.m->struct_field_owned); }
        llir_free(promoted.m->buckets);
        llir_free(promoted.m);
    }
}

static int llir_val_promote_global_checked(LlirVal value, const LlirReqArena* ra, int depth, LlirVal* out) {
    if (!out) return 0;
    *out = llir_val_nil();
    if (depth > 64) {
        llir_set_err("Value promotion nesting limit exceeded");
        return 0;
    }
    switch (value.tag) {
        case LLIR_VAL_STR:
            if (value.s && (llir_req_arena_owns(ra, value.s) || llir_scratch_owns(value.s))) {
                char* copy = llir_strdup(value.s);
                if (!copy) {
                    llir_set_err("Value promotion allocation failed");
                    return 0;
                }
                *out = value;
                out->s = copy;
                return 1;
            }
            *out = value;
            return 1;
        case LLIR_VAL_VEC: {
            if (!value.v || (!llir_req_arena_owns(ra, value.v) && !llir_scratch_owns(value.v))) {
                *out = value;
                return 1;
            }
            const int storage = value.v->storage;
            const void* source = storage == LLIR_VEC_TAGGED ? (void*)value.v->items : value.v->packed;
            if (value.v->len > 0 && !source) {
                llir_set_err("Value promotion source is invalid");
                return 0;
            }
            LlirDynVec* copy = (LlirDynVec*)llir_alloc(sizeof(LlirDynVec));
            if (!copy) {
                llir_set_err("Value promotion allocation failed");
                return 0;
            }
            copy->len = 0;
            copy->cap = value.v->len;
            copy->items = NULL;
            copy->storage = LLIR_VEC_TAGGED;
            if (storage != LLIR_VEC_TAGGED && copy->cap > 0) {
                size_t width = llir_pack_width(storage);
                if (copy->cap > SIZE_MAX / width) {
                    llir_free(copy);
                    llir_set_err("Value promotion allocation failed");
                    return 0;
                }
                copy->packed = llir_alloc(copy->cap * width);
                if (!copy->packed) {
                    llir_free(copy);
                    llir_set_err("Value promotion allocation failed");
                    return 0;
                }
                memcpy(copy->packed, source, copy->cap * width);
                copy->storage = storage;
                copy->len = copy->cap;
                *out = llir_val_vec(copy);
                return 1;
            }
            if (copy->cap > SIZE_MAX / sizeof(LlirVal)) {
                llir_free(copy);
                llir_set_err("Value promotion allocation failed");
                return 0;
            }
            if (copy->cap > 0) {
                copy->items = (LlirVal*)llir_alloc(copy->cap * sizeof(LlirVal));
                if (!copy->items) {
                    llir_free(copy);
                    llir_set_err("Value promotion allocation failed");
                    return 0;
                }
            }
            for (size_t i = 0; i < value.v->len; i++) {
                LlirVal item;
                if (!llir_val_promote_global_checked(value.v->items[i], ra, depth + 1, &item)) {
                    LlirVal partial = llir_val_vec(copy);
                    llir_val_release_promoted(value, partial, depth);
                    llir_set_err("Value promotion allocation failed");
                    return 0;
                }
                copy->items[i] = item;
                copy->len++;
            }
            *out = llir_val_vec(copy);
            return 1;
        }
        case LLIR_VAL_MAP: {
            if (!value.m || (!llir_req_arena_owns(ra, value.m) && !llir_scratch_owns(value.m))) {
                *out = value;
                return 1;
            }
            size_t cap = value.m->cap > 0 ? value.m->cap : 16;
            if (cap > SIZE_MAX / sizeof(LlirDynMapEntry*)) {
                llir_set_err("Value promotion allocation failed");
                return 0;
            }
            LlirDynMap* copy = (LlirDynMap*)llir_alloc(sizeof(LlirDynMap));
            if (!copy) {
                llir_set_err("Value promotion allocation failed");
                return 0;
            }
            copy->cap = cap;
            copy->len = 0;
            copy->flags = value.m->flags;
            copy->struct_id = value.m->struct_id;
            copy->struct_field_count = value.m->struct_field_count;
            copy->struct_field_tags = NULL;
            copy->struct_field_owned = NULL;
            copy->buckets = (LlirDynMapEntry**)llir_alloc(cap * sizeof(LlirDynMapEntry*));
            if (!copy->buckets) {
                llir_free(copy);
                llir_set_err("Value promotion allocation failed");
                return 0;
            }
            if (value.m->cap > 0 && !value.m->buckets) {
                llir_free(copy->buckets);
                llir_free(copy);
                llir_set_err("Value promotion source is invalid");
                return 0;
            }
            for (size_t i = 0; i < value.m->cap; i++) {
                for (LlirDynMapEntry* entry = value.m->buckets[i]; entry; entry = entry->next) {
                    LlirDynMapEntry* new_entry = (LlirDynMapEntry*)llir_alloc(sizeof(LlirDynMapEntry));
                    if (!new_entry) {
                        LlirVal partial = llir_val_map(copy);
                        llir_val_release_promoted(value, partial, depth);
                        llir_set_err("Value promotion allocation failed");
                        return 0;
                    }
                    new_entry->key = llir_strdup(entry->key ? entry->key : "");
                    if (!new_entry->key) {
                        llir_free(new_entry);
                        LlirVal partial = llir_val_map(copy);
                        llir_val_release_promoted(value, partial, depth);
                        llir_set_err("Value promotion allocation failed");
                        return 0;
                    }
                    if (!llir_val_promote_global_checked(entry->val, ra, depth + 1, &new_entry->val)) {
                        llir_free(new_entry->key);
                        llir_free(new_entry);
                        LlirVal partial = llir_val_map(copy);
                        llir_val_release_promoted(value, partial, depth);
                        llir_set_err("Value promotion allocation failed");
                        return 0;
                    }
                    new_entry->hash = entry->hash;
                    size_t bucket = (size_t)(new_entry->hash & (uint64_t)(copy->cap - 1));
                    new_entry->next = copy->buckets[bucket];
                    copy->buckets[bucket] = new_entry;
                    copy->len++;
                }
            }
            if ((value.m->flags & LLIR_DYNMAP_STRUCT) != 0 && value.m->struct_field_count > 0) {
                if (value.m->struct_field_count > SIZE_MAX / sizeof(int)) {
                    LlirVal partial = llir_val_map(copy);
                    llir_val_release_promoted(value, partial, depth);
                    llir_set_err("Value promotion allocation failed");
                    return 0;
                }
                if (!value.m->struct_field_tags) {
                    LlirVal partial = llir_val_map(copy);
                    llir_val_release_promoted(value, partial, depth);
                    llir_set_err("Value promotion source is invalid");
                    return 0;
                }
                copy->struct_field_tags = (int*)llir_alloc(value.m->struct_field_count * sizeof(int));
                if (!copy->struct_field_tags) {
                    LlirVal partial = llir_val_map(copy);
                    llir_val_release_promoted(value, partial, depth);
                    llir_set_err("Value promotion allocation failed");
                    return 0;
                }
                memcpy(copy->struct_field_tags, value.m->struct_field_tags,
                       value.m->struct_field_count * sizeof(int));
                if (!value.m->struct_field_owned) {
                    LlirVal partial = llir_val_map(copy);
                    llir_val_release_promoted(value, partial, depth);
                    llir_set_err("Value promotion source is invalid");
                    return 0;
                }
                copy->struct_field_owned = (unsigned char*)llir_alloc(value.m->struct_field_count);
                if (!copy->struct_field_owned) {
                    LlirVal partial = llir_val_map(copy);
                    llir_val_release_promoted(value, partial, depth);
                    llir_set_err("Value promotion allocation failed");
                    return 0;
                }
                memcpy(copy->struct_field_owned, value.m->struct_field_owned,
                       value.m->struct_field_count);
                for (size_t idx = 0; idx < value.m->struct_field_count; idx++) {
                    char key[32];
                    LlirVal old_field = llir_struct_key(idx, key, sizeof(key))
                        ? llir_dynmap_get_raw(value.m, key) : llir_val_nil();
                    LlirVal new_field = llir_struct_key(idx, key, sizeof(key))
                        ? llir_dynmap_get_raw(copy, key) : llir_val_nil();
                    copy->struct_field_owned[idx] = (unsigned char)(
                        new_field.tag == LLIR_VAL_STR && new_field.s &&
                        new_field.s != old_field.s);
                }
            }
            *out = llir_val_map(copy);
            return 1;
        }
        default:
            *out = value;
            return 1;
    }
}

LLIR_FN LlirVal llir_val_promote_global(LlirVal value, const LlirReqArena* ra, int depth) {
    LlirVal promoted;
    LlirReqArena* saved = g_llir_req_arena;
    g_llir_req_arena = NULL;
    int ok = llir_val_promote_global_checked(value, ra, depth, &promoted);
    g_llir_req_arena = saved;
    if (!ok) return llir_val_nil();
    return promoted;
}

LLIR_FN int llir_dynvec_push(LlirDynVec* dv, LlirVal val) {
    if (!dv) return 0;
    if (g_llir_req_arena != NULL && !llir_req_arena_owns(g_llir_req_arena, dv)) {
        LlirReqArena* saved = g_llir_req_arena;
        g_llir_req_arena = NULL;
        LlirVal pv;
        if (!llir_val_promote_global_checked(val, saved, 0, &pv)) {
            g_llir_req_arena = saved;
            return 0;
        }
        int rc = llir_dynvec_push(dv, pv);
        if (!rc) llir_val_release_promoted(val, pv, 0);
        g_llir_req_arena = saved;
        return rc;
    }
    if (val.tag == LLIR_VAL_INT &&
        (dv->storage == LLIR_VEC_I32 || dv->storage == LLIR_VEC_I64 || dv->cap == 0)) {
        int storage = dv->storage;
        if (dv->cap == 0) storage = llir_int_fits_i32(val.i) ? LLIR_VEC_I32 : LLIR_VEC_I64;
        size_t capacity = dv->cap;
        if (dv->len >= dv->cap) {
            capacity = dv->cap == 0 ? 8 : dv->cap * 2;
            if (capacity <= dv->cap) return 0;
        }
        if (dv->storage == LLIR_VEC_I32 && !llir_int_fits_i32(val.i)) {
            if (!llir_dynvec_widen(dv, capacity)) return 0;
        } else if (capacity != dv->cap) {
            size_t width = llir_pack_width(storage);
            if (capacity > SIZE_MAX / width) return 0;
            void* data = llir_realloc(dv->cap ? dv->packed : NULL, capacity * width);
            if (!data) return 0;
            dv->packed = data;
            dv->cap = capacity;
            dv->storage = storage;
        }
        if (dv->storage == LLIR_VEC_I32) ((int32_t*)dv->packed)[dv->len++] = (int32_t)val.i;
        else ((int64_t*)dv->packed)[dv->len++] = val.i;
        return 1;
    }
    if (!llir_dynvec_materialize(dv, 1)) return 0;
    if (dv->len >= dv->cap) {
        size_t ncap = dv->cap == 0 ? 8 : dv->cap * 2;
        if (ncap <= dv->cap || ncap > SIZE_MAX / sizeof(LlirVal)) return 0;
        LlirVal* nitems = (LlirVal*)llir_realloc(dv->items, ncap * sizeof(LlirVal));
        if (!nitems) return 0;
        dv->items = nitems;
        dv->cap = ncap;
    }
    dv->items[dv->len++] = val;
    return 1;
}

LLIR_FN LlirVal llir_dynvec_get(const LlirDynVec* dv, size_t idx) {
    if (!dv || idx >= dv->len) return llir_val_nil();
    if (dv->storage == LLIR_VEC_I32) return llir_val_int(((const int32_t*)dv->packed)[idx]);
    if (dv->storage == LLIR_VEC_I64) return llir_val_int(((const int64_t*)dv->packed)[idx]);
    if (dv->storage == LLIR_VEC_F32) return llir_val_flt((double)((const float*)dv->packed)[idx]);
    return dv->items[idx];
}

LLIR_FN int llir_dynvec_set(LlirDynVec* dv, size_t idx, LlirVal val) {
    if (!dv || idx >= dv->len) return 0;
    if (dv->storage == LLIR_VEC_I32 && val.tag == LLIR_VAL_INT && llir_int_fits_i32(val.i)) {
        ((int32_t*)dv->packed)[idx] = (int32_t)val.i;
        return 1;
    }
    if (dv->storage == LLIR_VEC_I64 && val.tag == LLIR_VAL_INT) {
        ((int64_t*)dv->packed)[idx] = val.i;
        return 1;
    }
    if (g_llir_req_arena != NULL && !llir_req_arena_owns(g_llir_req_arena, dv)) {
        LlirReqArena* saved = g_llir_req_arena;
        g_llir_req_arena = NULL;
        if (dv->storage == LLIR_VEC_I32 && val.tag == LLIR_VAL_INT) {
            int rc = llir_dynvec_set(dv, idx, val);
            g_llir_req_arena = saved;
            return rc;
        }
        LlirVal promoted;
        if (!llir_val_promote_global_checked(val, saved, 0, &promoted)) {
            g_llir_req_arena = saved;
            return 0;
        }
        if (!llir_dynvec_materialize(dv, 0)) {
            llir_val_release_promoted(val, promoted, 0);
            g_llir_req_arena = saved;
            return 0;
        }
        dv->items[idx] = promoted;
        g_llir_req_arena = saved;
        return 1;
    }
    if (dv->storage == LLIR_VEC_I32 && val.tag == LLIR_VAL_INT) {
        if (!llir_dynvec_widen(dv, dv->cap)) return 0;
        ((int64_t*)dv->packed)[idx] = val.i;
        return 1;
    }
    if (!llir_dynvec_materialize(dv, 0)) return 0;
    dv->items[idx] = val;
    return 1;
}

LLIR_FN size_t llir_dynvec_len(const LlirDynVec* dv) {
    return dv ? dv->len : 0;
}

LLIR_FN LlirDynMap* llir_dynmap_new(void) {
    LlirDynMap* dm = (LlirDynMap*)llir_alloc(sizeof(LlirDynMap));
    if (!dm) return NULL;
    dm->cap = 16;
    dm->len = 0;
    dm->flags = 0;
    dm->struct_id = 0;
    dm->struct_field_count = 0;
    dm->struct_field_tags = NULL;
    dm->struct_field_owned = NULL;
    dm->buckets = (LlirDynMapEntry**)llir_alloc(dm->cap * sizeof(LlirDynMapEntry*));
    if (!dm->buckets) {
        llir_free(dm);
        return NULL;
    }
    return dm;
}

LLIR_FN int llir_dynmap_rehash(LlirDynMap* dm, size_t new_cap) {
    if (!dm || new_cap == 0 || new_cap > SIZE_MAX / sizeof(LlirDynMapEntry*)) return 0;
    LlirDynMapEntry** nb = (LlirDynMapEntry**)llir_alloc(new_cap * sizeof(LlirDynMapEntry*));
    if (!nb) return 0;
    for (size_t i = 0; i < dm->cap; i++) {
        LlirDynMapEntry* e = dm->buckets[i];
        while (e) {
            LlirDynMapEntry* nxt = e->next;
            size_t idx = (size_t)(e->hash & (uint64_t)(new_cap - 1));
            e->next = nb[idx];
            nb[idx] = e;
            e = nxt;
        }
    }
    llir_free(dm->buckets);
    dm->buckets = nb;
    dm->cap = new_cap;
    return 1;
}

LLIR_FN int llir_dynmap_set(LlirDynMap* dm, const char* key, LlirVal val) {
    if (!dm || !key) return 0;
    if ((dm->flags & (LLIR_DYNMAP_RESULT | LLIR_DYNMAP_STRUCT)) != 0) return 0;
    if (g_llir_req_arena != NULL && !llir_req_arena_owns(g_llir_req_arena, dm)) {
        LlirReqArena* saved = g_llir_req_arena;
        g_llir_req_arena = NULL;
        LlirVal pv;
        if (!llir_val_promote_global_checked(val, saved, 0, &pv)) {
            g_llir_req_arena = saved;
            return 0;
        }
        int rc = llir_dynmap_set(dm, key, pv);
        if (!rc) llir_val_release_promoted(val, pv, 0);
        g_llir_req_arena = saved;
        return rc;
    }
    if (dm->cap == 0) {
        dm->cap = 16;
        dm->buckets = (LlirDynMapEntry**)llir_alloc(dm->cap * sizeof(LlirDynMapEntry*));
        if (!dm->buckets) {
            dm->cap = 0;
            return 0;
        }
    }
    if ((dm->len + 1) * 4 >= dm->cap * 3) {
        size_t ncap = dm->cap * 2;
        if (ncap > dm->cap && ncap <= SIZE_MAX / sizeof(LlirDynMapEntry*)) {
            if (!llir_dynmap_rehash(dm, ncap)) return 0;
        }
    }
    uint64_t h = llir_fnv1a_hash(key);
    size_t idx = (size_t)(h & (uint64_t)(dm->cap - 1));
    LlirDynMapEntry* cur = dm->buckets[idx];
    while (cur) {
        if (cur->hash == h && strcmp(cur->key, key) == 0) {
            cur->val = val;
            return 1;
        }
        cur = cur->next;
    }
    LlirDynMapEntry* ne = (LlirDynMapEntry*)llir_alloc(sizeof(LlirDynMapEntry));
    if (!ne) return 0;
    ne->key = llir_strdup(key);
    if (!ne->key) {
        llir_free(ne);
        return 0;
    }
    ne->val = val;
    ne->hash = h;
    ne->next = dm->buckets[idx];
    dm->buckets[idx] = ne;
    dm->len++;
    return 1;
}

static LlirDynMapEntry* llir_dynmap_find_entry(const LlirDynMap* dm, const char* key) {
    if (!dm || !key || dm->cap == 0 || !dm->buckets) return NULL;
    uint64_t h = llir_fnv1a_hash(key);
    size_t idx = (size_t)(h & (uint64_t)(dm->cap - 1));
    LlirDynMapEntry* cur = dm->buckets[idx];
    while (cur) {
        if (cur->hash == h && cur->key && strcmp(cur->key, key) == 0) return cur;
        cur = cur->next;
    }
    return NULL;
}

static LlirVal llir_dynmap_get_raw(const LlirDynMap* dm, const char* key) {
    LlirDynMapEntry* entry = llir_dynmap_find_entry(dm, key);
    return entry ? entry->val : llir_val_nil();
}

static int llir_dynmap_has_raw(const LlirDynMap* dm, const char* key) {
    return llir_dynmap_find_entry(dm, key) != NULL;
}

LLIR_FN LlirVal llir_dynmap_get(const LlirDynMap* dm, const char* key) {
    if (!dm || (dm->flags & (LLIR_DYNMAP_RESULT | LLIR_DYNMAP_STRUCT)) != 0) return llir_val_nil();
    return llir_dynmap_get_raw(dm, key);
}

LLIR_FN int llir_dynmap_has(const LlirDynMap* dm, const char* key) {
    if (!dm || (dm->flags & (LLIR_DYNMAP_RESULT | LLIR_DYNMAP_STRUCT)) != 0) return 0;
    return llir_dynmap_has_raw(dm, key);
}

LLIR_FN int llir_dynmap_del(LlirDynMap* dm, const char* key) {
    if (!dm || !key || dm->cap == 0 || !dm->buckets) return 0;
    if ((dm->flags & (LLIR_DYNMAP_RESULT | LLIR_DYNMAP_STRUCT)) != 0) return 0;
    uint64_t h = llir_fnv1a_hash(key);
    size_t idx = (size_t)(h & (uint64_t)(dm->cap - 1));
    LlirDynMapEntry* prev = NULL;
    LlirDynMapEntry* cur = dm->buckets[idx];
    while (cur) {
        if (cur->hash == h && strcmp(cur->key, key) == 0) {
            if (prev) prev->next = cur->next;
            else dm->buckets[idx] = cur->next;
            llir_free(cur->key);
            llir_free(cur);
            if (dm->len > 0) dm->len--;
            return 1;
        }
        prev = cur;
        cur = cur->next;
    }
    return 0;
}

LLIR_FN int llir_result_is_valid(LlirVal result) {
    if (result.tag != LLIR_VAL_MAP || !result.m ||
        (result.m->flags & LLIR_DYNMAP_RESULT) == 0) return 0;
    LlirVal ok = llir_dynmap_get_raw(result.m, "ok");
    if (ok.tag != LLIR_VAL_INT || (ok.i != 0 && ok.i != 1)) return 0;
    if (result.m->len != 2) return 0;
    if (ok.i == 1) {
        return llir_dynmap_has_raw(result.m, "value") && !llir_dynmap_has_raw(result.m, "error");
    }
    LlirVal error = llir_dynmap_get_raw(result.m, "error");
    return error.tag == LLIR_VAL_STR && error.s != NULL && !llir_dynmap_has_raw(result.m, "value");
}

static void llir_dynmap_discard_unpublished(LlirDynMap* dm) {
    if (!dm) return;
    if (dm->buckets) {
        for (size_t i = 0; i < dm->cap; i++) {
            LlirDynMapEntry* entry = dm->buckets[i];
            while (entry) {
                LlirDynMapEntry* next = entry->next;
                llir_free(entry->key);
                llir_free(entry);
                entry = next;
            }
        }
    }
    llir_free(dm->struct_field_tags);
    llir_free(dm->struct_field_owned);
    llir_free(dm->buckets);
    llir_free(dm);
}

static int llir_struct_key(size_t field_idx, char* out, size_t out_cap) {
    if (!out || out_cap == 0) return 0;
    int n = snprintf(out, out_cap, "%zu", field_idx);
    return n > 0 && (size_t)n < out_cap;
}

static void llir_struct_discard_unpublished(LlirDynMap* record) {
    if (!record) return;
    for (size_t i = 0; i < record->struct_field_count; i++) {
        if (!record->struct_field_owned || !record->struct_field_owned[i]) continue;
        char key[32];
        if (!llir_struct_key(i, key, sizeof(key))) continue;
        LlirVal value = llir_dynmap_get_raw(record, key);
        if (value.tag == LLIR_VAL_STR) llir_free(value.s);
        record->struct_field_owned[i] = 0;
    }
    llir_dynmap_discard_unpublished(record);
}

LLIR_FN LlirDynMap* llir_struct_new(uint32_t type_id, size_t field_count,
                                   const LlirVal* values, const int* field_tags) {
    if (type_id == 0 || field_count == 0 || field_count > 256 || !values || !field_tags ||
        field_count > SIZE_MAX / sizeof(int)) {
        llir_set_err("invalid Struct declaration");
        return NULL;
    }
    LlirDynMap* record = llir_dynmap_new();
    if (!record) {
        llir_set_err("Struct allocation failed");
        return NULL;
    }
    record->struct_field_count = field_count;
    record->struct_field_tags = (int*)llir_alloc(field_count * sizeof(int));
    record->struct_field_owned = (unsigned char*)llir_alloc(field_count);
    if (!record->struct_field_tags || !record->struct_field_owned) {
        llir_struct_discard_unpublished(record);
        llir_set_err("Struct allocation failed");
        return NULL;
    }
    memcpy(record->struct_field_tags, field_tags, field_count * sizeof(int));
    memset(record->struct_field_owned, 0, field_count);
    record->struct_id = type_id;
    for (size_t i = 0; i < field_count; i++) {
        if (field_tags[i] != LLIR_VAL_INT && field_tags[i] != LLIR_VAL_FLT && field_tags[i] != LLIR_VAL_STR) {
            llir_struct_discard_unpublished(record);
            llir_set_err("Struct fields must be Int, Flt, or Str");
            return NULL;
        }
        if ((int)values[i].tag != field_tags[i]) {
            llir_struct_discard_unpublished(record);
            llir_set_err("Struct field value has the wrong type");
            return NULL;
        }
        LlirVal stored = values[i];
        LlirReqArena* arena = g_llir_req_arena;
        if (values[i].tag == LLIR_VAL_STR) {
            if (arena && values[i].s && llir_req_arena_owns(arena, values[i].s)) {
                stored = values[i];
            } else {
                char* copy = llir_strdup(values[i].s ? values[i].s : "");
                if (!copy) {
                    llir_struct_discard_unpublished(record);
                    llir_set_err("Struct field allocation failed");
                    return NULL;
                }
                stored = (LlirVal){ .tag = LLIR_VAL_STR, .s = copy };
                record->struct_field_owned[i] = (unsigned char)(
                    !arena || !llir_req_arena_owns(arena, copy));
            }
        } else if (!llir_val_promote_global_checked(values[i], arena, 0, &stored)) {
            llir_struct_discard_unpublished(record);
            llir_set_err("Struct field promotion failed");
            return NULL;
        }
        char key[32];
        if (!llir_struct_key(i, key, sizeof(key)) || !llir_dynmap_set(record, key, stored)) {
            if (stored.s != values[i].s || stored.v != values[i].v || stored.m != values[i].m) {
                llir_val_release_promoted(values[i], stored, 0);
            }
            llir_struct_discard_unpublished(record);
            llir_set_err("Struct allocation failed");
            return NULL;
        }
    }
    record->flags |= LLIR_DYNMAP_STRUCT;
    return record;
}

LLIR_FN void llir_struct_freeze(LlirDynMap* record) {
    atomic_store_explicit(&g_llir_struct_workers_started, 1, memory_order_release);
    if (record && (record->flags & LLIR_DYNMAP_STRUCT) != 0 &&
        (record->flags & LLIR_DYNMAP_STRUCT_FROZEN) == 0) {
        record->flags |= LLIR_DYNMAP_STRUCT_FROZEN;
    }
}

LLIR_FN int llir_struct_global_assign(LlirDynMap** slot, LlirDynMap* value) {
    if (!slot) {
        llir_set_err("invalid promoted Struct assignment");
        return 0;
    }
    if (atomic_load_explicit(&g_llir_struct_workers_started, memory_order_acquire) != 0) {
        llir_set_err("cannot replace a promoted Struct after concurrent workers start");
        return 0;
    }
    *slot = value;
    return 1;
}

LLIR_FN LlirVal llir_struct_get(const LlirDynMap* record, uint32_t type_id, size_t field_idx) {
    if (!record || (record->flags & LLIR_DYNMAP_STRUCT) == 0 || record->struct_id != type_id ||
        field_idx >= record->struct_field_count || !record->struct_field_tags) {
        llir_set_err("invalid Struct field access");
        return llir_val_nil();
    }
    char key[32];
    if (!llir_struct_key(field_idx, key, sizeof(key))) {
        llir_set_err("invalid Struct field access");
        return llir_val_nil();
    }
    LlirVal value = llir_dynmap_get_raw(record, key);
    if ((int)value.tag != record->struct_field_tags[field_idx]) {
        llir_set_err("invalid Struct field value");
        return llir_val_nil();
    }
    return value;
}

LLIR_FN int llir_struct_set(LlirDynMap* record, uint32_t type_id, size_t field_idx, LlirVal value) {
    if (record && (record->flags & LLIR_DYNMAP_STRUCT_FROZEN) != 0) {
        llir_set_err("cannot mutate a Struct after concurrent workers start");
        return 0;
    }
    if (!record || (record->flags & LLIR_DYNMAP_STRUCT) == 0 || record->struct_id != type_id ||
        field_idx >= record->struct_field_count || !record->struct_field_tags ||
        !record->struct_field_owned ||
        (int)value.tag != record->struct_field_tags[field_idx]) {
        llir_set_err("invalid Struct field assignment");
        return 0;
    }
    char key[32];
    LlirDynMapEntry* entry = llir_struct_key(field_idx, key, sizeof(key))
        ? llir_dynmap_find_entry(record, key)
        : NULL;
    if (!entry) {
        llir_set_err("invalid Struct field storage");
        return 0;
    }
    LlirReqArena* saved = g_llir_req_arena;
    int record_in_request = saved && llir_req_arena_owns(saved, record);
    if (saved && !record_in_request) {
        llir_set_err("cannot mutate a shared Struct during a request");
        return 0;
    }
    if (value.tag == LLIR_VAL_STR && entry->val.tag == LLIR_VAL_STR &&
        value.s == entry->val.s) {
        return 1;
    }
    LlirVal stored = value;
    int new_owned = 0;
    if (value.tag == LLIR_VAL_STR) {
        if (record_in_request && value.s && llir_req_arena_owns(saved, value.s)) {
            stored = value;
        } else {
            if (!record_in_request) g_llir_req_arena = NULL;
            char* copy = llir_strdup(value.s ? value.s : "");
            g_llir_req_arena = saved;
            if (!copy) {
                llir_set_err("Struct field allocation failed");
                return 0;
            }
            stored = (LlirVal){ .tag = LLIR_VAL_STR, .s = copy };
            new_owned = !saved || !llir_req_arena_owns(saved, copy);
        }
    } else {
        if (!record_in_request) g_llir_req_arena = NULL;
        int promoted_ok = llir_val_promote_global_checked(value, saved, 0, &stored);
        g_llir_req_arena = saved;
        if (!promoted_ok) {
            llir_set_err("Struct field promotion failed");
            return 0;
        }
    }
    int old_owned = record->struct_field_owned[field_idx] != 0;
    if (old_owned && entry->val.tag == LLIR_VAL_STR) {
        llir_free(entry->val.s);
    }
    entry->val = stored;
    record->struct_field_owned[field_idx] = (unsigned char)new_owned;
    return 1;
}

LLIR_FN LlirVal llir_result_ok(LlirVal value) {
    LlirDynMap* dm = llir_dynmap_new();
    if (!dm || !llir_dynmap_set(dm, "ok", llir_val_int(1)) ||
        !llir_dynmap_set(dm, "value", value)) {
        llir_dynmap_discard_unpublished(dm);
        llir_set_err("Result allocation failed");
        return llir_val_nil();
    }
    dm->flags |= LLIR_DYNMAP_RESULT;
    return llir_val_map(dm);
}

LLIR_FN LlirVal llir_result_fail(const char* error) {
    LlirDynMap* dm = llir_dynmap_new();
    if (!dm) {
        llir_set_err("Result allocation failed");
        return llir_val_nil();
    }
    LlirVal error_value = llir_val_str(error ? error : "");
    if (!error_value.s || !llir_dynmap_set(dm, "ok", llir_val_int(0))) {
        if (error_value.s) llir_free(error_value.s);
        llir_dynmap_discard_unpublished(dm);
        llir_set_err("Result allocation failed");
        return llir_val_nil();
    }
    if (!llir_dynmap_set(dm, "error", error_value)) {
        llir_free(error_value.s);
        llir_dynmap_discard_unpublished(dm);
        llir_set_err("Result allocation failed");
        return llir_val_nil();
    }
    dm->flags |= LLIR_DYNMAP_RESULT;
    return llir_val_map(dm);
}

LLIR_FN LlirVal llir_result_capture(LlirVal value) {
    const char* error = llir_err_get();
    LlirVal result = (error && error[0] != '\0')
        ? llir_result_fail(error)
        : llir_result_ok(value);
    if (!llir_result_is_valid(result)) {
        if (!llir_err_get() || llir_err_get()[0] == '\0') {
            llir_set_err("Result allocation failed");
        }
        return llir_val_nil();
    }
    llir_err_clr();
    return result;
}

LLIR_FN int llir_result_is_ok(LlirVal result) {
    return llir_result_is_valid(result) && llir_dynmap_get_raw(result.m, "ok").i == 1;
}

LLIR_FN LlirVal llir_result_value(LlirVal result) {
    if (!llir_result_is_ok(result)) return llir_val_nil();
    return llir_dynmap_get_raw(result.m, "value");
}

LLIR_FN const char* llir_result_error(LlirVal result) {
    if (!llir_result_is_valid(result) || llir_result_is_ok(result)) return "";
    LlirVal error = llir_dynmap_get_raw(result.m, "error");
    return error.s ? error.s : "";
}

LLIR_FN LlirVal llir_result_unwrap_or(LlirVal result, LlirVal fallback) {
    return llir_result_is_ok(result) ? llir_result_value(result) : fallback;
}

LLIR_FN LlirVal llir_result_leave_loop_arena(LlirVal result) {
    LlirVal promoted = result;
    LlirReqArena* ra = g_llir_req_arena;
    if (ra) {
        g_llir_req_arena = NULL;
        if (!llir_val_promote_global_checked(result, ra, 0, &promoted)) {
            const char* err = llir_err_get();
            promoted = llir_result_fail((err && err[0]) ? err : "Result promotion failed");
        }
        llir_req_arena_cleanup(ra);
    }
    return promoted;
}

struct LlirShared {
    atomic_int strong;
    atomic_int weak;
    LlirVal payload;
};

static char* llir_heap_strdup(const char* s) {
    size_t len = s ? strlen(s) : 0;
    char* copy = (char*)malloc(len + 1);
    if (!copy) return NULL;
    if (len > 0) memcpy(copy, s, len);
    copy[len] = '\0';
    return copy;
}

LLIR_FN LlirVal llir_shared_clone(LlirVal handle);
LLIR_FN int llir_shared_drop(LlirVal handle);
static void llir_heap_free_val(LlirVal value, int depth);

static int llir_heap_clone_val(LlirVal value, int depth, LlirVal* out) {
    if (!out) return 0;
    *out = llir_val_nil();
    if (depth > 64) {
        llir_set_err("Shared value nesting limit exceeded");
        return 0;
    }
    switch (value.tag) {
        case LLIR_VAL_NIL:
        case LLIR_VAL_INT:
        case LLIR_VAL_FLT:
            *out = value;
            return 1;
        case LLIR_VAL_STR: {
            char* copy = llir_heap_strdup(value.s ? value.s : "");
            if (!copy) {
                llir_set_err("Shared string allocation failed");
                return 0;
            }
            *out = (LlirVal){ .tag = LLIR_VAL_STR, .s = copy };
            return 1;
        }
        case LLIR_VAL_SHARED:
            if (value.sh && atomic_load_explicit(&value.sh->strong, memory_order_acquire) > 0) {
                *out = llir_shared_clone(value);
                return out->tag == LLIR_VAL_SHARED;
            }
            *out = llir_val_nil();
            return 1;
        case LLIR_VAL_WEAK:
            if (value.sh) {
                atomic_fetch_add_explicit(&value.sh->weak, 1, memory_order_relaxed);
                *out = value;
                return 1;
            }
            *out = llir_val_nil();
            return 1;
        case LLIR_VAL_VEC: {
            if (!value.v) return 1;
            LlirDynVec* copy = (LlirDynVec*)calloc(1, sizeof(LlirDynVec));
            if (!copy) {
                llir_set_err("Shared vector allocation failed");
                return 0;
            }
            if (value.v->storage == LLIR_VEC_F32 && value.v->len > 0) {
                if (value.v->len > SIZE_MAX / sizeof(float)) {
                    free(copy);
                    llir_set_err("Shared vector allocation failed");
                    return 0;
                }
                copy->packed = malloc(value.v->len * sizeof(float));
                if (!copy->packed) {
                    free(copy);
                    llir_set_err("Shared vector allocation failed");
                    return 0;
                }
                memcpy(copy->packed, value.v->packed, value.v->len * sizeof(float));
                copy->storage = LLIR_VEC_F32;
                copy->len = value.v->len;
                copy->cap = value.v->len;
                *out = (LlirVal){ .tag = LLIR_VAL_VEC, .v = copy };
                return 1;
            }
            if (value.v->len > 0) {
                if (value.v->len > SIZE_MAX / sizeof(LlirVal)) {
                    free(copy);
                    llir_set_err("Shared vector allocation failed");
                    return 0;
                }
                copy->items = (LlirVal*)calloc(value.v->len, sizeof(LlirVal));
                if (!copy->items) {
                    free(copy);
                    llir_set_err("Shared vector allocation failed");
                    return 0;
                }
                copy->cap = value.v->len;
                for (size_t i = 0; i < value.v->len; i++) {
                    if (!llir_heap_clone_val(llir_dynvec_get(value.v, i), depth + 1, &copy->items[i])) {
                        copy->len = i;
                        llir_heap_free_val((LlirVal){ .tag = LLIR_VAL_VEC, .v = copy }, depth + 1);
                        return 0;
                    }
                }
                copy->len = value.v->len;
            }
            *out = (LlirVal){ .tag = LLIR_VAL_VEC, .v = copy };
            return 1;
        }
        case LLIR_VAL_MAP: {
            if (!value.m) return 1;
            size_t cap = value.m->cap ? value.m->cap : 8;
            LlirDynMap* copy = (LlirDynMap*)calloc(1, sizeof(LlirDynMap));
            if (!copy) {
                llir_set_err("Shared map allocation failed");
                return 0;
            }
            copy->buckets = (LlirDynMapEntry**)calloc(cap, sizeof(LlirDynMapEntry*));
            if (!copy->buckets) {
                free(copy);
                llir_set_err("Shared map allocation failed");
                return 0;
            }
            copy->cap = cap;
            copy->flags = value.m->flags;
            copy->struct_id = value.m->struct_id;
            for (size_t i = 0; i < value.m->cap; i++) {
                LlirDynMapEntry* e = value.m->buckets ? value.m->buckets[i] : NULL;
                while (e) {
                    LlirDynMapEntry* ne = (LlirDynMapEntry*)calloc(1, sizeof(LlirDynMapEntry));
                    if (!ne) {
                        llir_heap_free_val((LlirVal){ .tag = LLIR_VAL_MAP, .m = copy }, depth + 1);
                        llir_set_err("Shared map allocation failed");
                        return 0;
                    }
                    ne->key = llir_heap_strdup(e->key ? e->key : "");
                    if (!ne->key || !llir_heap_clone_val(e->val, depth + 1, &ne->val)) {
                        free(ne->key);
                        free(ne);
                        llir_heap_free_val((LlirVal){ .tag = LLIR_VAL_MAP, .m = copy }, depth + 1);
                        return 0;
                    }
                    ne->hash = llir_fnv1a_hash(ne->key);
                    size_t b = (size_t)(ne->hash & (uint64_t)(copy->cap - 1));
                    ne->next = copy->buckets[b];
                    copy->buckets[b] = ne;
                    copy->len++;
                    e = e->next;
                }
            }
            *out = (LlirVal){ .tag = LLIR_VAL_MAP, .m = copy };
            return 1;
        }
        default:
            *out = llir_val_nil();
            return 1;
    }
}

static void llir_heap_free_val(LlirVal value, int depth) {
    if (depth > 64) return;
    switch (value.tag) {
        case LLIR_VAL_STR:
            free(value.s);
            break;
        case LLIR_VAL_SHARED:
        case LLIR_VAL_WEAK:
            (void)llir_shared_drop(value);
            break;
        case LLIR_VAL_VEC:
            if (value.v) {
                if (value.v->storage != LLIR_VEC_TAGGED) {
                    free(value.v->packed);
                    free(value.v);
                    break;
                }
                for (size_t i = 0; i < value.v->len; i++) {
                    llir_heap_free_val(value.v->items[i], depth + 1);
                }
                free(value.v->items);
                free(value.v);
            }
            break;
        case LLIR_VAL_MAP:
            if (value.m) {
                if (value.m->buckets) {
                    for (size_t i = 0; i < value.m->cap; i++) {
                        LlirDynMapEntry* e = value.m->buckets[i];
                        while (e) {
                            LlirDynMapEntry* next = e->next;
                            free(e->key);
                            llir_heap_free_val(e->val, depth + 1);
                            free(e);
                            e = next;
                        }
                    }
                    free(value.m->buckets);
                }
                free(value.m);
            }
            break;
        default:
            break;
    }
}

LLIR_FN LlirVal llir_shared_new(LlirVal value) {
    LlirShared* cb = (LlirShared*)calloc(1, sizeof(LlirShared));
    if (!cb) {
        llir_set_err("Shared allocation failed");
        return llir_val_nil();
    }
    if (!llir_heap_clone_val(value, 0, &cb->payload)) {
        free(cb);
        return llir_val_nil();
    }
    atomic_init(&cb->strong, 1);
    atomic_init(&cb->weak, 1);
    LlirVal v = { .tag = LLIR_VAL_SHARED, .sh = cb };
    return v;
}

LLIR_FN LlirVal llir_shared_clone(LlirVal handle) {
    if (handle.tag != LLIR_VAL_SHARED || !handle.sh) return llir_val_nil();
    int cur = atomic_load_explicit(&handle.sh->strong, memory_order_acquire);
    while (cur > 0) {
        if (atomic_compare_exchange_weak_explicit(
                &handle.sh->strong, &cur, cur + 1, memory_order_acq_rel, memory_order_acquire)) {
            return handle;
        }
    }
    return llir_val_nil();
}

LLIR_FN LlirVal llir_shared_weak(LlirVal handle) {
    if (handle.tag != LLIR_VAL_SHARED || !handle.sh) return llir_val_nil();
    if (atomic_load_explicit(&handle.sh->strong, memory_order_acquire) <= 0) return llir_val_nil();
    atomic_fetch_add_explicit(&handle.sh->weak, 1, memory_order_relaxed);
    LlirVal w = { .tag = LLIR_VAL_WEAK, .sh = handle.sh };
    return w;
}

LLIR_FN LlirVal llir_shared_upgrade(LlirVal weak_handle) {
    if (weak_handle.tag != LLIR_VAL_WEAK || !weak_handle.sh) {
        return llir_result_fail("weak reference expired");
    }
    int cur = atomic_load_explicit(&weak_handle.sh->strong, memory_order_acquire);
    while (cur > 0) {
        if (atomic_compare_exchange_weak_explicit(
                &weak_handle.sh->strong, &cur, cur + 1, memory_order_acq_rel, memory_order_acquire)) {
            LlirVal s = { .tag = LLIR_VAL_SHARED, .sh = weak_handle.sh };
            return llir_result_ok(s);
        }
    }
    return llir_result_fail("weak reference expired");
}

LLIR_FN LlirVal llir_shared_get(LlirVal handle) {
    if (handle.tag != LLIR_VAL_SHARED || !handle.sh) return llir_val_nil();
    if (atomic_load_explicit(&handle.sh->strong, memory_order_acquire) <= 0) return llir_val_nil();
    return handle.sh->payload;
}

LLIR_FN int llir_shared_drop(LlirVal handle) {
    if (!handle.sh) return 0;
    if (handle.tag == LLIR_VAL_SHARED) {
        if (atomic_fetch_sub_explicit(&handle.sh->strong, 1, memory_order_acq_rel) == 1) {
            LlirVal payload = handle.sh->payload;
            handle.sh->payload = llir_val_nil();
            llir_heap_free_val(payload, 0);
            if (atomic_fetch_sub_explicit(&handle.sh->weak, 1, memory_order_acq_rel) == 1) {
                free(handle.sh);
            }
        }
        return 1;
    }
    if (handle.tag == LLIR_VAL_WEAK) {
        if (atomic_fetch_sub_explicit(&handle.sh->weak, 1, memory_order_acq_rel) == 1) {
            free(handle.sh);
        }
        return 1;
    }
    return 0;
}

typedef struct LlirMutex {
    atomic_int refs;
#ifdef LLIR_OS_RUNTIME
#ifdef _WIN32
    CRITICAL_SECTION cs;
#else
    pthread_mutex_t mu;
#endif
#endif
} LlirMutex;

LLIR_FN LlirVal llir_mutex_new(void) {
#ifdef LLIR_OS_RUNTIME
    LlirMutex* m = (LlirMutex*)calloc(1, sizeof(LlirMutex));
    if (!m) {
        llir_set_err("Mutex allocation failed");
        return llir_val_nil();
    }
    atomic_init(&m->refs, 1);
#ifdef _WIN32
    InitializeCriticalSection(&m->cs);
#else
    if (pthread_mutex_init(&m->mu, NULL) != 0) {
        free(m);
        llir_set_err("Mutex init failed");
        return llir_val_nil();
    }
#endif
    LlirVal v = { .tag = LLIR_VAL_MUTEX, .i = (int64_t)(intptr_t)m };
    return v;
#else
    return llir_val_nil();
#endif
}

LLIR_FN int llir_mutex_lock(LlirVal handle) {
#ifdef LLIR_OS_RUNTIME
    if (handle.tag != LLIR_VAL_MUTEX || !handle.i) return 0;
    LlirMutex* m = (LlirMutex*)(intptr_t)handle.i;
#ifdef _WIN32
    EnterCriticalSection(&m->cs);
#else
    pthread_mutex_lock(&m->mu);
#endif
    return 1;
#else
    (void)handle;
    return 0;
#endif
}

LLIR_FN int llir_mutex_unlock(LlirVal handle) {
#ifdef LLIR_OS_RUNTIME
    if (handle.tag != LLIR_VAL_MUTEX || !handle.i) return 0;
    LlirMutex* m = (LlirMutex*)(intptr_t)handle.i;
#ifdef _WIN32
    LeaveCriticalSection(&m->cs);
#else
    pthread_mutex_unlock(&m->mu);
#endif
    return 1;
#else
    (void)handle;
    return 0;
#endif
}

LLIR_FN int llir_mutex_drop(LlirVal handle) {
#ifdef LLIR_OS_RUNTIME
    if (handle.tag != LLIR_VAL_MUTEX || !handle.i) return 0;
    LlirMutex* m = (LlirMutex*)(intptr_t)handle.i;
    if (atomic_fetch_sub_explicit(&m->refs, 1, memory_order_acq_rel) == 1) {
#ifdef _WIN32
        DeleteCriticalSection(&m->cs);
#else
        pthread_mutex_destroy(&m->mu);
#endif
        free(m);
    }
    return 1;
#else
    (void)handle;
    return 0;
#endif
}

typedef struct LlirChannel {
    atomic_int refs;
    size_t cap;
    size_t head;
    size_t tail;
    size_t len;
    int closed;
    LlirVal* buf;
#ifdef LLIR_OS_RUNTIME
#ifdef _WIN32
    CRITICAL_SECTION cs;
    CONDITION_VARIABLE not_empty;
    CONDITION_VARIABLE not_full;
#else
    pthread_mutex_t mu;
    pthread_cond_t not_empty;
    pthread_cond_t not_full;
#endif
#endif
} LlirChannel;

LLIR_FN const char* llir_json_encode_val(LlirVal v);
LLIR_FN LlirVal llir_json_decode(const char* json);

LLIR_FN LlirVal llir_chan_new(int cap) {
#ifdef LLIR_OS_RUNTIME
    if (cap <= 0 || cap > 65536) {
        llir_set_err("invalid channel capacity");
        return llir_val_nil();
    }
    LlirChannel* ch = (LlirChannel*)calloc(1, sizeof(LlirChannel));
    if (!ch) {
        llir_set_err("Channel allocation failed");
        return llir_val_nil();
    }
    ch->buf = (LlirVal*)calloc((size_t)cap, sizeof(LlirVal));
    if (!ch->buf) {
        free(ch);
        llir_set_err("Channel buffer allocation failed");
        return llir_val_nil();
    }
    ch->cap = (size_t)cap;
    atomic_init(&ch->refs, 1);
#ifdef _WIN32
    InitializeCriticalSection(&ch->cs);
    InitializeConditionVariable(&ch->not_empty);
    InitializeConditionVariable(&ch->not_full);
#else
    if (pthread_mutex_init(&ch->mu, NULL) != 0) {
        free(ch->buf);
        free(ch);
        llir_set_err("Channel mutex init failed");
        return llir_val_nil();
    }
    if (pthread_cond_init(&ch->not_empty, NULL) != 0) {
        pthread_mutex_destroy(&ch->mu);
        free(ch->buf);
        free(ch);
        llir_set_err("Channel cond init failed");
        return llir_val_nil();
    }
    if (pthread_cond_init(&ch->not_full, NULL) != 0) {
        pthread_cond_destroy(&ch->not_empty);
        pthread_mutex_destroy(&ch->mu);
        free(ch->buf);
        free(ch);
        llir_set_err("Channel cond init failed");
        return llir_val_nil();
    }
#endif
    LlirVal v = { .tag = LLIR_VAL_CHAN, .i = (int64_t)(intptr_t)ch };
    return v;
#else
    (void)cap;
    return llir_val_nil();
#endif
}

LLIR_FN LlirVal llir_chan_send(LlirVal handle, LlirVal value) {
#ifdef LLIR_OS_RUNTIME
    if (handle.tag != LLIR_VAL_CHAN || !handle.i) {
        return llir_result_fail("invalid channel");
    }
    LlirChannel* ch = (LlirChannel*)(intptr_t)handle.i;
    LlirVal cloned = llir_val_nil();
    if (!llir_heap_clone_val(value, 0, &cloned)) {
        const char* err = llir_err_get();
        return llir_result_fail((err && err[0]) ? err : "channel clone failed");
    }
#ifdef _WIN32
    EnterCriticalSection(&ch->cs);
    while (ch->len == ch->cap && !ch->closed) {
        SleepConditionVariableCS(&ch->not_full, &ch->cs, INFINITE);
    }
    if (ch->closed) {
        LeaveCriticalSection(&ch->cs);
        llir_heap_free_val(cloned, 0);
        return llir_result_fail("channel closed");
    }
    ch->buf[ch->tail] = cloned;
    ch->tail = (ch->tail + 1) % ch->cap;
    ch->len++;
    WakeConditionVariable(&ch->not_empty);
    LeaveCriticalSection(&ch->cs);
#else
    pthread_mutex_lock(&ch->mu);
    while (ch->len == ch->cap && !ch->closed) {
        pthread_cond_wait(&ch->not_full, &ch->mu);
    }
    if (ch->closed) {
        pthread_mutex_unlock(&ch->mu);
        llir_heap_free_val(cloned, 0);
        return llir_result_fail("channel closed");
    }
    ch->buf[ch->tail] = cloned;
    ch->tail = (ch->tail + 1) % ch->cap;
    ch->len++;
    pthread_cond_signal(&ch->not_empty);
    pthread_mutex_unlock(&ch->mu);
#endif
    return llir_result_ok(llir_val_int(1));
#else
    (void)handle;
    (void)value;
    return llir_result_fail("channels require OS runtime");
#endif
}

LLIR_FN LlirVal llir_chan_recv(LlirVal handle) {
#ifdef LLIR_OS_RUNTIME
    if (handle.tag != LLIR_VAL_CHAN || !handle.i) {
        return llir_result_fail("invalid channel");
    }
    LlirChannel* ch = (LlirChannel*)(intptr_t)handle.i;
    LlirVal item = llir_val_nil();
#ifdef _WIN32
    EnterCriticalSection(&ch->cs);
    while (ch->len == 0 && !ch->closed) {
        SleepConditionVariableCS(&ch->not_empty, &ch->cs, INFINITE);
    }
    if (ch->len == 0 && ch->closed) {
        LeaveCriticalSection(&ch->cs);
        return llir_result_fail("channel closed");
    }
    item = ch->buf[ch->head];
    ch->buf[ch->head] = llir_val_nil();
    ch->head = (ch->head + 1) % ch->cap;
    ch->len--;
    WakeConditionVariable(&ch->not_full);
    LeaveCriticalSection(&ch->cs);
#else
    pthread_mutex_lock(&ch->mu);
    while (ch->len == 0 && !ch->closed) {
        pthread_cond_wait(&ch->not_empty, &ch->mu);
    }
    if (ch->len == 0 && ch->closed) {
        pthread_mutex_unlock(&ch->mu);
        return llir_result_fail("channel closed");
    }
    item = ch->buf[ch->head];
    ch->buf[ch->head] = llir_val_nil();
    ch->head = (ch->head + 1) % ch->cap;
    ch->len--;
    pthread_cond_signal(&ch->not_full);
    pthread_mutex_unlock(&ch->mu);
#endif
    LlirVal out = item;
    if (item.tag == LLIR_VAL_STR) {
        out = llir_val_str(item.s ? item.s : "");
        free(item.s);
    } else if (item.tag == LLIR_VAL_VEC || item.tag == LLIR_VAL_MAP) {
        const char* encoded = llir_json_encode_val(item);
        out = llir_json_decode(encoded);
        llir_heap_free_val(item, 0);
    }
    return llir_result_ok(out);
#else
    (void)handle;
    return llir_result_fail("channels require OS runtime");
#endif
}

LLIR_FN int llir_chan_close(LlirVal handle) {
#ifdef LLIR_OS_RUNTIME
    if (handle.tag != LLIR_VAL_CHAN || !handle.i) return 0;
    LlirChannel* ch = (LlirChannel*)(intptr_t)handle.i;
#ifdef _WIN32
    EnterCriticalSection(&ch->cs);
    ch->closed = 1;
    WakeAllConditionVariable(&ch->not_empty);
    WakeAllConditionVariable(&ch->not_full);
    LeaveCriticalSection(&ch->cs);
#else
    pthread_mutex_lock(&ch->mu);
    ch->closed = 1;
    pthread_cond_broadcast(&ch->not_empty);
    pthread_cond_broadcast(&ch->not_full);
    pthread_mutex_unlock(&ch->mu);
#endif
    return 1;
#else
    (void)handle;
    return 0;
#endif
}

LLIR_FN int llir_chan_drop(LlirVal handle) {
#ifdef LLIR_OS_RUNTIME
    if (handle.tag != LLIR_VAL_CHAN || !handle.i) return 0;
    LlirChannel* ch = (LlirChannel*)(intptr_t)handle.i;
    if (atomic_fetch_sub_explicit(&ch->refs, 1, memory_order_acq_rel) == 1) {
        while (ch->len > 0) {
            LlirVal item = ch->buf[ch->head];
            ch->head = (ch->head + 1) % ch->cap;
            ch->len--;
            llir_heap_free_val(item, 0);
        }
        free(ch->buf);
#ifdef _WIN32
        DeleteCriticalSection(&ch->cs);
#else
        pthread_cond_destroy(&ch->not_full);
        pthread_cond_destroy(&ch->not_empty);
        pthread_mutex_destroy(&ch->mu);
#endif
        free(ch);
    }
    return 1;
#else
    (void)handle;
    return 0;
#endif
}

LLIR_FN LlirDynVec* llir_dynmap_keys(const LlirDynMap* dm) {
    LlirDynVec* keys = llir_dynvec_new();
    if (!keys || !dm || !dm->buckets || (dm->flags & (LLIR_DYNMAP_RESULT | LLIR_DYNMAP_STRUCT)) != 0) return keys;
    for (size_t i = 0; i < dm->cap; i++) {
        LlirDynMapEntry* cur = dm->buckets[i];
        while (cur) {
            llir_dynvec_push(keys, llir_val_str(cur->key));
            cur = cur->next;
        }
    }
    return keys;
}

LLIR_FN int llir_map_has(const LlirMap* m, const char* key) {
    return llir_map_get(m, key) != NULL ? 1 : 0;
}

LLIR_FN LlirDynVec* llir_map_keys(const LlirMap* m) {
    LlirDynVec* keys = llir_dynvec_new();
    if (!keys || !m || !m->buckets) return keys;
    for (size_t i = 0; i < m->cap; i++) {
        LlirMapEntry* cur = m->buckets[i];
        while (cur) {
            llir_dynvec_push(keys, llir_val_str(cur->key));
            cur = cur->next;
        }
    }
    return keys;
}

#ifdef LLIR_OS_RUNTIME
LLIR_FN void llir_s3_load_sym(llir_s3_lib_t lib, const char *name, void *dst,
                              size_t sz) {
#ifdef _WIN32
    FARPROC p = GetProcAddress(lib, name);
    memcpy(dst, &p, sz);
#else
    void *p = dlsym(lib, name);
    memcpy(dst, &p, sz);
#endif
}
#endif

/* Thread pool & exit cleanup live in rt_threads.c */
