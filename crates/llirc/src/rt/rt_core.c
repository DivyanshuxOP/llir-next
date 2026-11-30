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

LLIR_FN void llir_ensure_atexit(LlirArena* arena) {
    if (arena == &g_llir_arena && !arena->atexit_registered) {
        arena->atexit_registered = 1;
        atexit(llir_cleanup);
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
    llir_lock_arena();
    llir_ensure_atexit(&g_llir_arena);
    llir_unlock_arena();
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
    *owned_slot = copy;
    *var = copy;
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
    if (la > SIZE_MAX - lb - 1) {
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

LLIR_FN int llir_str_eq(const char* a, const char* b) {
    if (a == b) {
        return 1;
    }
    if (!a || !b) {
        return 0;
    }
    return strcmp(a, b) == 0 ? 1 : 0;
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

LLIR_FN int llir_add(int a, int b) {
    return (int)((uint32_t)a + (uint32_t)b);
}

LLIR_FN int llir_sub(int a, int b) {
    return (int)((uint32_t)a - (uint32_t)b);
}

LLIR_FN int llir_mul(int a, int b) {
    return (int)((uint32_t)a * (uint32_t)b);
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
        fprintf(stderr, "LLIR array error: invalid size %d\n", size);
        abort();
    }
    LlirArr* arr = (LlirArr*)llir_alloc(sizeof(LlirArr));
    if (!arr) {
        abort();
    }
    arr->len = (size_t)size;
    arr->data = (int*)llir_alloc((size_t)size * sizeof(int));
    if (!arr->data) {
        abort();
    }
    return arr;
}

LLIR_FN void llir_arr_put(LlirArr* arr, int idx, int val) {
    if (!arr || idx < 0 || (size_t)idx >= arr->len) {
        fprintf(stderr, "LLIR array out-of-bounds write: idx=%d\n", idx);
        abort();
    }
    arr->data[idx] = val;
}

LLIR_FN int llir_arr_get(const LlirArr* arr, int idx) {
    if (!arr || idx < 0 || (size_t)idx >= arr->len) {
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

LLIR_FN void llir_fs_set_root(const char* root) {
    if (!root || root[0] == '\0') {
        g_llir_fs_root[0] = '\0';
        return;
    }
    snprintf(g_llir_fs_root, sizeof(g_llir_fs_root), "%s", root);
}

LLIR_FN int llir_fs_resolve_safe(const char* path, char* out, size_t out_cap) {
    if (!path || !out || out_cap < 4 || path[0] == '\0') return 0;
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
    if (out[rlen] != '\0' && out[rlen] != '\\' && out[rlen] != '/') return 0;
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

#if !defined(_WIN32) && defined(LLIR_OS_RUNTIME)
#include <errno.h>
#include <fcntl.h>
#ifdef __linux__
#include <sys/syscall.h>
extern long syscall(long number, ...);
#endif
#endif

LLIR_FN FILE* llir_fs_fopen_safe(const char* path, const char* mode) {
    char safe[1024];
    if (!llir_fs_resolve_safe(path, safe, sizeof(safe))) {
        return NULL;
    }
#if !defined(_WIN32) && defined(LLIR_OS_RUNTIME)
    const char* root = (g_llir_fs_root[0] != '\0') ? g_llir_fs_root :
#ifdef LLIR_FS_ROOT
        LLIR_FS_ROOT;
#else
        getenv("LLIR_FS_ROOT");
#endif
    if (root && root[0] != '\0') {
        int oflags = O_RDONLY | O_CLOEXEC;
        if (mode && mode[0] == 'w') {
            oflags = O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC;
        } else if (mode && mode[0] == 'a') {
            oflags = O_WRONLY | O_CREAT | O_APPEND | O_CLOEXEC;
        }
        int root_fd = open(root, O_RDONLY | O_DIRECTORY | O_CLOEXEC);
        if (root_fd < 0) return NULL;
        int fd = -1;
#if defined(__linux__) && defined(SYS_openat2)
        struct {
            uint64_t flags;
            uint64_t mode;
            uint64_t resolve;
        } how = {
            (uint64_t)oflags,
            (uint64_t)((oflags & O_CREAT) ? 0644 : 0),
            0x08ULL | 0x04ULL | 0x02ULL /* RESOLVE_BENEATH | RESOLVE_NO_SYMLINKS | RESOLVE_NO_MAGICLINKS */
        };
        fd = (int)syscall(SYS_openat2, root_fd, path, &how, sizeof(how));
        if (fd < 0 && errno == ENOSYS) {
            fd = openat(root_fd, path, oflags | O_NOFOLLOW, 0644);
        }
#else
        fd = openat(root_fd, path, oflags | O_NOFOLLOW, 0644);
#endif
        close(root_fd);
        if (fd < 0) return NULL;
        FILE* f = fdopen(fd, mode);
        if (!f) {
            close(fd);
            return NULL;
        }
        return f;
    }
#endif
    return fopen(safe, mode);
}

LLIR_FN const char* llir_read_file_str(const char* path) {
    FILE* f = llir_fs_fopen_safe(path, "rb");
    if (!f) {
        return "";
    }
    size_t cap = 4096;
    size_t len = 0;
    char* buf = (char*)llir_alloc(cap);
    if (!buf) {
        fclose(f);
        return "";
    }
    for (;;) {
        if (len + 1 >= cap) {
            if (cap > SIZE_MAX / 2) {
                fclose(f);
                return "";
            }
            size_t new_cap = cap * 2;
            char* nb = (char*)llir_realloc(buf, new_cap);
            if (!nb) {
                fclose(f);
                return "";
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
    buf[len] = '\0';
    fclose(f);
    return buf;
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

LLIR_FN void llir_sha256_raw(const unsigned char* data, size_t len, unsigned char out[32]) {
    uint32_t h[8] = {
        0x6a09e667u, 0xbb67ae85u, 0x3c6ef372u, 0xa54ff53au,
        0x510e527fu, 0x9b05688cu, 0x1f83d9abu, 0x5be0cd19u
    };
    uint64_t bitlen = (uint64_t)len * 8ULL;
    size_t rem = len % 64;
    size_t pad_len = len + 1 + ((rem < 56) ? (56 - rem - 1) : (120 - rem - 1)) + 8;
    unsigned char* buf = (unsigned char*)calloc(1, pad_len);
    if (!buf) { memset(out, 0, 32); return; }
    if (len > 0 && data) memcpy(buf, data, len);
    buf[len] = 0x80;
    for (int i = 0; i < 8; i++) {
        buf[pad_len - 1 - i] = (unsigned char)((bitlen >> (i * 8)) & 0xFFu);
    }
    for (size_t off = 0; off < pad_len; off += 64) {
        uint32_t w[64];
        for (int i = 0; i < 16; i++) {
            const unsigned char* p = buf + off + (size_t)i * 4;
            w[i] = ((uint32_t)p[0] << 24) | ((uint32_t)p[1] << 16) | ((uint32_t)p[2] << 8) | (uint32_t)p[3];
        }
        for (int i = 16; i < 64; i++) {
            uint32_t s0 = LLIR_ROTR32(w[i - 15], 7) ^ LLIR_ROTR32(w[i - 15], 18) ^ (w[i - 15] >> 3);
            uint32_t s1 = LLIR_ROTR32(w[i - 2], 17) ^ LLIR_ROTR32(w[i - 2], 19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16] + s0 + w[i - 7] + s1;
        }
        uint32_t a = h[0], b = h[1], c = h[2], d = h[3];
        uint32_t e = h[4], f = h[5], g = h[6], hh = h[7];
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
        h[0] += a; h[1] += b; h[2] += c; h[3] += d;
        h[4] += e; h[5] += f; h[6] += g; h[7] += hh;
    }
    free(buf);
    for (int i = 0; i < 8; i++) {
        out[i * 4 + 0] = (unsigned char)((h[i] >> 24) & 0xFFu);
        out[i * 4 + 1] = (unsigned char)((h[i] >> 16) & 0xFFu);
        out[i * 4 + 2] = (unsigned char)((h[i] >> 8) & 0xFFu);
        out[i * 4 + 3] = (unsigned char)(h[i] & 0xFFu);
    }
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
    unsigned char* inner = (unsigned char*)malloc(64 + dlen);
    if (!inner) return "";
    for (int i = 0; i < 64; i++) inner[i] = (unsigned char)(kblock[i] ^ 0x36u);
    if (dlen > 0 && data) memcpy(inner + 64, data, dlen);
    unsigned char ihash[32];
    llir_sha256_raw(inner, 64 + dlen, ihash);
    free(inner);

    unsigned char outer[64 + 32];
    for (int i = 0; i < 64; i++) outer[i] = (unsigned char)(kblock[i] ^ 0x5cu);
    memcpy(outer + 64, ihash, 32);
    unsigned char mac[32];
    llir_sha256_raw(outer, sizeof(outer), mac);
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

LLIR_FN const char* llir_kv_get(const char* key) {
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
    return llir_read_file_str(fname);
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

LLIR_FN int llir_round_int(double v) {
    double r = (v >= 0.0) ? (v + 0.5) : (v - 0.5);
    if (r >= 2147483647.0) return 2147483647;
    if (r <= (-2147483647.0 - 1.0)) return (-2147483647 - 1);
    return (int)r;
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
    LlirVal v = { LLIR_VAL_FLT, (int64_t)x, x, NULL, NULL, NULL };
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
    dv->cap = 8;
    dv->len = 0;
    dv->items = (LlirVal*)llir_alloc(dv->cap * sizeof(LlirVal));
    if (!dv->items) {
        llir_free(dv);
        return NULL;
    }
    return dv;
}

LLIR_FN LlirVal llir_val_promote_global(LlirVal v, const LlirReqArena* ra, int depth) {
    if (depth > 64) return llir_val_nil();
    switch (v.tag) {
        case LLIR_VAL_STR:
            if (v.s && (llir_req_arena_owns(ra, v.s) || llir_scratch_owns(v.s))) {
                return llir_val_str(llir_strdup(v.s));
            }
            return v;
        case LLIR_VAL_VEC: {
            if (!v.v || (!llir_req_arena_owns(ra, v.v) && !llir_scratch_owns(v.v))) {
                return v;
            }
            LlirDynVec* nv = (LlirDynVec*)llir_alloc(sizeof(LlirDynVec));
            if (!nv) return llir_val_nil();
            nv->len = v.v->len;
            nv->cap = v.v->len > 0 ? v.v->len : 8;
            nv->items = (LlirVal*)llir_alloc(nv->cap * sizeof(LlirVal));
            if (!nv->items) {
                llir_free(nv);
                return llir_val_nil();
            }
            for (size_t i = 0; i < v.v->len; i++) {
                nv->items[i] = llir_val_promote_global(v.v->items[i], ra, depth + 1);
            }
            return llir_val_vec(nv);
        }
        case LLIR_VAL_MAP: {
            if (!v.m || (!llir_req_arena_owns(ra, v.m) && !llir_scratch_owns(v.m))) {
                return v;
            }
            LlirDynMap* nm = (LlirDynMap*)llir_alloc(sizeof(LlirDynMap));
            if (!nm) return llir_val_nil();
            nm->cap = v.m->cap > 0 ? v.m->cap : 16;
            nm->len = 0;
            nm->buckets = (LlirDynMapEntry**)llir_alloc(nm->cap * sizeof(LlirDynMapEntry*));
            if (!nm->buckets) {
                llir_free(nm);
                return llir_val_nil();
            }
            for (size_t i = 0; i < v.m->cap; i++) {
                for (LlirDynMapEntry* e = v.m->buckets[i]; e != NULL; e = e->next) {
                    LlirVal pv = llir_val_promote_global(e->val, ra, depth + 1);
                    LlirDynMapEntry* ne = (LlirDynMapEntry*)llir_alloc(sizeof(LlirDynMapEntry));
                    if (!ne) continue;
                    ne->key = llir_strdup(e->key ? e->key : "");
                    ne->val = pv;
                    ne->hash = e->hash;
                    size_t idx = (size_t)(ne->hash & (uint64_t)(nm->cap - 1));
                    ne->next = nm->buckets[idx];
                    nm->buckets[idx] = ne;
                    nm->len++;
                }
            }
            return llir_val_map(nm);
        }
        default:
            return v;
    }
}

LLIR_FN int llir_dynvec_push(LlirDynVec* dv, LlirVal val) {
    if (!dv) return 0;
    if (g_llir_req_arena != NULL && !llir_req_arena_owns(g_llir_req_arena, dv)) {
        LlirReqArena* saved = g_llir_req_arena;
        g_llir_req_arena = NULL;
        LlirVal pv = llir_val_promote_global(val, saved, 0);
        int rc = llir_dynvec_push(dv, pv);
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
        dv->items[idx] = llir_val_promote_global(val, saved, 0);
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
    if (g_llir_req_arena != NULL && !llir_req_arena_owns(g_llir_req_arena, dm)) {
        LlirReqArena* saved = g_llir_req_arena;
        g_llir_req_arena = NULL;
        LlirVal pv = llir_val_promote_global(val, saved, 0);
        int rc = llir_dynmap_set(dm, key, pv);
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

LLIR_FN LlirVal llir_dynmap_get(const LlirDynMap* dm, const char* key) {
    if (!dm || !key || dm->cap == 0 || !dm->buckets) return llir_val_nil();
    uint64_t h = llir_fnv1a_hash(key);
    size_t idx = (size_t)(h & (uint64_t)(dm->cap - 1));
    LlirDynMapEntry* cur = dm->buckets[idx];
    while (cur) {
        if (cur->hash == h && strcmp(cur->key, key) == 0) {
            return cur->val;
        }
        cur = cur->next;
    }
    return llir_val_nil();
}

LLIR_FN int llir_dynmap_has(const LlirDynMap* dm, const char* key) {
    if (!dm || !key || dm->cap == 0 || !dm->buckets) return 0;
    uint64_t h = llir_fnv1a_hash(key);
    size_t idx = (size_t)(h & (uint64_t)(dm->cap - 1));
    LlirDynMapEntry* cur = dm->buckets[idx];
    while (cur) {
        if (cur->hash == h && strcmp(cur->key, key) == 0) return 1;
        cur = cur->next;
    }
    return 0;
}

LLIR_FN int llir_dynmap_del(LlirDynMap* dm, const char* key) {
    if (!dm || !key || dm->cap == 0 || !dm->buckets) return 0;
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

LLIR_FN LlirDynVec* llir_dynmap_keys(const LlirDynMap* dm) {
    LlirDynVec* keys = llir_dynvec_new();
    if (!keys || !dm || !dm->buckets) return keys;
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
    llir_sb_encode_val(&sb, v, 0);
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

LLIR_FN int llir_val_to_int(LlirVal v) {
    switch (v.tag) {
        case LLIR_VAL_INT: return (int)v.i;
        case LLIR_VAL_FLT: return (int)v.f;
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
    if (!fn) return;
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
    if (!ctx) return;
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
    }
#else
    pthread_t pt;
    if (pthread_create(&pt, NULL, llir_posix_thread_trampoline, ctx) == 0) {
        g_llir_threads[slot].handle = pt;
        g_llir_threads[slot].active = 1;
    } else {
        free(ctx);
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
