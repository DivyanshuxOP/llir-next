#include "rt_prelude.h"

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
LLIR_GLOBAL _Thread_local LlirScratch g_llir_scratch = {NULL, 0, 0};
LLIR_GLOBAL _Thread_local int g_llir_json_encode_failed = 0;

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

LLIR_FN size_t llir_req_memory_limit(void) {
    const char* env = getenv("LLIR_REQ_MEMORY_LIMIT");
    if (env && env[0] >= '1' && env[0] <= '9') {
        size_t v = (size_t)strtoull(env, NULL, 10);
        if (v >= 65536U && v <= 512U * 1024U * 1024U) return v;
    }
    return LLIR_REQ_DEFAULT_LIMIT;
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
    if (g_llir_scratch.buf != NULL) {
        uintptr_t p = (uintptr_t)ptr;
        uintptr_t lo = (uintptr_t)g_llir_scratch.buf;
        uintptr_t hi = lo + g_llir_scratch.cap;
        if (p >= lo && p < hi) return 1;
    }
    return 0;
}

LLIR_FN void llir_scratch_reset(void) {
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
    LlirReqArena* ra = &g_llir_req_arena_storage;
    LlirReqSlab* first = ra->head;
    if (!first) return;
    LlirReqSlab* s = first->next;
    while (s != NULL) {
        LlirReqSlab* nxt = s->next;
        free(s);
        s = nxt;
    }
    first->next = NULL;
    first->used = 0;
    ra->current = first;
    ra->last_hdr = NULL;
    ra->total_used = 0;
    ra->total_capacity = first->capacity;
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
    llir_http_thread_cleanup();
    llir_req_arena_leave();
    llir_scratch_reset();
    if (g_llir_scratch.buf != NULL) {
        free(g_llir_scratch.buf);
        g_llir_scratch.buf = NULL;
        g_llir_scratch.cap = 0;
    }
}

LLIR_FN void llir_cleanup(void) {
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

LLIR_FN void* llir_alloc(size_t size) {
    if (g_llir_req_arena != NULL) {
        return llir_req_arena_alloc(g_llir_req_arena, size);
    }
    return llir_arena_alloc(&g_llir_arena, size);
}

LLIR_FN void* llir_realloc(void* ptr, size_t new_size) {
    if (!ptr) {
        return llir_alloc(new_size);
    }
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

/* =========================================================================
 * 5. Lightweight JSON Extractor (llir_json_get)
 * ========================================================================= */

#define LLIR_JSON_MAX_DEPTH 128

LLIR_FN const char* llir_json_skip_ws(const char* p) {
    while (*p == ' ' || *p == '\t' || *p == '\n' || *p == '\r') {
        p++;
    }
    return p;
}

LLIR_FN int llir_hex_val(char c) {
    if (c >= '0' && c <= '9') return c - '0';
    if (c >= 'a' && c <= 'f') return 10 + (c - 'a');
    if (c >= 'A' && c <= 'F') return 10 + (c - 'A');
    return -1;
}

LLIR_FN char* llir_json_parse_string(const char** pp) {
    const char* p = *pp;
    if (*p != '"') {
        return NULL;
    }
    p++;

    const char* scan = p;
    size_t max_bytes = 0;
    while (*scan != '\0' && *scan != '"') {
        if (*scan == '\\') {
            scan++;
            if (*scan == '\0') {
                return NULL;
            }
            if (*scan == 'u') {
                for (int i = 1; i <= 4; i++) {
                    if (llir_hex_val(scan[i]) < 0) {
                        return NULL;
                    }
                }
                scan += 5;
                max_bytes += 3;
                continue;
            }
            scan++;
            max_bytes += 1;
        } else {
            if ((unsigned char)*scan < 0x20) {
                return NULL;
            }
            scan++;
            max_bytes += 1;
        }
    }
    if (*scan != '"') {
        return NULL;
    }

    char* out = (char*)llir_scratch_alloc(max_bytes + 1);
    if (!out) {
        return NULL;
    }

    size_t wi = 0;
    while (p < scan) {
        if (*p == '\\') {
            p++;
            switch (*p) {
                case '"':  out[wi++] = '"';  p++; break;
                case '\\': out[wi++] = '\\'; p++; break;
                case '/':  out[wi++] = '/';  p++; break;
                case 'b':  out[wi++] = '\b'; p++; break;
                case 'f':  out[wi++] = '\f'; p++; break;
                case 'n':  out[wi++] = '\n'; p++; break;
                case 'r':  out[wi++] = '\r'; p++; break;
                case 't':  out[wi++] = '\t'; p++; break;
                case 'u': {
                    unsigned int cp = (unsigned int)(
                        (llir_hex_val(p[1]) << 12) |
                        (llir_hex_val(p[2]) << 8)  |
                        (llir_hex_val(p[3]) << 4)  |
                        llir_hex_val(p[4])
                    );
                    p += 5;
                    if (cp <= 0x7F) {
                        out[wi++] = (char)cp;
                    } else if (cp <= 0x7FF) {
                        out[wi++] = (char)(0xC0 | (cp >> 6));
                        out[wi++] = (char)(0x80 | (cp & 0x3F));
                    } else {
                        out[wi++] = (char)(0xE0 | (cp >> 12));
                        out[wi++] = (char)(0x80 | ((cp >> 6) & 0x3F));
                        out[wi++] = (char)(0x80 | (cp & 0x3F));
                    }
                    break;
                }
                default:
                    return NULL;
            }
        } else {
            out[wi++] = *p++;
        }
    }
    out[wi] = '\0';
    *pp = scan + 1;
    return out;
}

LLIR_FN int llir_json_skip_string(const char** pp) {
    const char* p = *pp;
    if (*p != '"') {
        return 0;
    }
    p++;
    while (*p != '\0' && *p != '"') {
        if (*p == '\\') {
            p++;
            if (*p == '\0') {
                return 0;
            }
            if (*p == 'u') {
                for (int i = 1; i <= 4; i++) {
                    if (llir_hex_val(p[i]) < 0) {
                        return 0;
                    }
                }
                p += 5;
                continue;
            }
        } else if ((unsigned char)*p < 0x20) {
            return 0;
        }
        p++;
    }
    if (*p != '"') {
        return 0;
    }
    *pp = p + 1;
    return 1;
}

LLIR_FN int llir_json_is_delim(char c) {
    return c == ',' || c == '}' || c == ']' ||
           c == ' ' || c == '\t' || c == '\n' || c == '\r';
}

LLIR_FN int llir_json_skip_value(const char** pp) {
    const char* p = llir_json_skip_ws(*pp);
    if (*p == '\0') {
        return 0;
    }

    if (*p == '"') {
        if (!llir_json_skip_string(&p)) {
            return 0;
        }
        *pp = p;
        return 1;
    }

    if (*p == '{' || *p == '[') {
        char stack[LLIR_JSON_MAX_DEPTH];
        int sp = 0;
        stack[sp++] = (*p == '{') ? '}' : ']';
        p++;

        while (sp > 0) {
            if (*p == '\0') {
                return 0;
            }
            if (*p == '"') {
                if (!llir_json_skip_string(&p)) {
                    return 0;
                }
                continue;
            }
            if (*p == '{' || *p == '[') {
                if (sp >= LLIR_JSON_MAX_DEPTH) {
                    return 0;
                }
                stack[sp++] = (*p == '{') ? '}' : ']';
                p++;
                continue;
            }
            if (*p == '}' || *p == ']') {
                if (*p != stack[sp - 1]) {
                    return 0;
                }
                sp--;
                p++;
                continue;
            }
            p++;
        }
        *pp = p;
        return 1;
    }

    if (*p == '-' || (*p >= '0' && *p <= '9')) {
        if (*p == '-') {
            p++;
            if (*p < '0' || *p > '9') {
                return 0;
            }
        }
        while (*p >= '0' && *p <= '9') p++;
        if (*p == '.') {
            p++;
            if (*p < '0' || *p > '9') return 0;
            while (*p >= '0' && *p <= '9') p++;
        }
        if (*p == 'e' || *p == 'E') {
            p++;
            if (*p == '+' || *p == '-') p++;
            if (*p < '0' || *p > '9') return 0;
            while (*p >= '0' && *p <= '9') p++;
        }
        if (*p != '\0' && !llir_json_is_delim(*p)) {
            return 0;
        }
        *pp = p;
        return 1;
    }

    if (strncmp(p, "true", 4) == 0 && (p[4] == '\0' || llir_json_is_delim(p[4]))) {
        *pp = p + 4;
        return 1;
    }
    if (strncmp(p, "false", 5) == 0 && (p[5] == '\0' || llir_json_is_delim(p[5]))) {
        *pp = p + 5;
        return 1;
    }
    if (strncmp(p, "null", 4) == 0 && (p[4] == '\0' || llir_json_is_delim(p[4]))) {
        *pp = p + 4;
        return 1;
    }

    return 0;
}

LLIR_FN const char* llir_json_extract_value(const char* p) {
    p = llir_json_skip_ws(p);
    if (*p == '\0') {
        return NULL;
    }
    if (*p == '"') {
        const char* cur = p;
        return llir_json_parse_string(&cur);
    }
    const char* start = p;
    const char* end = p;
    if (!llir_json_skip_value(&end)) {
        return NULL;
    }
    if (end <= start) {
        return NULL;
    }
    return llir_scratch_strndup(start, (size_t)(end - start));
}

LLIR_FN const char* llir_json_get(const char* json, const char* key) {
    if (!json || !key || key[0] == '\0') {
        return NULL;
    }

    const char* obj = llir_json_skip_ws(json);
    const char* kpos = key;

    for (int depth = 0; depth < LLIR_JSON_MAX_DEPTH; depth++) {
        const char* dot = strchr(kpos, '.');
        size_t seg_len = dot ? (size_t)(dot - kpos) : strlen(kpos);
        if (seg_len == 0) {
            return NULL;
        }

        obj = llir_json_skip_ws(obj);
        if (*obj != '{') {
            return NULL;
        }
        obj++;
        obj = llir_json_skip_ws(obj);

        if (*obj == '}') {
            return NULL;
        }

        int found_next = 0;
        while (*obj != '\0') {
            obj = llir_json_skip_ws(obj);
            if (*obj != '"') {
                return NULL;
            }
            char* field_name = llir_json_parse_string(&obj);
            if (!field_name) {
                return NULL;
            }
            int key_match = (strlen(field_name) == seg_len &&
                             memcmp(field_name, kpos, seg_len) == 0);

            obj = llir_json_skip_ws(obj);
            if (*obj != ':') {
                return NULL;
            }
            obj++;
            obj = llir_json_skip_ws(obj);
            if (*obj == '\0') {
                return NULL;
            }

            if (key_match) {
                if (!dot) {
                    const char* val_end = obj;
                    const char* extracted = llir_json_extract_value(obj);
                    if (!extracted) {
                        return NULL;
                    }
                    if (!llir_json_skip_value(&val_end)) {
                        return NULL;
                    }
                    val_end = llir_json_skip_ws(val_end);
                    if (*val_end != ',' && *val_end != '}') {
                        return NULL;
                    }
                    return extracted;
                }
                kpos = dot + 1;
                found_next = 1;
                break;
            }

            if (!llir_json_skip_value(&obj)) {
                return NULL;
            }
            obj = llir_json_skip_ws(obj);
            if (*obj == ',') {
                obj++;
                continue;
            }
            if (*obj == '}') {
                return NULL;
            }
            return NULL;
        }

        if (!found_next) {
            return NULL;
        }
    }

    return NULL;
}


/* =========================================================================
 * 7. Safe Arithmetic, Bounds-Checked Arrays, KV/File I/O
 * ========================================================================= */

/* Map modulo-2^32 results without an out-of-range unsigned-to-signed cast. */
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

static char g_llir_fs_root[1024] = "";
static int g_llir_fs_root_invalid = 0;

LLIR_FN void llir_fs_set_root(const char* root) {
    if (!root || root[0] == '\0') {
        g_llir_fs_root[0] = '\0';
        g_llir_fs_root_invalid = 0;
        return;
    }
    size_t root_len = strlen(root);
    if (root_len >= sizeof(g_llir_fs_root)) {
        g_llir_fs_root[0] = '\0';
        g_llir_fs_root_invalid = 1;
        return;
    }
    memcpy(g_llir_fs_root, root, root_len + 1);
    g_llir_fs_root_invalid = 0;
}

LLIR_FN int llir_fs_resolve_safe(const char* path, char* out, size_t out_cap) {
    if (g_llir_fs_root_invalid || !path || !out || out_cap < 4 || path[0] == '\0') return 0;
    const char* root = NULL;
    if (g_llir_fs_root[0] != '\0') {
        root = g_llir_fs_root;
    } else {
#ifdef LLIR_FS_ROOT
        root = LLIR_FS_ROOT;
#else
        root = getenv("LLIR_FS_ROOT");
#endif
    }
    if (!root || root[0] == '\0') {
        size_t plen = strlen(path);
        if (plen >= out_cap) return 0;
        memcpy(out, path, plen + 1);
        return 1;
    }
    /* Reject absolute paths, UNC/device paths, drive letters, ADS colons, and .. segments */
    if (path[0] == '/' || path[0] == '\\' || strchr(path, ':') != NULL) {
        return 0;
    }
    const char* p = path;
    while (*p) {
        if (p[0] == '.' && p[1] == '.' &&
            (p == path || p[-1] == '/' || p[-1] == '\\') &&
            (p[2] == '\0' || p[2] == '/' || p[2] == '\\')) {
            return 0;
        }
        p++;
    }
#ifdef _WIN32
    char canon_root[1024];
    if (!_fullpath(canon_root, root, sizeof(canon_root))) return 0;
    DWORD rattr = GetFileAttributesA(canon_root);
    if (rattr != INVALID_FILE_ATTRIBUTES && (rattr & FILE_ATTRIBUTE_REPARSE_POINT) != 0) return 0;
    size_t rlen = strlen(canon_root);
    while (rlen > 3 && (canon_root[rlen - 1] == '\\' || canon_root[rlen - 1] == '/')) {
        canon_root[--rlen] = '\0';
    }
    char joined[1024];
    if (snprintf(joined, sizeof(joined), "%s\\%s", canon_root, path) >= (int)sizeof(joined)) return 0;
    if (!_fullpath(out, joined, out_cap)) return 0;
    if (strncmp(out, canon_root, rlen) != 0) return 0;
    int root_has_sep = canon_root[rlen - 1] == '\\' || canon_root[rlen - 1] == '/';
    if (!root_has_sep && out[rlen] != '\0' && out[rlen] != '\\' && out[rlen] != '/') return 0;
    /* Reject reparse points on any existing component under canon_root */
    char probe[1024];
    snprintf(probe, sizeof(probe), "%s", out);
    for (size_t i = rlen + 1; probe[i] != '\0'; i++) {
        if (probe[i] == '\\' || probe[i] == '/') {
            char saved = probe[i];
            probe[i] = '\0';
            DWORD pattr = GetFileAttributesA(probe);
            probe[i] = saved;
            if (pattr != INVALID_FILE_ATTRIBUTES && (pattr & FILE_ATTRIBUTE_REPARSE_POINT) != 0) return 0;
        }
    }
    DWORD tattr = GetFileAttributesA(out);
    if (tattr != INVALID_FILE_ATTRIBUTES && (tattr & FILE_ATTRIBUTE_REPARSE_POINT) != 0) return 0;
#else
    char* canon_root = realpath(root, NULL);
    if (!canon_root) return 0;
    size_t rlen = strlen(canon_root);
    while (rlen > 1 && canon_root[rlen - 1] == '/') {
        canon_root[--rlen] = '\0';
    }
    if (snprintf(out, out_cap, "%s/%s", canon_root, path) >= (int)out_cap) {
        free(canon_root);
        return 0;
    }
    char* canon_target = realpath(out, NULL);
    if (canon_target) {
        int ok = (strncmp(canon_target, canon_root, rlen) == 0 &&
                  (canon_target[rlen] == '\0' || canon_target[rlen] == '/') &&
                  strlen(canon_target) < out_cap);
        if (ok) {
            strcpy(out, canon_target);
        }
        free(canon_target);
        free(canon_root);
        return ok;
    } else {
        /* Target may not exist yet (FW/Mkdir): verify parent directory realpath if it exists */
        char parent_buf[1024];
        snprintf(parent_buf, sizeof(parent_buf), "%s", out);
        char* slash = strrchr(parent_buf, '/');
        if (slash && slash > parent_buf) {
            *slash = '\0';
            char* canon_parent = realpath(parent_buf, NULL);
            if (canon_parent) {
                int ok = (strncmp(canon_parent, canon_root, rlen) == 0 &&
                          (canon_parent[rlen] == '\0' || canon_parent[rlen] == '/'));
                free(canon_parent);
                if (!ok) {
                    free(canon_root);
                    return 0;
                }
            }
        }
    }
    free(canon_root);
#endif
    return 1;
}

static const char* llir_fs_get_configured_root(int* out_invalid) {
    if (g_llir_fs_root_invalid) {
        if (out_invalid) *out_invalid = 1;
        return NULL;
    }
    if (out_invalid) *out_invalid = 0;
    if (g_llir_fs_root[0] != '\0') return g_llir_fs_root;
#ifdef LLIR_FS_ROOT
    return LLIR_FS_ROOT;
#else
    return getenv("LLIR_FS_ROOT");
#endif
}

static int llir_fs_validate_rel_path(const char* path) {
    if (!path || path[0] == '\0') return 0;
    if (path[0] == '/' || path[0] == '\\' || strchr(path, ':') != NULL) {
        return 0;
    }
    const char* p = path;
    while (*p) {
        if (p[0] == '.' && p[1] == '.' &&
            (p == path || p[-1] == '/' || p[-1] == '\\') &&
            (p[2] == '\0' || p[2] == '/' || p[2] == '\\')) {
            return 0;
        }
        p++;
    }
    return 1;
}

#ifdef LLIR_FS_TEST_HOOK
extern void llir_fs_test_before_leaf_open(void);
#endif

#if defined(_WIN32) && defined(LLIR_OS_RUNTIME)
#include <fcntl.h>
#include <io.h>

static int llir_win_verify_handle_under_root(
    HANDLE h, const WCHAR* root_final, size_t root_len,
    int expect_dir, WCHAR* out_final, size_t out_cap
) {
    if (h == INVALID_HANDLE_VALUE || !root_final || root_len == 0) return 0;
    FILE_ATTRIBUTE_TAG_INFO tag_info;
    memset(&tag_info, 0, sizeof(tag_info));
    if (!GetFileInformationByHandleEx(h, FileAttributeTagInfo, &tag_info, sizeof(tag_info))) {
        return 0;
    }
    if ((tag_info.FileAttributes & FILE_ATTRIBUTE_REPARSE_POINT) != 0) {
        return 0;
    }
    if (expect_dir > 0 && (tag_info.FileAttributes & FILE_ATTRIBUTE_DIRECTORY) == 0) {
        return 0;
    }
    if (expect_dir == 0 && (tag_info.FileAttributes & FILE_ATTRIBUTE_DIRECTORY) != 0) {
        return 0;
    }
    WCHAR tmp_final[1024];
    WCHAR* dst = out_final ? out_final : tmp_final;
    DWORD cap = out_final ? (DWORD)out_cap : (DWORD)(sizeof(tmp_final) / sizeof(tmp_final[0]));
    DWORD flen = GetFinalPathNameByHandleW(h, dst, cap, FILE_NAME_NORMALIZED | VOLUME_NAME_DOS);
    if (flen == 0 || flen >= cap) return 0;
    if (_wcsnicmp(dst, root_final, root_len) != 0) return 0;
    int root_has_sep = root_final[root_len - 1] == L'\\';
    if (!root_has_sep && dst[root_len] != L'\0' && dst[root_len] != L'\\') return 0;
    return 1;
}

static void llir_win_close_dir_handles(HANDLE* handles, size_t count) {
    while (count > 0) {
        CloseHandle(handles[--count]);
    }
}

static int llir_win_join_path(WCHAR* out, size_t out_cap, const WCHAR* base, const WCHAR* leaf) {
    size_t base_len = wcslen(base);
    const WCHAR* sep = (base_len > 0 && base[base_len - 1] == L'\\') ? L"" : L"\\";
    int n = _snwprintf(out, out_cap, L"%ls%ls%ls", base, sep, leaf);
    return n > 0 && (size_t)n < out_cap;
}

typedef struct LlirWinWalkState {
    HANDLE dir_handles[512];
    size_t dir_count;
    WCHAR root_final[1024];
    DWORD root_len;
    WCHAR cur_dir[1024];
    WCHAR leaf_name[1024];
} LlirWinWalkState;

static int llir_win_walk_parent_beneath(
    const char* root, const char* rel_path, int allow_dot, LlirWinWalkState* st
) {
    if (!root || !rel_path || !st || !llir_fs_validate_rel_path(rel_path)) return 0;
    WCHAR w_root[1024];
    WCHAR w_rel[1024];
    if (MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, root, -1, w_root, 1024) <= 0) return 0;
    if (MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, rel_path, -1, w_rel, 1024) <= 0) return 0;

    st->dir_count = 0;
    HANDLE hRoot = CreateFileW(
        w_root,
        FILE_LIST_DIRECTORY | FILE_READ_ATTRIBUTES,
        FILE_SHARE_READ | FILE_SHARE_WRITE,
        NULL,
        OPEN_EXISTING,
        FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
        NULL
    );
    if (hRoot == INVALID_HANDLE_VALUE) return 0;

    FILE_ATTRIBUTE_TAG_INFO root_tag;
    memset(&root_tag, 0, sizeof(root_tag));
    if (!GetFileInformationByHandleEx(hRoot, FileAttributeTagInfo, &root_tag, sizeof(root_tag)) ||
        (root_tag.FileAttributes & FILE_ATTRIBUTE_REPARSE_POINT) != 0 ||
        (root_tag.FileAttributes & FILE_ATTRIBUTE_DIRECTORY) == 0) {
        CloseHandle(hRoot);
        return 0;
    }

    DWORD rlen = GetFinalPathNameByHandleW(hRoot, st->root_final, 1024, FILE_NAME_NORMALIZED | VOLUME_NAME_DOS);
    if (rlen == 0 || rlen >= 1024) {
        CloseHandle(hRoot);
        return 0;
    }
    while (rlen > 7 && st->root_final[rlen - 1] == L'\\') {
        st->root_final[--rlen] = L'\0';
    }
    st->root_len = rlen;
    st->dir_handles[st->dir_count++] = hRoot;

    for (size_t i = 0; w_rel[i] != L'\0'; i++) {
        if (w_rel[i] == L'/') w_rel[i] = L'\\';
    }
    if (allow_dot) {
        size_t wlen = wcslen(w_rel);
        while (wlen > 0 && w_rel[wlen - 1] == L'\\') {
            w_rel[--wlen] = L'\0';
        }
        if (wlen == 0) {
            llir_win_close_dir_handles(st->dir_handles, st->dir_count);
            st->dir_count = 0;
            return 0;
        }
    }

    wcsncpy(st->cur_dir, st->root_final, 1023);
    st->cur_dir[1023] = L'\0';

    WCHAR* comp = w_rel;
    for (;;) {
        WCHAR* sep = wcschr(comp, L'\\');
        if (sep) *sep = L'\0';
        if (wcscmp(comp, L"..") == 0 || wcschr(comp, L':') != NULL) {
            llir_win_close_dir_handles(st->dir_handles, st->dir_count);
            st->dir_count = 0;
            return 0;
        }
        if (comp[0] == L'\0' || wcscmp(comp, L".") == 0) {
            if (sep) {
                comp = sep + 1;
                continue;
            }
            if (!allow_dot) {
                llir_win_close_dir_handles(st->dir_handles, st->dir_count);
                st->dir_count = 0;
                return 0;
            }
            st->leaf_name[0] = L'\0';
            return 1;
        }
        if (sep) {
            WCHAR next_dir[1024];
            if (!llir_win_join_path(next_dir, 1024, st->cur_dir, comp)) {
                llir_win_close_dir_handles(st->dir_handles, st->dir_count);
                st->dir_count = 0;
                return 0;
            }
            HANDLE hDir = CreateFileW(
                next_dir,
                FILE_LIST_DIRECTORY | FILE_READ_ATTRIBUTES,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                NULL,
                OPEN_EXISTING,
                FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
                NULL
            );
            if (hDir == INVALID_HANDLE_VALUE) {
                llir_win_close_dir_handles(st->dir_handles, st->dir_count);
                st->dir_count = 0;
                return 0;
            }
            WCHAR verified_dir[1024];
            int ok = llir_win_verify_handle_under_root(
                hDir, st->root_final, (size_t)st->root_len, 1, verified_dir, 1024
            );
            if (!ok || st->dir_count >= sizeof(st->dir_handles) / sizeof(st->dir_handles[0])) {
                CloseHandle(hDir);
                llir_win_close_dir_handles(st->dir_handles, st->dir_count);
                st->dir_count = 0;
                return 0;
            }
            st->dir_handles[st->dir_count++] = hDir;
            wcsncpy(st->cur_dir, verified_dir, 1023);
            st->cur_dir[1023] = L'\0';
            comp = sep + 1;
            continue;
        }
        break;
    }

    size_t leaf_len = wcslen(comp);
    if (leaf_len == 0 || leaf_len >= 1024) {
        llir_win_close_dir_handles(st->dir_handles, st->dir_count);
        st->dir_count = 0;
        return 0;
    }
    memcpy(st->leaf_name, comp, (leaf_len + 1) * sizeof(WCHAR));
    return 1;
}

static FILE* llir_win_fopen_beneath(const char* root, const char* rel_path, const char* mode) {
    if (!root || !rel_path || !mode) return NULL;
    size_t mode_len = strlen(mode);
    if (mode_len == 0) return NULL;
    int plus = 0;
    int is_binary = 0;
    int is_text = 0;
    int exclusive = 0;
    for (size_t i = 1; i < mode_len; i++) {
        switch (mode[i]) {
            case '+':
                if (plus) return NULL;
                plus = 1;
                break;
            case 'b':
                if (is_binary || is_text) return NULL;
                is_binary = 1;
                break;
            case 't':
                if (is_binary || is_text) return NULL;
                is_text = 1;
                break;
            case 'x':
                if (exclusive) return NULL;
                exclusive = 1;
                break;
            default:
                return NULL;
        }
    }
    int is_read = mode[0] == 'r';
    int is_write = mode[0] == 'w';
    int is_append = mode[0] == 'a';
    if (!is_read && !is_write && !is_append) return NULL;
    if (exclusive && !is_write) return NULL;

    LlirWinWalkState st;
    if (!llir_win_walk_parent_beneath(root, rel_path, 0, &st)) return NULL;

    WCHAR leaf_path[1024];
    if (!llir_win_join_path(leaf_path, 1024, st.cur_dir, st.leaf_name)) {
        llir_win_close_dir_handles(st.dir_handles, st.dir_count);
        return NULL;
    }

    DWORD access = FILE_READ_ATTRIBUTES;
    if (is_read || plus) access |= GENERIC_READ;
    if (is_write || is_append || plus) access |= GENERIC_WRITE;
    DWORD disp = is_write ? (exclusive ? CREATE_NEW : OPEN_ALWAYS) :
        (is_append ? OPEN_ALWAYS : OPEN_EXISTING);
#ifdef LLIR_FS_TEST_HOOK
    llir_fs_test_before_leaf_open();
#endif
    HANDLE hFile = CreateFileW(
        leaf_path,
        access,
        FILE_SHARE_READ | FILE_SHARE_WRITE,
        NULL,
        disp,
        FILE_ATTRIBUTE_NORMAL | FILE_FLAG_OPEN_REPARSE_POINT,
        NULL
    );
    if (hFile == INVALID_HANDLE_VALUE) {
        llir_win_close_dir_handles(st.dir_handles, st.dir_count);
        return NULL;
    }

    if (!llir_win_verify_handle_under_root(hFile, st.root_final, (size_t)st.root_len, 0, NULL, 0)) {
        CloseHandle(hFile);
        llir_win_close_dir_handles(st.dir_handles, st.dir_count);
        return NULL;
    }

    if (is_write) {
        if (!SetEndOfFile(hFile)) {
            CloseHandle(hFile);
            llir_win_close_dir_handles(st.dir_handles, st.dir_count);
            return NULL;
        }
    } else if (is_append) {
        LARGE_INTEGER zero;
        zero.QuadPart = 0;
        if (!SetFilePointerEx(hFile, zero, NULL, plus ? FILE_BEGIN : FILE_END)) {
            CloseHandle(hFile);
            llir_win_close_dir_handles(st.dir_handles, st.dir_count);
            return NULL;
        }
    }

    int crt_flags = (is_binary ? _O_BINARY : _O_TEXT) |
        ((plus ? _O_RDWR : ((is_write || is_append) ? _O_WRONLY : _O_RDONLY))) |
        (is_append ? _O_APPEND : 0);
    int crt_fd = _open_osfhandle((intptr_t)hFile, crt_flags);
    if (crt_fd < 0) {
        CloseHandle(hFile);
        llir_win_close_dir_handles(st.dir_handles, st.dir_count);
        return NULL;
    }
    FILE* f = _fdopen(crt_fd, mode);
    if (!f) {
        _close(crt_fd);
        llir_win_close_dir_handles(st.dir_handles, st.dir_count);
        return NULL;
    }
    llir_win_close_dir_handles(st.dir_handles, st.dir_count);
    return f;
}

static int llir_win_exists_beneath(const char* root, const char* rel_path) {
    LlirWinWalkState st;
    if (!llir_win_walk_parent_beneath(root, rel_path, 1, &st)) return 0;
    if (st.leaf_name[0] == L'\0') {
#ifdef LLIR_FS_TEST_HOOK
        llir_fs_test_before_leaf_open();
#endif
        int ok = llir_win_verify_handle_under_root(
            st.dir_handles[st.dir_count - 1], st.root_final, (size_t)st.root_len, 1, NULL, 0
        );
        llir_win_close_dir_handles(st.dir_handles, st.dir_count);
        return ok ? 1 : 0;
    }
    WCHAR leaf_path[1024];
    if (!llir_win_join_path(leaf_path, 1024, st.cur_dir, st.leaf_name)) {
        llir_win_close_dir_handles(st.dir_handles, st.dir_count);
        return 0;
    }
#ifdef LLIR_FS_TEST_HOOK
    llir_fs_test_before_leaf_open();
#endif
    HANDLE hLeaf = CreateFileW(
        leaf_path,
        FILE_READ_ATTRIBUTES,
        FILE_SHARE_READ | FILE_SHARE_WRITE,
        NULL,
        OPEN_EXISTING,
        FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
        NULL
    );
    if (hLeaf == INVALID_HANDLE_VALUE) {
        llir_win_close_dir_handles(st.dir_handles, st.dir_count);
        return 0;
    }
    int ok = llir_win_verify_handle_under_root(hLeaf, st.root_final, (size_t)st.root_len, -1, NULL, 0);
    CloseHandle(hLeaf);
    llir_win_close_dir_handles(st.dir_handles, st.dir_count);
    return ok ? 1 : 0;
}

static int llir_win_mkdir_beneath(const char* root, const char* rel_path) {
    LlirWinWalkState st;
    if (!llir_win_walk_parent_beneath(root, rel_path, 1, &st)) return -1;
    if (st.leaf_name[0] == L'\0') {
#ifdef LLIR_FS_TEST_HOOK
        llir_fs_test_before_leaf_open();
#endif
        int ok = llir_win_verify_handle_under_root(
            st.dir_handles[st.dir_count - 1], st.root_final, (size_t)st.root_len, 1, NULL, 0
        );
        llir_win_close_dir_handles(st.dir_handles, st.dir_count);
        return ok ? 0 : -1;
    }
    WCHAR leaf_path[1024];
    if (!llir_win_join_path(leaf_path, 1024, st.cur_dir, st.leaf_name)) {
        llir_win_close_dir_handles(st.dir_handles, st.dir_count);
        return -1;
    }
#ifdef LLIR_FS_TEST_HOOK
    llir_fs_test_before_leaf_open();
#endif
    BOOL created = CreateDirectoryW(leaf_path, NULL);
    DWORD err = created ? ERROR_SUCCESS : GetLastError();
    if (!created && err != ERROR_ALREADY_EXISTS) {
        llir_win_close_dir_handles(st.dir_handles, st.dir_count);
        return -1;
    }
    HANDLE hLeaf = CreateFileW(
        leaf_path,
        FILE_READ_ATTRIBUTES,
        FILE_SHARE_READ | FILE_SHARE_WRITE,
        NULL,
        OPEN_EXISTING,
        FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
        NULL
    );
    if (hLeaf == INVALID_HANDLE_VALUE) {
        llir_win_close_dir_handles(st.dir_handles, st.dir_count);
        return -1;
    }
    int ok = llir_win_verify_handle_under_root(hLeaf, st.root_final, (size_t)st.root_len, 1, NULL, 0);
    CloseHandle(hLeaf);
    llir_win_close_dir_handles(st.dir_handles, st.dir_count);
    return ok ? 0 : -1;
}

static void llir_win_dir_list_beneath(
    const char* root, const char* rel_path, void (*emit_cb)(void*, const char*), void* ctx
) {
    if (!emit_cb) return;
    LlirWinWalkState st;
    if (!llir_win_walk_parent_beneath(root, rel_path, 1, &st)) return;

    HANDLE hDir = INVALID_HANDLE_VALUE;
    int close_hdir = 0;
    if (st.leaf_name[0] == L'\0') {
#ifdef LLIR_FS_TEST_HOOK
        llir_fs_test_before_leaf_open();
#endif
        hDir = st.dir_handles[st.dir_count - 1];
        if (!llir_win_verify_handle_under_root(hDir, st.root_final, (size_t)st.root_len, 1, NULL, 0)) {
            llir_win_close_dir_handles(st.dir_handles, st.dir_count);
            return;
        }
    } else {
        WCHAR leaf_path[1024];
        if (!llir_win_join_path(leaf_path, 1024, st.cur_dir, st.leaf_name)) {
            llir_win_close_dir_handles(st.dir_handles, st.dir_count);
            return;
        }
#ifdef LLIR_FS_TEST_HOOK
        llir_fs_test_before_leaf_open();
#endif
        hDir = CreateFileW(
            leaf_path,
            FILE_LIST_DIRECTORY | FILE_READ_ATTRIBUTES,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            NULL,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
            NULL
        );
        if (hDir == INVALID_HANDLE_VALUE ||
            !llir_win_verify_handle_under_root(hDir, st.root_final, (size_t)st.root_len, 1, NULL, 0)) {
            if (hDir != INVALID_HANDLE_VALUE) CloseHandle(hDir);
            llir_win_close_dir_handles(st.dir_handles, st.dir_count);
            return;
        }
        close_hdir = 1;
    }

    union {
        FILE_ID_BOTH_DIR_INFO align_dummy;
        unsigned char raw[16384];
    } dir_buf;
    const size_t dir_buf_size = sizeof(dir_buf.raw);
    const size_t dir_header_size = offsetof(FILE_ID_BOTH_DIR_INFO, FileName);

    for (;;) {
        if (!GetFileInformationByHandleEx(hDir, FileIdBothDirectoryInfo, dir_buf.raw, (DWORD)dir_buf_size)) {
            break;
        }
        size_t offset = 0;
        int malformed = 0;
        for (;;) {
            if (offset > dir_buf_size || dir_header_size > dir_buf_size - offset) {
                malformed = 1;
                break;
            }
            const FILE_ID_BOTH_DIR_INFO* info =
                (const FILE_ID_BOTH_DIR_INFO*)(dir_buf.raw + offset);
            size_t name_bytes = (size_t)info->FileNameLength;
            if ((name_bytes % sizeof(WCHAR)) != 0 ||
                name_bytes > dir_buf_size - offset - dir_header_size) {
                malformed = 1;
                break;
            }
            DWORD wchars = info->FileNameLength / (DWORD)sizeof(WCHAR);
            int is_dot = (wchars == 1 && info->FileName[0] == L'.');
            int is_dotdot = (wchars == 2 && info->FileName[0] == L'.' && info->FileName[1] == L'.');
            if (!is_dot && !is_dotdot && wchars > 0) {
                int utf8_len = WideCharToMultiByte(CP_UTF8, 0, info->FileName, (int)wchars, NULL, 0, NULL, NULL);
                if (utf8_len > 0) {
                    char* name = (char*)llir_alloc((size_t)utf8_len + 1);
                    if (name) {
                        int written = WideCharToMultiByte(
                            CP_UTF8, 0, info->FileName, (int)wchars, name, utf8_len, NULL, NULL
                        );
                        if (written == utf8_len) {
                            name[utf8_len] = '\0';
                            emit_cb(ctx, name);
                        }
                        llir_free(name);
                    }
                }
            }
            if (info->NextEntryOffset == 0) break;
            size_t next = (size_t)info->NextEntryOffset;
            if (next < dir_header_size + name_bytes || next > dir_buf_size - offset || (next & 7u) != 0u) {
                malformed = 1;
                break;
            }
            offset += next;
        }
        if (malformed) break;
    }

    if (close_hdir) CloseHandle(hDir);
    llir_win_close_dir_handles(st.dir_handles, st.dir_count);
}
#endif

#if !defined(_WIN32) && defined(LLIR_OS_RUNTIME)
#include <errno.h>
#include <fcntl.h>
#ifdef __linux__
#include <sys/syscall.h>
extern long syscall(long number, ...);
#endif

static int llir_fs_openat_beneath_fallback(int root_fd, const char* path, int flags, mode_t mode) {
    char rel[1024];
    size_t len = strlen(path);
    if (len == 0 || len >= sizeof(rel)) return -1;
    memcpy(rel, path, len + 1);
    while (len > 0 && rel[len - 1] == '/') rel[--len] = '\0';
    if (len == 0) return -1;

    int dir_fd = fcntl(root_fd, F_DUPFD_CLOEXEC, 0);
    if (dir_fd < 0) return -1;
    char* component = rel;
    for (;;) {
        char* slash = strchr(component, '/');
        if (slash) *slash = '\0';
        if (strcmp(component, "..") == 0) {
            close(dir_fd);
            return -1;
        }
        if (component[0] == '\0' || strcmp(component, ".") == 0) {
            if (slash) {
                component = slash + 1;
                continue;
            }
            int result = openat(dir_fd, ".", flags | O_NOFOLLOW, mode);
            close(dir_fd);
            return result;
        }
        if (slash) {
            int next_fd = openat(dir_fd, component, O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC);
            close(dir_fd);
            if (next_fd < 0) return -1;
            dir_fd = next_fd;
            component = slash + 1;
            continue;
        }
        int result = openat(dir_fd, component, flags | O_NOFOLLOW, mode);
        close(dir_fd);
        return result;
    }
}

static int llir_posix_openat_rel(int base_fd, const char* rel_path, int flags, mode_t mode) {
    if (base_fd < 0 || !rel_path || rel_path[0] == '\0') return -1;
#if defined(__linux__) && defined(SYS_openat2) && !defined(LLIR_FORCE_OPENAT_FALLBACK)
    struct {
        uint64_t flags;
        uint64_t mode;
        uint64_t resolve;
    } how = {
        (uint64_t)flags,
        (uint64_t)mode,
        0x08ULL | 0x04ULL | 0x02ULL /* RESOLVE_BENEATH | RESOLVE_NO_SYMLINKS | RESOLVE_NO_MAGICLINKS */
    };
    int fd = (int)syscall(SYS_openat2, base_fd, rel_path, &how, sizeof(how));
    if (fd >= 0 || errno != ENOSYS) return fd;
#endif
    return llir_fs_openat_beneath_fallback(base_fd, rel_path, flags, mode);
}

static int llir_posix_open_parent_beneath(
    const char* root, const char* path, int* out_parent_fd, char* out_leaf, size_t leaf_cap
) {
    if (!root || !out_parent_fd || !out_leaf || leaf_cap < 4 || !llir_fs_validate_rel_path(path)) {
        return 0;
    }
    char rel[1024];
    size_t len = strlen(path);
    if (len == 0 || len >= sizeof(rel)) return 0;
    memcpy(rel, path, len + 1);
    while (len > 0 && rel[len - 1] == '/') rel[--len] = '\0';
    if (len == 0) return 0;

    int root_fd = open(root, O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC);
    if (root_fd < 0) return 0;

    char* slash = strrchr(rel, '/');
    const char* parent_rel = ".";
    const char* leaf_ptr = rel;
    if (slash) {
        *slash = '\0';
        size_t plen = strlen(rel);
        while (plen > 0 && rel[plen - 1] == '/') rel[--plen] = '\0';
        if (plen > 0) parent_rel = rel;
        leaf_ptr = slash + 1;
    }
    if (leaf_ptr[0] == '\0' || strcmp(leaf_ptr, "..") == 0) {
        close(root_fd);
        return 0;
    }
    size_t leaf_len = strlen(leaf_ptr);
    if (leaf_len >= leaf_cap) {
        close(root_fd);
        return 0;
    }
    memcpy(out_leaf, leaf_ptr, leaf_len + 1);

    int parent_fd = -1;
    if (strcmp(parent_rel, ".") == 0) {
        parent_fd = root_fd;
    } else {
        parent_fd = llir_posix_openat_rel(
            root_fd, parent_rel, O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC, 0
        );
        close(root_fd);
    }
    if (parent_fd < 0) return 0;
    *out_parent_fd = parent_fd;
    return 1;
}

static int llir_posix_exists_beneath(const char* root, const char* path) {
    int parent_fd = -1;
    char leaf[1024];
    if (!llir_posix_open_parent_beneath(root, path, &parent_fd, leaf, sizeof(leaf))) {
        return 0;
    }
#ifdef LLIR_FS_TEST_HOOK
    llir_fs_test_before_leaf_open();
#endif
    int exists = 0;
    struct stat st;
    if (strcmp(leaf, ".") == 0) {
        if (fstat(parent_fd, &st) == 0) exists = 1;
    } else if (fstatat(parent_fd, leaf, &st, AT_SYMLINK_NOFOLLOW) == 0 && !S_ISLNK(st.st_mode)) {
        exists = 1;
    }
    close(parent_fd);
    return exists;
}

static int llir_posix_mkdir_beneath(const char* root, const char* path) {
    int parent_fd = -1;
    char leaf[1024];
    if (!llir_posix_open_parent_beneath(root, path, &parent_fd, leaf, sizeof(leaf))) {
        return -1;
    }
#ifdef LLIR_FS_TEST_HOOK
    llir_fs_test_before_leaf_open();
#endif
    int res = -1;
    if (strcmp(leaf, ".") == 0) {
        res = 0;
    } else if (mkdirat(parent_fd, leaf, 0755) == 0) {
        res = 0;
    } else if (errno == EEXIST) {
        struct stat st;
        if (fstatat(parent_fd, leaf, &st, AT_SYMLINK_NOFOLLOW) == 0 && S_ISDIR(st.st_mode)) {
            res = 0;
        }
    }
    close(parent_fd);
    return res;
}

static void llir_posix_dir_list_beneath(
    const char* root, const char* path, void (*emit_cb)(void*, const char*), void* ctx
) {
    if (!emit_cb) return;
    int parent_fd = -1;
    char leaf[1024];
    if (!llir_posix_open_parent_beneath(root, path, &parent_fd, leaf, sizeof(leaf))) {
        return;
    }
#ifdef LLIR_FS_TEST_HOOK
    llir_fs_test_before_leaf_open();
#endif
    int target_fd = -1;
    if (strcmp(leaf, ".") == 0) {
        target_fd = parent_fd;
        parent_fd = -1;
    } else {
        target_fd = llir_posix_openat_rel(
            parent_fd, leaf, O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC, 0
        );
        close(parent_fd);
        parent_fd = -1;
    }
    if (target_fd < 0) return;

    DIR* d = fdopendir(target_fd);
    if (!d) {
        close(target_fd);
        return;
    }
    struct dirent* ent;
    while ((ent = readdir(d)) != NULL) {
        if (strcmp(ent->d_name, ".") != 0 && strcmp(ent->d_name, "..") != 0) {
            emit_cb(ctx, ent->d_name);
        }
    }
    closedir(d);
}
#endif

LLIR_FN FILE* llir_fs_fopen_safe(const char* path, const char* mode) {
    int invalid_root = 0;
    const char* root = llir_fs_get_configured_root(&invalid_root);
    if (invalid_root || !path || path[0] == '\0') {
        return NULL;
    }
    if (root && root[0] != '\0') {
        if (!llir_fs_validate_rel_path(path)) return NULL;
#if defined(_WIN32) && defined(LLIR_OS_RUNTIME)
        return llir_win_fopen_beneath(root, path, mode);
#elif !defined(_WIN32) && defined(LLIR_OS_RUNTIME)
        int oflags = O_RDONLY | O_CLOEXEC;
        if (mode && mode[0] == 'w') {
            oflags = O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC;
        } else if (mode && mode[0] == 'a') {
            oflags = O_WRONLY | O_CREAT | O_APPEND | O_CLOEXEC;
        }
        int root_fd = open(root, O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC);
        if (root_fd < 0) return NULL;
        int fd = llir_posix_openat_rel(root_fd, path, oflags, (oflags & O_CREAT) ? 0644 : 0);
        close(root_fd);
        if (fd < 0) return NULL;
        FILE* f = fdopen(fd, mode);
        if (!f) {
            close(fd);
            return NULL;
        }
        return f;
#else
        (void)mode;
        return NULL;
#endif
    }
    return fopen(path, mode);
}

LLIR_FN int llir_fs_exists_safe(const char* path) {
    int invalid_root = 0;
    const char* root = llir_fs_get_configured_root(&invalid_root);
    if (invalid_root || !path || path[0] == '\0') return 0;
    if (root && root[0] != '\0') {
#if defined(_WIN32) && defined(LLIR_OS_RUNTIME)
        return llir_win_exists_beneath(root, path);
#elif !defined(_WIN32) && defined(LLIR_OS_RUNTIME)
        return llir_posix_exists_beneath(root, path);
#else
        return 0;
#endif
    }
#if defined(_WIN32) && defined(LLIR_OS_RUNTIME)
    DWORD attr = GetFileAttributesA(path);
    return (attr != INVALID_FILE_ATTRIBUTES) ? 1 : 0;
#elif !defined(_WIN32) && defined(LLIR_OS_RUNTIME)
    struct stat st;
    return (stat(path, &st) == 0) ? 1 : 0;
#else
    return 0;
#endif
}

LLIR_FN int llir_fs_mkdir_safe(const char* path) {
    int invalid_root = 0;
    const char* root = llir_fs_get_configured_root(&invalid_root);
    if (invalid_root || !path || path[0] == '\0') return -1;
    if (root && root[0] != '\0') {
#if defined(_WIN32) && defined(LLIR_OS_RUNTIME)
        return llir_win_mkdir_beneath(root, path);
#elif !defined(_WIN32) && defined(LLIR_OS_RUNTIME)
        return llir_posix_mkdir_beneath(root, path);
#else
        return -1;
#endif
    }
#if defined(_WIN32) && defined(LLIR_OS_RUNTIME)
    if (_mkdir(path) == 0) return 0;
    return llir_fs_exists_safe(path) ? 0 : -1;
#elif !defined(_WIN32) && defined(LLIR_OS_RUNTIME)
    if (mkdir(path, 0755) == 0) return 0;
    return llir_fs_exists_safe(path) ? 0 : -1;
#else
    return -1;
#endif
}

LLIR_FN void llir_fs_dir_list_safe(
    const char* path, void (*emit_cb)(void*, const char*), void* ctx
) {
    if (!emit_cb) return;
    int invalid_root = 0;
    const char* root = llir_fs_get_configured_root(&invalid_root);
    if (invalid_root || !path || path[0] == '\0') return;
    if (root && root[0] != '\0') {
#if defined(_WIN32) && defined(LLIR_OS_RUNTIME)
        llir_win_dir_list_beneath(root, path, emit_cb, ctx);
#elif !defined(_WIN32) && defined(LLIR_OS_RUNTIME)
        llir_posix_dir_list_beneath(root, path, emit_cb, ctx);
#endif
        return;
    }
#if defined(_WIN32) && defined(LLIR_OS_RUNTIME)
    char pat[1024];
    size_t plen = strlen(path);
    if (plen + 4 >= sizeof(pat)) return;
    if (path[plen - 1] == '/' || path[plen - 1] == '\\') {
        snprintf(pat, sizeof(pat), "%s*", path);
    } else {
        snprintf(pat, sizeof(pat), "%s\\*", path);
    }
    WIN32_FIND_DATAA fd;
    HANDLE h = FindFirstFileA(pat, &fd);
    if (h != INVALID_HANDLE_VALUE) {
        do {
            if (strcmp(fd.cFileName, ".") != 0 && strcmp(fd.cFileName, "..") != 0) {
                emit_cb(ctx, fd.cFileName);
            }
        } while (FindNextFileA(h, &fd));
        FindClose(h);
    }
#elif !defined(_WIN32) && defined(LLIR_OS_RUNTIME)
    DIR* d = opendir(path);
    if (d) {
        struct dirent* ent;
        while ((ent = readdir(d)) != NULL) {
            if (strcmp(ent->d_name, ".") != 0 && strcmp(ent->d_name, "..") != 0) {
                emit_cb(ctx, ent->d_name);
            }
        }
        closedir(d);
    }
#endif
}

LLIR_FN char* llir_read_file_owned(const char* path) {
    FILE* f = llir_fs_fopen_safe(path, "rb");
    if (!f) {
        return NULL;
    }
    size_t cap = 4096;
    size_t len = 0;
    char* buf = (char*)llir_alloc(cap);
    if (!buf) {
        fclose(f);
        return NULL;
    }
    for (;;) {
        if (len + 1 >= cap) {
            if (cap > SIZE_MAX / 2) {
                goto read_failed;
            }
            size_t new_cap = cap * 2;
            char* nb = (char*)llir_realloc(buf, new_cap);
            if (!nb) {
                goto read_failed;
            }
            buf = nb;
            cap = new_cap;
        }
        size_t n = fread(buf + len, 1, cap - len - 1, f);
        len += n;
        if (n == 0) {
            break;
        }
    }
    if (ferror(f)) {
        goto read_failed;
    }
    buf[len] = '\0';
    fclose(f);
    return buf;

read_failed:
    llir_free(buf);
    fclose(f);
    return NULL;
}

LLIR_FN const char* llir_read_file_str(const char* path) {
    char* contents = llir_read_file_owned(path);
    return contents ? contents : "";
}

LLIR_FN void llir_write_file_str(const char* path, const char* content) {
    if (!content) return;
    FILE* f = llir_fs_fopen_safe(path, "wb");
    if (!f) {
        return;
    }
    size_t len = strlen(content);
    if (len > 0) {
        fwrite(content, 1, len, f);
    }
    fclose(f);
}

LLIR_FN void llir_append_file_str(const char* path, const char* content) {
    if (!content) return;
    FILE* f = llir_fs_fopen_safe(path, "ab");
    if (!f) {
        return;
    }
    size_t len = strlen(content);
    if (len > 0) {
        fwrite(content, 1, len, f);
    }
    fclose(f);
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
    llir_write_file_str(fname, val ? val : "");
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
    return llir_read_file_owned(fname);
}

LLIR_FN const char* llir_kv_get(const char* key) {
    char* contents = llir_kv_get_owned(key);
    return contents ? contents : "";
}

LLIR_FN const char* llir_json_get_safe(const char* json, const char* key) {
    const char* res = llir_json_get(json, key);
    return res ? res : "";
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
        if (line_len > nlen && p[nlen] == ':' && llir_ascii_strncasecmp(p, name, nlen) == 0) {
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
    size_t out_len = slen + count * new_len - count * old_len;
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
        if (llir_ascii_strncasecmp(tz, "IST", 3) == 0) {
            tsec += 330LL * 60LL;
        } else if (tz[0] == '+' || tz[0] == '-' || (tz[0] >= '0' && tz[0] <= '9')) {
            tsec += (int64_t)llir_str_to_int(tz) * 60LL;
        }
    }
    time_t tt = (time_t)tsec;
    struct tm* tm_val = gmtime(&tt);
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

typedef enum LlirValTag {
    LLIR_VAL_NIL = 0,
    LLIR_VAL_INT = 1,
    LLIR_VAL_FLT = 2,
    LLIR_VAL_STR = 3,
    LLIR_VAL_VEC = 4,
    LLIR_VAL_MAP = 5
} LlirValTag;

typedef struct LlirVal {
    LlirValTag tag;
    int64_t i;
    double f;
    char* s;
    LlirDynVec* v;
    LlirDynMap* m;
} LlirVal;

struct LlirDynVec {
    LlirVal* items;
    size_t len;
    size_t cap;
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
    LlirVal v = { LLIR_VAL_NIL, 0, 0.0, NULL, NULL, NULL };
    return v;
}

LLIR_FN LlirVal llir_val_int(int64_t x) {
    LlirVal v = { LLIR_VAL_INT, x, (double)x, NULL, NULL, NULL };
    return v;
}

LLIR_FN LlirVal llir_val_flt(double x) {
    LlirVal v = { LLIR_VAL_FLT, 0, x, NULL, NULL, NULL };
    return v;
}

LLIR_FN LlirVal llir_val_str(const char* s) {
    LlirVal v = { LLIR_VAL_STR, 0, 0.0, llir_strdup(s ? s : ""), NULL, NULL };
    return v;
}

LLIR_FN LlirVal llir_val_vec(LlirDynVec* dv) {
    LlirVal v = { dv ? LLIR_VAL_VEC : LLIR_VAL_NIL, 0, 0.0, NULL, dv, NULL };
    return v;
}

LLIR_FN LlirVal llir_val_map(LlirDynMap* dm) {
    LlirVal v = { dm ? LLIR_VAL_MAP : LLIR_VAL_NIL, 0, 0.0, NULL, NULL, dm };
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
    return dv;
}

static void llir_val_release_promoted(LlirVal original, LlirVal promoted, int depth) {
    if (depth > 64) return;
    if (original.tag != promoted.tag) return;
    if (promoted.tag == LLIR_VAL_STR) {
        if (promoted.s && promoted.s != original.s) llir_free(promoted.s);
        return;
    }
    if (promoted.tag == LLIR_VAL_VEC && promoted.v && original.v && promoted.v != original.v) {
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
            if (value.v->len > 0 && !value.v->items) {
                llir_set_err("Value promotion source is invalid");
                return 0;
            }
            if (value.v->len > SIZE_MAX / sizeof(LlirVal)) {
                llir_set_err("Value promotion allocation failed");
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
    return dv->items[idx];
}

LLIR_FN int llir_dynvec_set(LlirDynVec* dv, size_t idx, LlirVal val) {
    if (!dv || idx >= dv->len) return 0;
    if (g_llir_req_arena != NULL && !llir_req_arena_owns(g_llir_req_arena, dv)) {
        LlirReqArena* saved = g_llir_req_arena;
        g_llir_req_arena = NULL;
        LlirVal promoted;
        if (!llir_val_promote_global_checked(val, saved, 0, &promoted)) {
            g_llir_req_arena = saved;
            return 0;
        }
        dv->items[idx] = promoted;
        g_llir_req_arena = saved;
        return 1;
    }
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
                stored = (LlirVal){ LLIR_VAL_STR, 0, 0.0, copy, NULL, NULL };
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
            stored = (LlirVal){ LLIR_VAL_STR, 0, 0.0, copy, NULL, NULL };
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

/* JSON Encoder (dynamic buffer copied to scratch) */

#ifndef LLIR_RT_EXPORT
typedef struct LlirSB {
    char* data;
    size_t len;
    size_t cap;
} LlirSB;
#endif

LLIR_FN void llir_sb_init(LlirSB* sb) {
    sb->cap = 256;
    sb->len = 0;
    sb->data = (char*)malloc(sb->cap);
    if (sb->data) sb->data[0] = '\0';
}

LLIR_FN void llir_sb_append_n(LlirSB* sb, const char* s, size_t n) {
    if (!sb->data || !s || n == 0) return;
    if (sb->len + n + 1 > sb->cap) {
        size_t ncap = (sb->cap + n + 1) * 2;
        char* nb = (char*)realloc(sb->data, ncap);
        if (!nb) return;
        sb->data = nb;
        sb->cap = ncap;
    }
    memcpy(sb->data + sb->len, s, n);
    sb->len += n;
    sb->data[sb->len] = '\0';
}

LLIR_FN void llir_sb_append(LlirSB* sb, const char* s) {
    if (s) llir_sb_append_n(sb, s, strlen(s));
}

LLIR_FN void llir_sb_append_json_str(LlirSB* sb, const char* s) {
    llir_sb_append_n(sb, "\"", 1);
    if (s) {
        const unsigned char* p = (const unsigned char*)s;
        while (*p) {
            unsigned char c = *p++;
            switch (c) {
                case '"':  llir_sb_append_n(sb, "\\\"", 2); break;
                case '\\': llir_sb_append_n(sb, "\\\\", 2); break;
                case '\b': llir_sb_append_n(sb, "\\b", 2); break;
                case '\f': llir_sb_append_n(sb, "\\f", 2); break;
                case '\n': llir_sb_append_n(sb, "\\n", 2); break;
                case '\r': llir_sb_append_n(sb, "\\r", 2); break;
                case '\t': llir_sb_append_n(sb, "\\t", 2); break;
                default:
                    if (c < 0x20) {
                        char esc[8];
                        snprintf(esc, sizeof(esc), "\\u%04x", (unsigned)c);
                        llir_sb_append(sb, esc);
                    } else {
                        char ch = (char)c;
                        llir_sb_append_n(sb, &ch, 1);
                    }
                    break;
            }
        }
    }
    llir_sb_append_n(sb, "\"", 1);
}

LLIR_FN void llir_sb_encode_val(LlirSB* sb, LlirVal v, int depth) {
    if (depth > LLIR_JSON_MAX_DEPTH) {
        llir_sb_append(sb, "null");
        return;
    }
    char numbuf[64];
    switch (v.tag) {
        case LLIR_VAL_INT:
            snprintf(numbuf, sizeof(numbuf), "%lld", (long long)v.i);
            llir_sb_append(sb, numbuf);
            break;
        case LLIR_VAL_FLT:
            if (!isfinite(v.f)) {
                llir_sb_append(sb, "null");
            } else {
                snprintf(numbuf, sizeof(numbuf), "%.15g", v.f);
                llir_sb_append(sb, numbuf);
            }
            break;
        case LLIR_VAL_STR:
            llir_sb_append_json_str(sb, v.s ? v.s : "");
            break;
        case LLIR_VAL_VEC:
            llir_sb_append_n(sb, "[", 1);
            if (v.v) {
                for (size_t i = 0; i < v.v->len; i++) {
                    if (i > 0) llir_sb_append_n(sb, ",", 1);
                    llir_sb_encode_val(sb, v.v->items[i], depth + 1);
                }
            }
            llir_sb_append_n(sb, "]", 1);
            break;
        case LLIR_VAL_MAP:
            if (v.m && (v.m->flags & LLIR_DYNMAP_STRUCT) != 0) {
                g_llir_json_encode_failed = 1;
                llir_set_err("typed Struct cannot be encoded as JSON");
                llir_sb_append(sb, "null");
                break;
            }
            llir_sb_append_n(sb, "{", 1);
            if (v.m && v.m->buckets) {
                int first = 1;
                for (size_t i = 0; i < v.m->cap; i++) {
                    LlirDynMapEntry* e = v.m->buckets[i];
                    while (e) {
                        if (!first) llir_sb_append_n(sb, ",", 1);
                        first = 0;
                        llir_sb_append_json_str(sb, e->key);
                        llir_sb_append_n(sb, ":", 1);
                        llir_sb_encode_val(sb, e->val, depth + 1);
                        e = e->next;
                    }
                }
            }
            llir_sb_append_n(sb, "}", 1);
            break;
        case LLIR_VAL_NIL:
        default:
            llir_sb_append(sb, "null");
            break;
    }
}

LLIR_FN const char* llir_sb_finish_scratch(LlirSB* sb) {
    if (!sb->data) return "";
    const char* res = llir_scratch_strdup(sb->data);
    free(sb->data);
    sb->data = NULL;
    return res ? res : "";
}

LLIR_FN const char* llir_json_encode_val(LlirVal v) {
    LlirSB sb;
    llir_sb_init(&sb);
    g_llir_json_encode_failed = 0;
    llir_sb_encode_val(&sb, v, 0);
    if (g_llir_json_encode_failed) {
        free(sb.data);
        sb.data = NULL;
        return "";
    }
    return llir_sb_finish_scratch(&sb);
}

LLIR_FN const char* llir_json_encode_map(const LlirMap* m) {
    LlirSB sb;
    llir_sb_init(&sb);
    llir_sb_append_n(&sb, "{", 1);
    if (m && m->buckets) {
        int first = 1;
        for (size_t i = 0; i < m->cap; i++) {
            LlirMapEntry* e = m->buckets[i];
            while (e) {
                if (!first) llir_sb_append_n(&sb, ",", 1);
                first = 0;
                llir_sb_append_json_str(&sb, e->key);
                llir_sb_append_n(&sb, ":", 1);
                llir_sb_append_json_str(&sb, e->val);
                e = e->next;
            }
        }
    }
    llir_sb_append_n(&sb, "}", 1);
    return llir_sb_finish_scratch(&sb);
}

LLIR_FN const char* llir_json_encode_vec(const LlirVec* v) {
    LlirSB sb;
    llir_sb_init(&sb);
    llir_sb_append_n(&sb, "[", 1);
    if (v) {
        char buf[32];
        for (size_t i = 0; i < v->len; i++) {
            if (i > 0) llir_sb_append_n(&sb, ",", 1);
            snprintf(buf, sizeof(buf), "%lld", (long long)v->data[i]);
            llir_sb_append(&sb, buf);
        }
    }
    llir_sb_append_n(&sb, "]", 1);
    return llir_sb_finish_scratch(&sb);
}

LLIR_FN const char* llir_val_to_str(LlirVal v) {
    switch (v.tag) {
        case LLIR_VAL_STR: return v.s ? v.s : "";
        case LLIR_VAL_INT: return llir_int_to_str((int)v.i);
        case LLIR_VAL_FLT: return llir_flt_to_str(v.f);
        case LLIR_VAL_VEC:
        case LLIR_VAL_MAP: return llir_json_encode_val(v);
        case LLIR_VAL_NIL:
        default:           return "";
    }
}

LLIR_FN int llir_val_len(LlirVal v) {
    return v.tag == LLIR_VAL_STR ? (int)llir_str_len(v.s) : llir_val_to_int(v);
}

LLIR_FN int llir_val_to_int(LlirVal v) {
    switch (v.tag) {
        case LLIR_VAL_INT: return (int)v.i;
        case LLIR_VAL_FLT: return llir_flt_to_int(v.f);
        case LLIR_VAL_STR: return llir_str_to_int(v.s);
        case LLIR_VAL_VEC: return v.v ? (int)v.v->len : 0;
        case LLIR_VAL_MAP: return v.m ? (int)v.m->len : 0;
        case LLIR_VAL_NIL:
        default:           return 0;
    }
}

LLIR_FN double llir_val_to_flt(LlirVal v) {
    switch (v.tag) {
        case LLIR_VAL_FLT: return v.f;
        case LLIR_VAL_INT: return (double)v.i;
        case LLIR_VAL_STR: return llir_str_to_flt(v.s);
        default:           return 0.0;
    }
}

/* JSON Full Recursive Decoder */

LLIR_FN LlirVal llir_json_dec_value(const char** pp, int depth, int* ok) {
    if (depth > LLIR_JSON_MAX_DEPTH) {
        *ok = 0;
        return llir_val_nil();
    }
    const char* p = llir_json_skip_ws(*pp);
    if (*p == '\0') {
        *ok = 0;
        return llir_val_nil();
    }
    if (*p == '"') {
        const char* cur = p;
        char* s = llir_json_parse_string(&cur);
        if (!s) {
            *ok = 0;
            return llir_val_nil();
        }
        *pp = cur;
        return llir_val_str(s);
    }
    if (*p == '{') {
        p++;
        LlirDynMap* dm = llir_dynmap_new();
        if (!dm) { *ok = 0; return llir_val_nil(); }
        p = llir_json_skip_ws(p);
        if (*p == '}') {
            *pp = p + 1;
            return llir_val_map(dm);
        }
        for (;;) {
            p = llir_json_skip_ws(p);
            if (*p != '"') { *ok = 0; return llir_val_nil(); }
            char* k = llir_json_parse_string(&p);
            if (!k) { *ok = 0; return llir_val_nil(); }
            p = llir_json_skip_ws(p);
            if (*p != ':') { *ok = 0; return llir_val_nil(); }
            p++;
            LlirVal v = llir_json_dec_value(&p, depth + 1, ok);
            if (!*ok) return llir_val_nil();
            llir_dynmap_set(dm, k, v);
            p = llir_json_skip_ws(p);
            if (*p == '}') { *pp = p + 1; return llir_val_map(dm); }
            if (*p != ',') { *ok = 0; return llir_val_nil(); }
            p++;
        }
    }
    if (*p == '[') {
        p++;
        LlirDynVec* dv = llir_dynvec_new();
        if (!dv) { *ok = 0; return llir_val_nil(); }
        p = llir_json_skip_ws(p);
        if (*p == ']') {
            *pp = p + 1;
            return llir_val_vec(dv);
        }
        for (;;) {
            LlirVal v = llir_json_dec_value(&p, depth + 1, ok);
            if (!*ok) return llir_val_nil();
            llir_dynvec_push(dv, v);
            p = llir_json_skip_ws(p);
            if (*p == ']') { *pp = p + 1; return llir_val_vec(dv); }
            if (*p != ',') { *ok = 0; return llir_val_nil(); }
            p++;
        }
    }
    if (strncmp(p, "true", 4) == 0 && (p[4] == '\0' || llir_json_is_delim(p[4]))) {
        *pp = p + 4;
        return llir_val_int(1);
    }
    if (strncmp(p, "false", 5) == 0 && (p[5] == '\0' || llir_json_is_delim(p[5]))) {
        *pp = p + 5;
        return llir_val_int(0);
    }
    if (strncmp(p, "null", 4) == 0 && (p[4] == '\0' || llir_json_is_delim(p[4]))) {
        *pp = p + 4;
        return llir_val_nil();
    }
    if (*p == '-' || (*p >= '0' && *p <= '9')) {
        const char* start = p;
        const char* end = p;
        if (!llir_json_skip_value(&end)) { *ok = 0; return llir_val_nil(); }
        int is_float = 0;
        for (const char* q = start; q < end; q++) {
            if (*q == '.' || *q == 'e' || *q == 'E') { is_float = 1; break; }
        }
        *pp = end;
        char buf[64];
        size_t nlen = (size_t)(end - start);
        if (nlen >= sizeof(buf)) nlen = sizeof(buf) - 1;
        memcpy(buf, start, nlen);
        buf[nlen] = '\0';
        if (is_float) return llir_val_flt(strtod(buf, NULL));
        return llir_val_int((int64_t)strtoll(buf, NULL, 10));
    }
    *ok = 0;
    return llir_val_nil();
}

LLIR_FN LlirVal llir_json_decode(const char* json) {
    if (!json || json[0] == '\0') {
        llir_set_err("empty json");
        return llir_val_nil();
    }
    const char* p = json;
    int ok = 1;
    LlirVal res = llir_json_dec_value(&p, 0, &ok);
    if (!ok) {
        llir_set_err("invalid json");
        return llir_val_nil();
    }
    p = llir_json_skip_ws(p);
    if (*p != '\0') {
        llir_set_err("trailing json bytes");
        return llir_val_nil();
    }
    return res;
}

LLIR_FN LlirVal llir_val_get_path(LlirVal cur, const char* path) {
    if (!path || path[0] == '\0') return cur;
    const char* kpos = path;
    for (int depth = 0; depth < LLIR_JSON_MAX_DEPTH; depth++) {
        const char* dot = strchr(kpos, '.');
        size_t seg_len = dot ? (size_t)(dot - kpos) : strlen(kpos);
        if (seg_len == 0) return llir_val_nil();
        char seg[128];
        if (seg_len >= sizeof(seg)) return llir_val_nil();
        memcpy(seg, kpos, seg_len);
        seg[seg_len] = '\0';
        if (cur.tag == LLIR_VAL_MAP && cur.m) {
            cur = llir_dynmap_get(cur.m, seg);
        } else if (cur.tag == LLIR_VAL_VEC && cur.v && seg[0] >= '0' && seg[0] <= '9') {
            int idx = llir_str_to_int(seg);
            cur = (idx >= 0) ? llir_dynvec_get(cur.v, (size_t)idx) : llir_val_nil();
        } else {
            return llir_val_nil();
        }
        if (!dot) return cur;
        kpos = dot + 1;
    }
    return llir_val_nil();
}

LLIR_FN LlirDynVec* llir_str_split(const char* s, const char* sep) {
    LlirDynVec* dv = llir_dynvec_new();
    if (!dv || !s) return dv;
    if (!sep || sep[0] == '\0') {
        llir_dynvec_push(dv, llir_val_str(s));
        return dv;
    }
    size_t seplen = strlen(sep);
    const char* cur = s;
    const char* m = NULL;
    while ((m = strstr(cur, sep)) != NULL) {
        const char* part = llir_scratch_strndup(cur, (size_t)(m - cur));
        llir_dynvec_push(dv, llir_val_str(part ? part : ""));
        cur = m + seplen;
    }
    llir_dynvec_push(dv, llir_val_str(cur));
    return dv;
}

LLIR_FN LlirDynVec* llir_str_words(const char* s) {
    LlirDynVec* dv = llir_dynvec_new();
    if (!dv || !s) return dv;
    const char* p = s;
    while (*p) {
        while (*p == ' ' || *p == '\t' || *p == '\n' || *p == '\r') p++;
        if (!*p) break;
        const char* st = p;
        while (*p && *p != ' ' && *p != '\t' && *p != '\n' && *p != '\r') p++;
        const char* w = llir_scratch_strndup(st, (size_t)(p - st));
        llir_dynvec_push(dv, llir_val_str(w ? w : ""));
    }
    return dv;
}

LLIR_FN const char* llir_str_join(const LlirDynVec* dv, const char* sep) {
    if (!dv || dv->len == 0) return "";
    const char* sp = sep ? sep : "";
    LlirSB sb;
    llir_sb_init(&sb);
    for (size_t i = 0; i < dv->len; i++) {
        if (i > 0) llir_sb_append(&sb, sp);
        llir_sb_append(&sb, llir_val_to_str(dv->items[i]));
    }
    return llir_sb_finish_scratch(&sb);
}

#include <stdarg.h>

LLIR_FN LlirDynVec* llir_dynvec_of(int count, ...) {
    LlirDynVec* dv = llir_dynvec_new();
    if (!dv || count <= 0) return dv;
    va_list ap;
    va_start(ap, count);
    for (int i = 0; i < count; i++) {
        LlirVal v = va_arg(ap, LlirVal);
        llir_dynvec_push(dv, v);
    }
    va_end(ap);
    return dv;
}

LLIR_FN LlirDynMap* llir_dynmap_of(int pairs, ...) {
    LlirDynMap* dm = llir_dynmap_new();
    if (!dm || pairs <= 0) return dm;
    va_list ap;
    va_start(ap, pairs);
    for (int i = 0; i < pairs; i++) {
        const char* k = va_arg(ap, const char*);
        LlirVal v = va_arg(ap, LlirVal);
        if (k) llir_dynmap_set(dm, k, v);
    }
    va_end(ap);
    return dm;
}


#ifdef LLIR_OS_RUNTIME
#define LLIR_MAX_THREADS 256
typedef struct LlirThreadSlot {
    int active;
    atomic_int done;
#ifdef _WIN32
    HANDLE handle;
#else
    pthread_t handle;
#endif
} LlirThreadSlot;

LLIR_GLOBAL LlirThreadSlot g_llir_threads[LLIR_MAX_THREADS];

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

LLIR_FN void llir_thread_reap_finished(void) {
    for (int i = 0; i < LLIR_MAX_THREADS; i++) {
        if (g_llir_threads[i].active && atomic_load_explicit(&g_llir_threads[i].done, memory_order_acquire)) {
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
            atomic_store_explicit(&g_llir_threads[i].done, 0, memory_order_relaxed);
        }
    }
}

LLIR_FN void llir_thread_spawn(void (*fn)(void)) {
    if (!fn) {
        llir_set_err("invalid thread function");
        return;
    }
    llir_thread_reap_finished();
    int slot = -1;
    for (int i = 0; i < LLIR_MAX_THREADS; i++) {
        if (!g_llir_threads[i].active) {
            slot = i;
            break;
        }
    }
    if (slot < 0) {
        llir_set_err("Thread pool limit (256) reached");
        return;
    }
    LlirThreadCtx* ctx = (LlirThreadCtx*)malloc(sizeof(LlirThreadCtx));
    if (!ctx) {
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
        llir_set_err("thread creation failed");
    }
#else
    pthread_t pt;
    if (pthread_create(&pt, NULL, llir_posix_thread_trampoline, ctx) == 0) {
        g_llir_threads[slot].handle = pt;
        g_llir_threads[slot].active = 1;
    } else {
        free(ctx);
        llir_set_err("thread creation failed");
    }
#endif
}

LLIR_FN void llir_wait_threads(void) {
    for (int i = 0; i < LLIR_MAX_THREADS; i++) {
        if (!g_llir_threads[i].active) continue;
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
        atomic_store_explicit(&g_llir_threads[i].done, 0, memory_order_relaxed);
    }
}

LLIR_FN void llir_exit_cleanup(int last_sock, int client_sock) {
    llir_wait_threads();
    llir_sock_close(client_sock);
    llir_sock_close(last_sock);
}

#endif /* LLIR_OS_RUNTIME */
