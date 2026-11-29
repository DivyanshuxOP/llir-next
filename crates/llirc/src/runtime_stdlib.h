#ifndef LLIR_RUNTIME_STDLIB_H
#define LLIR_RUNTIME_STDLIB_H

#include <ctype.h>
#include <limits.h>
#include <math.h>
#include <stdatomic.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#ifdef LLIR_RT_EXPORT
#define LLIR_FN
#define LLIR_GLOBAL
#else
#define LLIR_FN static inline
#define LLIR_GLOBAL static
#endif

#ifdef __cplusplus
extern "C" {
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

#define LLIR_SCRATCH_CAP (32U * 1024U)

typedef struct LlirScratch {
    unsigned char* buf;
    size_t used;
    size_t cap;
} LlirScratch;

LLIR_GLOBAL LlirArena g_llir_arena = {NULL, NULL, 0, 0};
LLIR_GLOBAL atomic_flag g_llir_arena_lock = ATOMIC_FLAG_INIT;
LLIR_GLOBAL _Thread_local LlirArena g_llir_scratch_overflow = {NULL, NULL, 0, 0};
LLIR_GLOBAL _Thread_local LlirArena g_llir_req_arena_storage = {NULL, NULL, 0, 0};
LLIR_GLOBAL _Thread_local LlirArena* g_llir_req_arena = NULL;
LLIR_GLOBAL _Thread_local LlirScratch g_llir_scratch = {NULL, 0, 0};

LLIR_FN void llir_lock_arena(void) {
    while (atomic_flag_test_and_set_explicit(&g_llir_arena_lock, memory_order_acquire)) {}
}

LLIR_FN void llir_unlock_arena(void) {
    atomic_flag_clear_explicit(&g_llir_arena_lock, memory_order_release);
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

LLIR_FN void llir_scratch_reset(void) {
    g_llir_scratch.used = 0;
    if (g_llir_scratch_overflow.head != NULL) {
        llir_arena_cleanup(&g_llir_scratch_overflow);
    }
}

LLIR_FN void llir_req_arena_enter(void) {
    if (g_llir_req_arena_storage.head != NULL) {
        llir_arena_cleanup(&g_llir_req_arena_storage);
    }
    g_llir_req_arena = &g_llir_req_arena_storage;
}

LLIR_FN void llir_req_arena_leave(void) {
    g_llir_req_arena = NULL;
    if (g_llir_req_arena_storage.head != NULL) {
        llir_arena_cleanup(&g_llir_req_arena_storage);
    }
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
    LlirArena* a = g_llir_req_arena ? g_llir_req_arena : &g_llir_arena;
    return llir_arena_alloc(a, size);
}

LLIR_FN void* llir_realloc(void* ptr, size_t new_size) {
    if (!ptr) {
        return llir_alloc(new_size);
    }
    LlirArena* owner = (((LlirAllocHeader*)ptr) - 1)->owner;
    if (!owner) {
        owner = &g_llir_arena;
    }
    return llir_arena_realloc(owner, ptr, new_size);
}

LLIR_FN void llir_free(void* ptr) {
    if (!ptr) {
        return;
    }
    LlirArena* owner = (((LlirAllocHeader*)ptr) - 1)->owner;
    if (!owner) {
        owner = &g_llir_arena;
    }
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

typedef struct LlirVec {
    int64_t* data;
    size_t len;
    size_t cap;
} LlirVec;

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
 * 6. HTTP Request Parser (llir_http_parse)
 * ========================================================================= */

typedef struct LlirHttpRequest {
    const char* method;
    const char* path;
    const char* body;
    size_t body_len;
    int valid;
} LlirHttpRequest;

LLIR_FN int llir_ascii_strncasecmp(const char* a, const char* b, size_t n) {
    for (size_t i = 0; i < n; i++) {
        unsigned char ca = (unsigned char)tolower((unsigned char)a[i]);
        unsigned char cb = (unsigned char)tolower((unsigned char)b[i]);
        if (ca != cb) {
            return (int)ca - (int)cb;
        }
        if (ca == '\0') {
            return 0;
        }
    }
    return 0;
}

LLIR_FN LlirHttpRequest* llir_http_make_invalid(void) {
    LlirHttpRequest* req = (LlirHttpRequest*)llir_scratch_alloc(sizeof(LlirHttpRequest));
    if (!req) {
        return NULL;
    }
    req->method = "";
    req->path = "";
    req->body = "";
    req->body_len = 0;
    req->valid = 0;
    return req;
}

typedef struct LlirHttpRequestExt {
    LlirHttpRequest base;
    uint32_t magic;
    const char* query;
    const char* headers_raw;
    size_t headers_len;
} LlirHttpRequestExt;

#define LLIR_HTTP_EXT_MAGIC 0x4C485251U

LLIR_FN LlirHttpRequest* llir_http_parse(const char* buf, size_t len) {
    if (!buf || len == 0) {
        return llir_http_make_invalid();
    }

    size_t line_end = 0;
    int found_nl = 0;
    while (line_end < len) {
        if (buf[line_end] == '\n') {
            found_nl = 1;
            break;
        }
        if (buf[line_end] == '\0') {
            return llir_http_make_invalid();
        }
        line_end++;
    }
    if (!found_nl) {
        return llir_http_make_invalid();
    }
    size_t line_clean_end = line_end;
    if (line_clean_end > 0 && buf[line_clean_end - 1] == '\r') {
        line_clean_end--;
    }

    size_t i = 0;
    size_t m_start = 0;
    while (i < line_clean_end && buf[i] != ' ') {
        unsigned char c = (unsigned char)buf[i];
        if (!isupper(c) && c != '-' && c != '_') {
            return llir_http_make_invalid();
        }
        i++;
    }
    size_t m_len = i - m_start;
    if (m_len == 0 || i >= line_clean_end) {
        return llir_http_make_invalid();
    }
    while (i < line_clean_end && buf[i] == ' ') {
        i++;
    }

    size_t t_start = i;
    while (i < line_clean_end && buf[i] != ' ') {
        i++;
    }
    size_t t_len = i - t_start;
    if (t_len == 0 || buf[t_start] != '/') {
        return llir_http_make_invalid();
    }
    size_t path_len = t_len;
    for (size_t k = 0; k < t_len; k++) {
        if (buf[t_start + k] == '?') {
            path_len = k;
            break;
        }
    }
    if (path_len == 0) {
        return llir_http_make_invalid();
    }

    while (i < line_clean_end && buf[i] == ' ') {
        i++;
    }

    size_t v_len = line_clean_end - i;
    if (v_len < 7 || memcmp(buf + i, "HTTP/", 5) != 0) {
        return llir_http_make_invalid();
    }

    size_t hdr_pos = line_end + 1;
    size_t body_offset = 0;
    int found_eoh = 0;
    int has_content_length = 0;
    size_t content_length = 0;

    while (hdr_pos < len) {
        if (buf[hdr_pos] == '\n') {
            body_offset = hdr_pos + 1;
            found_eoh = 1;
            break;
        }
        if (hdr_pos + 1 < len && buf[hdr_pos] == '\r' && buf[hdr_pos + 1] == '\n') {
            body_offset = hdr_pos + 2;
            found_eoh = 1;
            break;
        }

        size_t h_end = hdr_pos;
        while (h_end < len && buf[h_end] != '\n') {
            if (buf[h_end] == '\0') {
                return llir_http_make_invalid();
            }
            h_end++;
        }
        if (h_end >= len) {
            return llir_http_make_invalid();
        }
        size_t h_clean_end = h_end;
        if (h_clean_end > hdr_pos && buf[h_clean_end - 1] == '\r') {
            h_clean_end--;
        }

        size_t h_len = h_clean_end - hdr_pos;
        if (h_len == 0 || memchr(buf + hdr_pos, '\r', h_len) != NULL || memchr(buf + hdr_pos, ':', h_len) == NULL) {
            return llir_http_make_invalid();
        }
        if (h_len >= 18 && llir_ascii_strncasecmp(buf + hdr_pos, "Transfer-Encoding:", 18) == 0) {
            /* Disallow Transfer-Encoding to prevent CL.TE / TE.CL HTTP request smuggling */
            return llir_http_make_invalid();
        }
        if (h_len >= 15 && llir_ascii_strncasecmp(buf + hdr_pos, "Content-Length:", 15) == 0) {
            if (has_content_length) {
                /* Reject duplicate Content-Length headers to prevent CL.CL smuggling */
                return llir_http_make_invalid();
            }
            size_t p = hdr_pos + 15;
            while (p < h_clean_end && (buf[p] == ' ' || buf[p] == '\t')) {
                p++;
            }
            if (p >= h_clean_end || buf[p] < '0' || buf[p] > '9') {
                return llir_http_make_invalid();
            }
            size_t cl = 0;
            while (p < h_clean_end && buf[p] >= '0' && buf[p] <= '9') {
                size_t d = (size_t)(buf[p] - '0');
                if (cl > (SIZE_MAX - d) / 10) {
                    return llir_http_make_invalid();
                }
                cl = cl * 10 + d;
                p++;
            }
            while (p < h_clean_end && (buf[p] == ' ' || buf[p] == '\t')) {
                p++;
            }
            if (p != h_clean_end) {
                return llir_http_make_invalid();
            }
            has_content_length = 1;
            content_length = cl;
        }

        hdr_pos = h_end + 1;
    }

    if (!found_eoh) {
        return llir_http_make_invalid();
    }

    size_t remaining = (body_offset <= len) ? (len - body_offset) : 0;
    if (has_content_length && content_length > remaining) {
        return llir_http_make_invalid();
    }
    size_t actual_body_len = has_content_length ? content_length : remaining;

    LlirHttpRequestExt* ext = (LlirHttpRequestExt*)llir_scratch_alloc(sizeof(LlirHttpRequestExt));
    if (!ext) {
        return NULL;
    }

    size_t q_len = (path_len < t_len && buf[t_start + path_len] == '?')
        ? (t_len - path_len - 1)
        : 0;
    size_t hdr_block_start = line_end + 1;
    size_t hdr_block_len = (body_offset >= hdr_block_start) ? (body_offset - hdr_block_start) : 0;

    char* method_str = (char*)llir_scratch_alloc(m_len + 1);
    char* path_str = (char*)llir_scratch_alloc(path_len + 1);
    char* query_str = (char*)llir_scratch_alloc(q_len + 1);
    char* hdr_str = (char*)llir_scratch_alloc(hdr_block_len + 1);
    char* body_str = (char*)llir_scratch_alloc(actual_body_len + 1);
    if (!method_str || !path_str || !query_str || !hdr_str || !body_str) {
        return llir_http_make_invalid();
    }

    memcpy(method_str, buf + m_start, m_len);
    method_str[m_len] = '\0';

    memcpy(path_str, buf + t_start, path_len);
    path_str[path_len] = '\0';

    if (q_len > 0) {
        memcpy(query_str, buf + t_start + path_len + 1, q_len);
    }
    query_str[q_len] = '\0';

    if (hdr_block_len > 0) {
        memcpy(hdr_str, buf + hdr_block_start, hdr_block_len);
    }
    hdr_str[hdr_block_len] = '\0';

    if (actual_body_len > 0) {
        memcpy(body_str, buf + body_offset, actual_body_len);
    }
    body_str[actual_body_len] = '\0';

    ext->base.method = method_str;
    ext->base.path = path_str;
    ext->base.body = body_str;
    ext->base.body_len = actual_body_len;
    ext->base.valid = 1;
    ext->magic = LLIR_HTTP_EXT_MAGIC;
    ext->query = query_str;
    ext->headers_raw = hdr_str;
    ext->headers_len = hdr_block_len;
    return &ext->base;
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

typedef struct LlirArr {
    int* data;
    size_t len;
} LlirArr;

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

LLIR_FN const char* llir_read_file_str(const char* path) {
    if (!path) {
        return "";
    }
    FILE* f = fopen(path, "rb");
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
    if (!path || !content) {
        return;
    }
    FILE* f = fopen(path, "wb");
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
    if (!path || !content) {
        return;
    }
    FILE* f = fopen(path, "ab");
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

LLIR_FN int llir_dynvec_push(LlirDynVec* dv, LlirVal val) {
    if (!dv) return 0;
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

typedef struct LlirSB {
    char* data;
    size_t len;
    size_t cap;
} LlirSB;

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

#ifndef _WIN32
#include <dirent.h>
#include <dlfcn.h>
#include <netdb.h>
#include <poll.h>
#include <signal.h>
#include <sys/stat.h>
#include <sys/time.h>
#include <unistd.h>
typedef void* llir_s3_lib_t;
#else
#include <direct.h>
#include <signal.h>
typedef HMODULE llir_s3_lib_t;
#endif

LLIR_FN void llir_s3_load_sym(llir_s3_lib_t lib, const char* name, void* dst, size_t sz) {
#ifdef _WIN32
    FARPROC p = GetProcAddress(lib, name);
    memcpy(dst, &p, sz);
#else
    void* p = dlsym(lib, name);
    memcpy(dst, &p, sz);
#endif
}

LLIR_GLOBAL volatile sig_atomic_t g_llir_stop = 0;

static void llir_sig_handler(int sig) {
    (void)sig;
    g_llir_stop = 1;
}

LLIR_FN void llir_install_sig_handlers(void) {
    signal(SIGINT, llir_sig_handler);
#ifdef SIGTERM
    signal(SIGTERM, llir_sig_handler);
#endif
}

typedef struct LlirUrlParts {
    int is_tls;
    int port;
    char host[256];
    char path[1024];
} LlirUrlParts;

LLIR_FN int llir_parse_url(const char* url, LlirUrlParts* out) {
    if (!url || !out) return 0;
    memset(out, 0, sizeof(*out));
    const char* p = url;
    if (llir_ascii_strncasecmp(p, "https://", 8) == 0 || llir_ascii_strncasecmp(p, "wss://", 6) == 0) {
        out->is_tls = 1;
        out->port = 443;
        p = strchr(p, '/') + 2;
    } else if (llir_ascii_strncasecmp(p, "http://", 7) == 0 || llir_ascii_strncasecmp(p, "ws://", 5) == 0) {
        out->is_tls = 0;
        out->port = 80;
        p = strchr(p, '/') + 2;
    } else {
        return 0;
    }
    const char* slash = strchr(p, '/');
    const char* qm = strchr(p, '?');
    const char* frag = strchr(p, '#');
    const char* host_end = slash;
    if (qm && (!host_end || qm < host_end)) host_end = qm;
    if (frag && (!host_end || frag < host_end)) host_end = frag;
    if (!host_end) host_end = p + strlen(p);

    for (const char* c = p; c < host_end; c++) {
        if (*c == '@') return 0; /* Reject userinfo authority confusion */
    }

    const char* hstart = p;
    const char* hstop = host_end;
    const char* colon = NULL;
    if (*p == '[') {
        const char* rb = (const char*)memchr(p + 1, ']', (size_t)(host_end - p - 1));
        if (!rb) return 0;
        hstart = p + 1;
        hstop = rb;
        if (rb + 1 < host_end) {
            if (rb[1] != ':') return 0;
            colon = rb + 1;
        }
    } else {
        for (const char* c = p; c < host_end; c++) {
            if (*c == ':') { colon = c; hstop = c; break; }
        }
    }
    size_t hlen = (size_t)(hstop - hstart);
    if (hlen == 0 || hlen >= sizeof(out->host)) return 0;
    memcpy(out->host, hstart, hlen);
    out->host[hlen] = '\0';
    if (colon) {
        if (colon + 1 >= host_end) return 0;
        long pt = 0;
        for (const char* d = colon + 1; d < host_end; d++) {
            if (*d < '0' || *d > '9') return 0;
            pt = pt * 10 + (*d - '0');
            if (pt > 65535) return 0;
        }
        if (pt <= 0) return 0;
        out->port = (int)pt;
    }
    if (*host_end == '/') {
        snprintf(out->path, sizeof(out->path), "%s", host_end);
    } else if (*host_end == '?') {
        snprintf(out->path, sizeof(out->path), "/%s", host_end);
    } else {
        snprintf(out->path, sizeof(out->path), "/");
    }
    return 1;
}

LLIR_FN int llir_private_net_blocked(void) {
#ifdef LLIR_BLOCK_PRIVATE_NET
    return 1;
#else
    const char* v = getenv("LLIR_BLOCK_PRIVATE_NET");
    return (v && v[0] == '1' && v[1] == '\0') ? 1 : 0;
#endif
}

LLIR_FN int llir_ipv4_is_private(uint32_t ip_be) {
    uint32_t ip = ntohl(ip_be);
    uint8_t b0 = (uint8_t)((ip >> 24) & 0xFFu);
    uint8_t b1 = (uint8_t)((ip >> 16) & 0xFFu);
    uint8_t b2 = (uint8_t)((ip >> 8) & 0xFFu);
    if (b0 == 0) return 1;                                /* 0.0.0.0/8 */
    if (b0 == 10) return 1;                               /* 10.0.0.0/8 */
    if (b0 == 100 && b1 >= 64 && b1 <= 127) return 1;     /* 100.64.0.0/10 CGNAT */
    if (b0 == 127) return 1;                              /* 127.0.0.0/8 loopback */
    if (b0 == 169 && b1 == 254) return 1;                 /* 169.254.0.0/16 link-local / cloud metadata */
    if (b0 == 172 && b1 >= 16 && b1 <= 31) return 1;      /* 172.16.0.0/12 */
    if (b0 == 192 && b1 == 0 && b2 == 0) return 1;        /* 192.0.0.0/24 */
    if (b0 == 192 && b1 == 0 && b2 == 2) return 1;        /* TEST-NET-1 */
    if (b0 == 192 && b1 == 168) return 1;                 /* 192.168.0.0/16 */
    if (b0 == 198 && (b1 == 18 || b1 == 19)) return 1;    /* 198.18.0.0/15 */
    if (b0 >= 224) return 1;                              /* multicast / reserved / broadcast */
    return 0;
}

LLIR_FN int llir_sockaddr_is_private(const struct sockaddr* sa) {
    if (!sa) return 1;
    if (sa->sa_family == AF_INET) {
        const struct sockaddr_in* in4 = (const struct sockaddr_in*)sa;
        return llir_ipv4_is_private(in4->sin_addr.s_addr);
    }
    if (sa->sa_family == AF_INET6) {
        const struct sockaddr_in6* in6 = (const struct sockaddr_in6*)sa;
        const uint8_t* a = (const uint8_t*)in6->sin6_addr.s6_addr;
        static const uint8_t zeros16[16] = {0};
        if (memcmp(a, zeros16, 16) == 0) return 1; /* :: */
        static const uint8_t loop16[16] = {0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,1};
        if (memcmp(a, loop16, 16) == 0) return 1;  /* ::1 */
        if ((a[0] & 0xFEu) == 0xFCu) return 1;     /* fc00::/7 ULA */
        if (a[0] == 0xFEu && (a[1] & 0xC0u) == 0x80u) return 1; /* fe80::/10 link-local */
        if (a[0] == 0xFFu) return 1;               /* ff00::/8 multicast */
        static const uint8_t v4map[12] = {0,0,0,0,0,0,0,0,0,0,0xFF,0xFF};
        if (memcmp(a, v4map, 12) == 0) {
            uint32_t v4_be;
            memcpy(&v4_be, a + 12, 4);
            return llir_ipv4_is_private(v4_be);
        }
        return 0;
    }
    return 1;
}

LLIR_FN int llir_resolve_validate_host(const char* host, int port, int block_private, char* ip_buf, size_t ip_cap) {
    if (!host || host[0] == '\0') return 0;
    struct addrinfo hints = {0}, *res = NULL;
    hints.ai_family = AF_UNSPEC;
    hints.ai_socktype = SOCK_STREAM;
    char port_s[16];
    snprintf(port_s, sizeof(port_s), "%d", port);
    if (getaddrinfo(host, port_s, &hints, &res) != 0 || !res) {
        return 0;
    }
    int found = 0;
    for (struct addrinfo* cur = res; cur != NULL; cur = cur->ai_next) {
        if (cur->ai_family != AF_INET && cur->ai_family != AF_INET6) continue;
        if (block_private && llir_sockaddr_is_private(cur->ai_addr)) {
            freeaddrinfo(res);
            return 0;
        }
        if (!found && ip_buf && ip_cap > 0) {
            const void* src = (cur->ai_family == AF_INET)
                ? (const void*)&((const struct sockaddr_in*)cur->ai_addr)->sin_addr
                : (const void*)&((const struct sockaddr_in6*)cur->ai_addr)->sin6_addr;
            if (inet_ntop(cur->ai_family, (void*)src, ip_buf, (
#ifdef _WIN32
                socklen_t
#else
                socklen_t
#endif
            )ip_cap) != NULL) {
                found = 1;
            }
        } else if (!found) {
            found = 1;
        }
    }
    freeaddrinfo(res);
    return found;
}

LLIR_FN void llir_net_init(void) {
#ifdef _WIN32
    static int inited = 0;
    if (!inited) {
        WSADATA llir_wsa;
        WSAStartup(MAKEWORD(2, 2), &llir_wsa);
        atexit((void (*)(void))WSACleanup);
        inited = 1;
    }
#endif
}

LLIR_FN void llir_sleep(int ms) {
    if (ms <= 0) {
        return;
    }
#ifdef _WIN32
    Sleep((DWORD)ms);
#else
    struct timespec ts;
    ts.tv_sec = ms / 1000;
    ts.tv_nsec = (long)(ms % 1000) * 1000000L;
    nanosleep(&ts, NULL);
#endif
}

LLIR_FN void llir_sock_close(int s) {
    if (s < 0) {
        return;
    }
    if (s == g_llir_tls_sock && g_llir_tls_srv_ssl && g_llir_tls_srv_free) {
        g_llir_tls_srv_free(g_llir_tls_srv_ssl);
        g_llir_tls_srv_ssl = NULL;
    }
#ifdef _WIN32
    shutdown((SOCKET)s, SD_SEND);
    closesocket((SOCKET)s);
#else
    shutdown(s, SHUT_WR);
    close(s);
#endif
}

LLIR_FN int llir_sock_create(void) {
    llir_net_init();
    return (int)socket(AF_INET, SOCK_STREAM, 0);
}

LLIR_FN void llir_sock_bind(int sock, const char* ip, int port) {
    if (sock < 0 || !ip || port < 0 || port > 65535) {
        return;
    }
    int opt = 1;
#ifdef _WIN32
    setsockopt((SOCKET)sock, SOL_SOCKET, SO_REUSEADDR, (const char*)&opt, sizeof(opt));
#else
    setsockopt(sock, SOL_SOCKET, SO_REUSEADDR, &opt, sizeof(opt));
#endif
    struct sockaddr_in addr = {0};
    addr.sin_family = AF_INET;
    addr.sin_port = htons((uint16_t)port);
    if (inet_pton(AF_INET, ip, &addr.sin_addr) == 1) {
        if (bind((
#ifdef _WIN32
            SOCKET
#else
            int
#endif
        )sock, (struct sockaddr*)&addr, sizeof(addr)) < 0) {
            fprintf(stderr, "LLIR bind failed\n");
        }
    }
}

LLIR_FN int llir_sock_serve_bind(const char* ip, int port) {
    int s = llir_sock_create();
    if (s < 0) {
        llir_set_err("socket create failed");
        return -1;
    }
    int opt = 1;
#ifdef _WIN32
    DWORD rto = 5000;
    setsockopt((SOCKET)s, SOL_SOCKET, SO_REUSEADDR, (const char*)&opt, sizeof(opt));
    setsockopt((SOCKET)s, SOL_SOCKET, SO_RCVTIMEO, (const char*)&rto, sizeof(rto));
#else
    struct timeval tv;
    tv.tv_sec = 5;
    tv.tv_usec = 0;
    setsockopt(s, SOL_SOCKET, SO_REUSEADDR, &opt, sizeof(opt));
    setsockopt(s, SOL_SOCKET, SO_RCVTIMEO, &tv, sizeof(tv));
#endif
    struct sockaddr_in addr = {0};
    addr.sin_family = AF_INET;
    addr.sin_port = htons((uint16_t)port);
    const char* bind_ip = (ip && ip[0] != '\0') ? ip : "0.0.0.0";
    if (inet_pton(AF_INET, bind_ip, &addr.sin_addr) != 1 ||
        bind((
#ifdef _WIN32
            SOCKET
#else
            int
#endif
        )s, (struct sockaddr*)&addr, sizeof(addr)) < 0 ||
        listen((
#ifdef _WIN32
            SOCKET
#else
            int
#endif
        )s, 128) < 0) {
        llir_set_err("bind/listen failed");
        llir_sock_close(s);
        return -1;
    }
    return s;
}

LLIR_FN void llir_sock_listen(int sock) {
    if (sock >= 0) {
        if (listen((
#ifdef _WIN32
            SOCKET
#else
            int
#endif
        )sock, 128) < 0) {
            fprintf(stderr, "LLIR listen failed\n");
        }
    }
}

LLIR_FN int llir_sock_accept(int sock) {
    if (sock < 0) {
        return -1;
    }
    return (int)accept((
#ifdef _WIN32
        SOCKET
#else
        int
#endif
    )sock, NULL, NULL);
}

LLIR_FN int llir_sock_recv_raw(int s, char* buf, int cap) {
    if (s == g_llir_tls_sock && g_llir_tls_srv_ssl && g_llir_tls_srv_read) {
        return g_llir_tls_srv_read(g_llir_tls_srv_ssl, buf, cap);
    }
    return (int)recv((
#ifdef _WIN32
        SOCKET
#else
        int
#endif
    )s, buf, cap, 0);
}

LLIR_FN void llir_sock_write(int s, const char* data) {
    if (s < 0 || !data) {
        return;
    }
    size_t total = strlen(data);
    size_t sent = 0;
    int is_tls = (s == g_llir_tls_sock && g_llir_tls_srv_ssl && g_llir_tls_srv_write);
    while (sent < total) {
        int chunk = (total - sent > 65536) ? 65536 : (int)(total - sent);
        int n = is_tls
            ? g_llir_tls_srv_write(g_llir_tls_srv_ssl, data + sent, chunk)
            : (int)send((
#ifdef _WIN32
                SOCKET
#else
                int
#endif
            )s, data + sent, chunk, 0);
        if (n <= 0) {
            break;
        }
        sent += (size_t)n;
    }
}

LLIR_FN void llir_sock_resp(int s, int status, const char* ctype, const char* body) {
    if (s < 0) {
        return;
    }
    const char* b = body ? body : "";
    const char* ct = (ctype && ctype[0] != '\0') ? ctype : "text/plain";
    for (const char* q = ct; *q; q++) {
        if (*q == '\r' || *q == '\n') {
            ct = "text/plain";
            break;
        }
    }
    const char* reason = (status == 200) ? "OK" :
                         (status == 201) ? "Created" :
                         (status == 400) ? "Bad Request" :
                         (status == 401) ? "Unauthorized" :
                         (status == 404) ? "Not Found" : "Internal Server Error";
    size_t blen = strlen(b);
    size_t ctlen = strlen(ct);
    if (blen > SIZE_MAX - ctlen - 256) {
        llir_sock_close(s);
        return;
    }
    size_t hcap = blen + ctlen + 256;
    char sbuf[1024];
    char* resp = (hcap <= sizeof(sbuf)) ? sbuf : (char*)llir_scratch_alloc(hcap);
    if (!resp) {
        llir_sock_close(s);
        return;
    }
    int ka = g_llir_tls_keep_alive;
    int n = snprintf(
        resp, hcap,
        "HTTP/1.1 %d %s\r\nContent-Type: %s\r\nContent-Length: %zu\r\nConnection: %s\r\n\r\n%s",
        status, reason, ct, blen, ka ? "keep-alive" : "close", b
    );
    if (n > 0) {
        llir_sock_write(s, resp);
    }
    if (!ka) {
        llir_sock_close(s);
        if (s == g_llir_tls_sock) {
            g_llir_tls_sock = -1;
        }
    }
}

typedef void (*LlirServeWorker)(int client_sock);

#define LLIR_SERVE_POOL_THREADS 16
#define LLIR_SERVE_QUEUE_CAP 256

typedef struct LlirServePool {
    int socks[LLIR_SERVE_QUEUE_CAP];
    int head;
    int tail;
    int count;
    int stop;
    LlirServeWorker worker;
#ifdef _WIN32
    CRITICAL_SECTION mu;
    CONDITION_VARIABLE cv_nonempty;
#else
    pthread_mutex_t mu;
    pthread_cond_t cv_nonempty;
#endif
} LlirServePool;

#ifdef _WIN32
static DWORD WINAPI llir_serve_pool_win_worker(LPVOID p) {
    LlirServePool* pool = (LlirServePool*)p;
    for (;;) {
        EnterCriticalSection(&pool->mu);
        while (pool->count == 0 && !pool->stop) {
            SleepConditionVariableCS(&pool->cv_nonempty, &pool->mu, INFINITE);
        }
        if (pool->count == 0 && pool->stop) {
            LeaveCriticalSection(&pool->mu);
            break;
        }
        int csock = pool->socks[pool->head];
        pool->head = (pool->head + 1) % LLIR_SERVE_QUEUE_CAP;
        pool->count--;
        LeaveCriticalSection(&pool->mu);

        pool->worker(csock);
        llir_req_arena_leave();
        llir_scratch_reset();
    }
    llir_scratch_thread_cleanup();
    return 0;
}
#else
static void* llir_serve_pool_posix_worker(void* p) {
    LlirServePool* pool = (LlirServePool*)p;
    for (;;) {
        pthread_mutex_lock(&pool->mu);
        while (pool->count == 0 && !pool->stop) {
            pthread_cond_wait(&pool->cv_nonempty, &pool->mu);
        }
        if (pool->count == 0 && pool->stop) {
            pthread_mutex_unlock(&pool->mu);
            break;
        }
        int csock = pool->socks[pool->head];
        pool->head = (pool->head + 1) % LLIR_SERVE_QUEUE_CAP;
        pool->count--;
        pthread_mutex_unlock(&pool->mu);

        pool->worker(csock);
        llir_req_arena_leave();
        llir_scratch_reset();
    }
    llir_scratch_thread_cleanup();
    return NULL;
}
#endif

LLIR_FN void llir_sock_serve_run(int listen_sock, LlirServeWorker worker) {
    if (listen_sock < 0 || !worker) return;
    llir_install_sig_handlers();
    g_llir_stop = 0;

    LlirServePool pool;
    memset(&pool, 0, sizeof(pool));
    pool.worker = worker;
#ifdef _WIN32
    InitializeCriticalSection(&pool.mu);
    InitializeConditionVariable(&pool.cv_nonempty);
    HANDLE threads[LLIR_SERVE_POOL_THREADS];
    int spawned = 0;
    for (int i = 0; i < LLIR_SERVE_POOL_THREADS; i++) {
        HANDLE h = CreateThread(NULL, 0, llir_serve_pool_win_worker, &pool, 0, NULL);
        if (h) threads[spawned++] = h;
    }
#else
    pthread_mutex_init(&pool.mu, NULL);
    pthread_cond_init(&pool.cv_nonempty, NULL);
    pthread_t threads[LLIR_SERVE_POOL_THREADS];
    int spawned = 0;
    for (int i = 0; i < LLIR_SERVE_POOL_THREADS; i++) {
        if (pthread_create(&threads[spawned], NULL, llir_serve_pool_posix_worker, &pool) == 0) {
            spawned++;
        }
    }
#endif

    while (!g_llir_stop) {
#ifdef _WIN32
        fd_set rfds;
        FD_ZERO(&rfds);
        FD_SET((SOCKET)listen_sock, &rfds);
        struct timeval tv;
        tv.tv_sec = 0;
        tv.tv_usec = 200000;
        int ready = select(listen_sock + 1, &rfds, NULL, NULL, &tv);
#else
        struct pollfd pfd;
        pfd.fd = listen_sock;
        pfd.events = POLLIN;
        pfd.revents = 0;
        int ready = poll(&pfd, 1, 200);
#endif
        if (ready <= 0) continue;

        int csock = llir_sock_accept(listen_sock);
        if (csock < 0) continue;

#ifdef _WIN32
        DWORD rto = 5000;
        setsockopt((SOCKET)csock, SOL_SOCKET, SO_RCVTIMEO, (const char*)&rto, sizeof(rto));
#else
        struct timeval ctv;
        ctv.tv_sec = 5;
        ctv.tv_usec = 0;
        setsockopt(csock, SOL_SOCKET, SO_RCVTIMEO, &ctv, sizeof(ctv));
#endif

        int queued = 0;
        if (spawned > 0) {
#ifdef _WIN32
            EnterCriticalSection(&pool.mu);
            if (pool.count < LLIR_SERVE_QUEUE_CAP) {
                pool.socks[pool.tail] = csock;
                pool.tail = (pool.tail + 1) % LLIR_SERVE_QUEUE_CAP;
                pool.count++;
                queued = 1;
                WakeConditionVariable(&pool.cv_nonempty);
            }
            LeaveCriticalSection(&pool.mu);
#else
            pthread_mutex_lock(&pool.mu);
            if (pool.count < LLIR_SERVE_QUEUE_CAP) {
                pool.socks[pool.tail] = csock;
                pool.tail = (pool.tail + 1) % LLIR_SERVE_QUEUE_CAP;
                pool.count++;
                queued = 1;
                pthread_cond_signal(&pool.cv_nonempty);
            }
            pthread_mutex_unlock(&pool.mu);
#endif
        }
        if (!queued) {
            /* Backpressure: execute inline if pool unavailable or queue saturated */
            worker(csock);
            llir_req_arena_leave();
            llir_scratch_reset();
        }
    }

#ifdef _WIN32
    EnterCriticalSection(&pool.mu);
    pool.stop = 1;
    WakeAllConditionVariable(&pool.cv_nonempty);
    LeaveCriticalSection(&pool.mu);
    if (spawned > 0) {
        WaitForMultipleObjects((DWORD)spawned, threads, TRUE, 3000);
        for (int i = 0; i < spawned; i++) CloseHandle(threads[i]);
    }
    DeleteCriticalSection(&pool.mu);
#else
    pthread_mutex_lock(&pool.mu);
    pool.stop = 1;
    pthread_cond_broadcast(&pool.cv_nonempty);
    pthread_mutex_unlock(&pool.mu);
    for (int i = 0; i < spawned; i++) {
        pthread_join(threads[i], NULL);
    }
    pthread_mutex_destroy(&pool.mu);
    pthread_cond_destroy(&pool.cv_nonempty);
#endif
    llir_sock_close(listen_sock);
}

LLIR_FN const char* llir_sock_find_eoh(const char* buf, size_t len, size_t* out_sep) {
    for (size_t i = 0; i < len; i++) {
        if (i + 3 < len && buf[i] == '\r' && buf[i + 1] == '\n' && buf[i + 2] == '\r' && buf[i + 3] == '\n') {
            *out_sep = 4;
            return buf + i;
        }
        if (i + 1 < len && buf[i] == '\n' && buf[i + 1] == '\n') {
            *out_sep = 2;
            return buf + i;
        }
    }
    return NULL;
}

typedef struct LlirConnBuf {
    char leftover[16384];
    size_t leftover_len;
    int keep_alive;
} LlirConnBuf;

LLIR_FN LlirHttpRequest* llir_sock_read_req_ka(int s, LlirConnBuf* cbuf) {
    if (s < 0) {
        return llir_http_make_invalid();
    }
    const size_t MAX_HDR = 16384;
    const size_t MAX_BODY = 262144;
    char* buf = (char*)llir_scratch_alloc(MAX_HDR + 1);
    if (!buf) {
        return llir_http_make_invalid();
    }
    size_t total = 0;
    const char* hdr_end = NULL;
    size_t eoh_sep = 0;

    if (cbuf && cbuf->leftover_len > 0) {
        size_t copy_n = cbuf->leftover_len;
        if (copy_n > MAX_HDR) copy_n = MAX_HDR;
        memcpy(buf, cbuf->leftover, copy_n);
        total = copy_n;
        cbuf->leftover_len = 0;
        buf[total] = '\0';
        hdr_end = llir_sock_find_eoh(buf, total, &eoh_sep);
    }

    while (!hdr_end && total < MAX_HDR) {
        int n = llir_sock_recv_raw(s, buf + total, (int)(MAX_HDR - total));
        if (n <= 0) break;
        total += (size_t)n;
        buf[total] = '\0';
        hdr_end = llir_sock_find_eoh(buf, total, &eoh_sep);
    }
    if (total == 0 && cbuf != NULL) {
        return NULL; /* Clean EOF between keep-alive requests */
    }
    if (!hdr_end) {
        llir_sec_log("http", "400 Bad Request: incomplete or oversized headers");
        return llir_http_make_invalid();
    }

    size_t hdr_bytes = (size_t)(hdr_end - buf) + eoh_sep;
    size_t cl = 0;
    int seen_cl = 0;
    int is_http10 = 0;
    int conn_close = 0;
    int conn_ka = 0;

    const char* nl0 = (const char*)memchr(buf, '\n', (size_t)(hdr_end - buf));
    if (nl0) {
        size_t rl_len = (size_t)(nl0 - buf);
        if (rl_len >= 8 && memcmp(nl0 - 8, "HTTP/1.0", 8) == 0) {
            is_http10 = 1;
        } else if (rl_len >= 9 && nl0[-1] == '\r' && memcmp(nl0 - 9, "HTTP/1.0", 8) == 0) {
            is_http10 = 1;
        }
    }
    const char* allowed_origin = getenv("LLIR_ALLOWED_ORIGIN");
    int origin_checked = (allowed_origin == NULL || allowed_origin[0] == '\0');
    int origin_ok = origin_checked;

    const char* scan = nl0 ? (nl0 + 1) : hdr_end;
    while (scan < hdr_end) {
        const char* nl = (const char*)memchr(scan, '\n', (size_t)(hdr_end - scan));
        const char* line_end = nl ? nl : hdr_end;
        const char* clean_end = (line_end > scan && line_end[-1] == '\r') ? (line_end - 1) : line_end;
        size_t hlen = (size_t)(clean_end - scan);
        if (hlen >= 18 && llir_ascii_strncasecmp(scan, "Transfer-Encoding:", 18) == 0) {
            llir_sec_log("http", "400 Bad Request: disallowed Transfer-Encoding");
            return llir_http_make_invalid();
        }
        if (hlen >= 11 && llir_ascii_strncasecmp(scan, "Connection:", 11) == 0) {
            const char* cp = scan + 11;
            while (cp < clean_end && (*cp == ' ' || *cp == '\t')) cp++;
            size_t clen = (size_t)(clean_end - cp);
            if (clen >= 5 && llir_ascii_strncasecmp(cp, "close", 5) == 0) {
                conn_close = 1;
            } else if (clen >= 10 && llir_ascii_strncasecmp(cp, "keep-alive", 10) == 0) {
                conn_ka = 1;
            }
        }
        if (!origin_checked && hlen >= 7 && llir_ascii_strncasecmp(scan, "Origin:", 7) == 0) {
            const char* op = scan + 7;
            while (op < clean_end && (*op == ' ' || *op == '\t')) op++;
            size_t olen = (size_t)(clean_end - op);
            size_t alen = strlen(allowed_origin);
            origin_ok = (olen == alen && memcmp(op, allowed_origin, alen) == 0);
            origin_checked = 1;
        }
        if (hlen >= 15 && llir_ascii_strncasecmp(scan, "Content-Length:", 15) == 0) {
            if (seen_cl) {
                llir_sec_log("http", "400 Bad Request: duplicate Content-Length");
                return llir_http_make_invalid();
            }
            const char* p = scan + 15;
            while (p < clean_end && (*p == ' ' || *p == '\t')) p++;
            if (p >= clean_end || *p < '0' || *p > '9') {
                llir_sec_log("http", "400 Bad Request: invalid Content-Length");
                return llir_http_make_invalid();
            }
            while (p < clean_end && *p >= '0' && *p <= '9') {
                size_t d = (size_t)(*p - '0');
                if (cl > (MAX_BODY - d) / 10) {
                    llir_sec_log("http", "400 Bad Request: Content-Length exceeds 256 KiB");
                    return llir_http_make_invalid();
                }
                cl = cl * 10 + d;
                p++;
            }
            while (p < clean_end && (*p == ' ' || *p == '\t')) p++;
            if (p != clean_end) {
                llir_sec_log("http", "400 Bad Request: trailing chars in Content-Length");
                return llir_http_make_invalid();
            }
            seen_cl = 1;
        }
        if (!nl) break;
        scan = nl + 1;
    }

    if (!origin_ok) {
        llir_sec_log("http", "400 Bad Request: Origin mismatch against LLIR_ALLOWED_ORIGIN");
        return llir_http_make_invalid();
    }
    if (cbuf) {
        cbuf->keep_alive = conn_close ? 0 : (is_http10 ? conn_ka : 1);
    }

    size_t want = hdr_bytes + cl;
    if (want > total) {
        if (want > MAX_HDR) {
            char* big = (char*)llir_scratch_alloc(want + 1);
            if (!big) {
                return llir_http_make_invalid();
            }
            memcpy(big, buf, total);
            buf = big;
        }
        while (total < want) {
            int m = llir_sock_recv_raw(s, buf + total, (int)(want - total));
            if (m <= 0) {
                return llir_http_make_invalid();
            }
            total += (size_t)m;
        }
        buf[total] = '\0';
    } else if (cbuf && total > want) {
        size_t extra = total - want;
        if (extra > sizeof(cbuf->leftover)) {
            extra = sizeof(cbuf->leftover);
        }
        memcpy(cbuf->leftover, buf + want, extra);
        cbuf->leftover_len = extra;
        buf[want] = '\0';
    }
    return llir_http_parse(buf, want);
}

LLIR_FN LlirHttpRequest* llir_sock_read_req(int s) {
    return llir_sock_read_req_ka(s, NULL);
}

LLIR_FN void llir_win_msg(const char* title, const char* body) {
#ifdef _WIN32
    MessageBoxA(NULL, body ? body : "", title ? title : "", MB_OK | MB_ICONINFORMATION);
#else
    printf("[%s] %s\n", title ? title : "", body ? body : "");
#endif
}

LLIR_FN void llir_win_create(const char* title, int width, int height) {
#ifdef _WIN32
    WNDCLASSA wc = {0};
    wc.lpfnWndProc = DefWindowProcA;
    wc.hInstance = GetModuleHandle(NULL);
    wc.lpszClassName = "LLIR_WinClass";
    wc.hCursor = LoadCursor(NULL, IDC_ARROW);
    RegisterClassA(&wc);
    HWND hwnd = CreateWindowExA(
        0, "LLIR_WinClass", title ? title : "LLIR",
        WS_OVERLAPPEDWINDOW | WS_VISIBLE,
        CW_USEDEFAULT, CW_USEDEFAULT, width, height,
        NULL, NULL, wc.hInstance, NULL
    );
    if (hwnd != NULL) {
        MSG msg;
        while (GetMessageA(&msg, NULL, 0, 0) > 0) {
            TranslateMessage(&msg);
            DispatchMessageA(&msg);
        }
    }
#else
    printf("[Native Window: %s (%dx%d)]\n", title ? title : "", width, height);
#endif
}

#ifdef _WIN32
LLIR_FN void llir_win32_append_arg(char** buf, size_t* len, size_t* cap, const char* arg) {
    size_t alen = strlen(arg);
    size_t needed = *len + alen * 2 + 5;
    if (needed > *cap) {
        size_t ncap = needed * 2;
        char* nb = (char*)llir_realloc(*buf, ncap);
        if (!nb) return;
        *buf = nb;
        *cap = ncap;
    }
    if (*len > 0) {
        (*buf)[(*len)++] = ' ';
    }
    (*buf)[(*len)++] = '"';
    for (size_t i = 0; i < alen; i++) {
        size_t bs = 0;
        while (i < alen && arg[i] == '\\') {
            bs++;
            i++;
        }
        if (i == alen) {
            for (size_t k = 0; k < bs * 2; k++) (*buf)[(*len)++] = '\\';
            break;
        } else if (arg[i] == '"') {
            for (size_t k = 0; k < bs * 2 + 1; k++) (*buf)[(*len)++] = '\\';
            (*buf)[(*len)++] = '"';
        } else {
            for (size_t k = 0; k < bs; k++) (*buf)[(*len)++] = '\\';
            (*buf)[(*len)++] = arg[i];
        }
    }
    (*buf)[(*len)++] = '"';
    (*buf)[*len] = '\0';
}
#endif

LLIR_FN const char* llir_exec_argv_status(const char* const* argv, int* out_code) {
    if (out_code) *out_code = -1;
    if (!argv || !argv[0]) return "";
#ifdef _WIN32
    size_t cap = 512;
    size_t len = 0;
    char* cmdline = (char*)llir_alloc(cap);
    if (!cmdline) return "";
    for (size_t i = 0; argv[i] != NULL; i++) {
        llir_win32_append_arg(&cmdline, &len, &cap, argv[i]);
    }
    SECURITY_ATTRIBUTES sa;
    sa.nLength = sizeof(sa);
    sa.lpSecurityDescriptor = NULL;
    sa.bInheritHandle = TRUE;
    HANDLE hRead = NULL, hWrite = NULL;
    if (!CreatePipe(&hRead, &hWrite, &sa, 0)) {
        llir_free(cmdline);
        return "";
    }
    SetHandleInformation(hRead, HANDLE_FLAG_INHERIT, 0);
    STARTUPINFOA si;
    ZeroMemory(&si, sizeof(si));
    si.cb = sizeof(si);
    si.hStdOutput = hWrite;
    si.hStdError = hWrite;
    si.dwFlags |= STARTF_USESTDHANDLES;
    PROCESS_INFORMATION pi;
    ZeroMemory(&pi, sizeof(pi));
    BOOL ok = CreateProcessA(NULL, cmdline, NULL, NULL, TRUE, CREATE_NO_WINDOW, NULL, NULL, &si, &pi);
    CloseHandle(hWrite);
    llir_free(cmdline);
    if (!ok) {
        CloseHandle(hRead);
        return "";
    }
    size_t out_cap = 4096;
    size_t out_len = 0;
    const size_t max_out = 16U * 1024U * 1024U;
    char* out_buf = (char*)llir_alloc(out_cap);
    if (out_buf) {
        for (;;) {
            if (out_len + 1 >= out_cap) {
                if (out_cap >= max_out) break;
                size_t ncap = (out_cap <= max_out / 2) ? (out_cap * 2) : (max_out + 1);
                char* nb = (char*)llir_realloc(out_buf, ncap);
                if (!nb) break;
                out_buf = nb;
                out_cap = ncap;
            }
            DWORD bytes_read = 0;
            if (!ReadFile(hRead, out_buf + out_len, (DWORD)(out_cap - out_len - 1), &bytes_read, NULL) || bytes_read == 0) {
                break;
            }
            out_len += (size_t)bytes_read;
        }
        out_buf[out_len] = '\0';
    }
    CloseHandle(hRead);
    WaitForSingleObject(pi.hProcess, INFINITE);
    DWORD exit_code = 0;
    if (GetExitCodeProcess(pi.hProcess, &exit_code) && out_code) {
        *out_code = (int)exit_code;
    }
    CloseHandle(pi.hProcess);
    CloseHandle(pi.hThread);
    return out_buf ? out_buf : "";
#else
    int pipefd[2];
    if (pipe(pipefd) != 0) return "";
    pid_t pid = fork();
    if (pid < 0) {
        close(pipefd[0]);
        close(pipefd[1]);
        return "";
    }
    if (pid == 0) {
        close(pipefd[0]);
        dup2(pipefd[1], STDOUT_FILENO);
        close(pipefd[1]);
        execvp(argv[0], (char* const*)argv);
        _exit(127);
    }
    close(pipefd[1]);
    size_t out_cap = 4096;
    size_t out_len = 0;
    const size_t max_out = 16U * 1024U * 1024U;
    char* out_buf = (char*)llir_alloc(out_cap);
    if (out_buf) {
        for (;;) {
            if (out_len + 1 >= out_cap) {
                if (out_cap >= max_out) break;
                size_t ncap = (out_cap <= max_out / 2) ? (out_cap * 2) : (max_out + 1);
                char* nb = (char*)llir_realloc(out_buf, ncap);
                if (!nb) break;
                out_buf = nb;
                out_cap = ncap;
            }
            ssize_t nr = read(pipefd[0], out_buf + out_len, out_cap - out_len - 1);
            if (nr <= 0) break;
            out_len += (size_t)nr;
        }
        out_buf[out_len] = '\0';
    }
    close(pipefd[0]);
    int status = 0;
    waitpid(pid, &status, 0);
    if (out_code) {
        if (WIFEXITED(status)) *out_code = WEXITSTATUS(status);
        else *out_code = -1;
    }
    return out_buf ? out_buf : "";
#endif
}

LLIR_FN const char* llir_exec_argv(const char* const* argv) {
    return llir_exec_argv_status(argv, NULL);
}

LLIR_FN const char* llir_env_get(const char* name, const char* fallback) {
    if (!name || name[0] == '\0') return fallback ? fallback : "";
    const char* v = getenv(name);
    if (!v) return fallback ? fallback : "";
    return v;
}

LLIR_FN const char* llir_sh_exec_line(const char* cmd) {
    if (!cmd || cmd[0] == '\0') return "";
    const char* argv[65];
    int argc = 0;
    const char* p = cmd;
    while (*p && argc < 64) {
        while (*p == ' ' || *p == '\t' || *p == '\n' || *p == '\r') p++;
        if (!*p) break;
        char quote = 0;
        if (*p == '"' || *p == '\'') quote = *p++;
        const char* st = p;
        if (quote) {
            while (*p && *p != quote) p++;
        } else {
            while (*p && *p != ' ' && *p != '\t' && *p != '\n' && *p != '\r') p++;
        }
        size_t len = (size_t)(p - st);
        char* arg = (char*)llir_scratch_alloc(len + 1);
        if (!arg) break;
        if (len > 0) memcpy(arg, st, len);
        arg[len] = '\0';
        argv[argc++] = arg;
        if (quote && *p == quote) p++;
    }
    argv[argc] = NULL;
    if (argc == 0) return "";
    int code = 0;
    const char* out = llir_exec_argv_status(argv, &code);
    if (code != 0) llir_set_err("command failed");
    return out;
}

LLIR_FN const char* llir_sh_exec_argv(int argc, const char* const* argv) {
    if (argc <= 0 || !argv) return "";
    int code = 0;
    const char* out = llir_exec_argv_status(argv, &code);
    if (code != 0) llir_set_err("command failed");
    return out;
}

LLIR_FN int llir_hdr_is_safe(const char* s) {
    if (!s) return 0;
    for (const char* p = s; *p; p++) {
        if (*p == '\r' || *p == '\n' || *p == '\0') return 0;
    }
    return 1;
}

#ifndef _WIN32
typedef void LLIR_CURL;
typedef struct llir_curl_slist llir_curl_slist;
typedef LLIR_CURL* (*llir_curl_init_fn)(void);
typedef void (*llir_curl_cleanup_fn)(LLIR_CURL*);
typedef int (*llir_curl_setopt_fn)(LLIR_CURL*, int, ...);
typedef int (*llir_curl_perform_fn)(LLIR_CURL*);
typedef int (*llir_curl_getinfo_fn)(LLIR_CURL*, int, ...);
typedef llir_curl_slist* (*llir_curl_slist_append_fn)(llir_curl_slist*, const char*);
typedef void (*llir_curl_slist_free_fn)(llir_curl_slist*);

typedef struct LlirCurlApi {
    int loaded;
    int ok;
    llir_curl_init_fn easy_init;
    llir_curl_cleanup_fn easy_cleanup;
    llir_curl_setopt_fn easy_setopt;
    llir_curl_perform_fn easy_perform;
    llir_curl_getinfo_fn easy_getinfo;
    llir_curl_slist_append_fn slist_append;
    llir_curl_slist_free_fn slist_free_all;
} LlirCurlApi;

LLIR_GLOBAL LlirCurlApi g_llir_curl = {0};

LLIR_FN int llir_curl_ensure(void) {
    if (g_llir_curl.loaded) return g_llir_curl.ok;
    g_llir_curl.loaded = 1;
    void* lib = dlopen("libcurl.so.4", RTLD_LAZY);
    if (!lib) lib = dlopen("libcurl-gnutls.so.4", RTLD_LAZY);
    if (!lib) lib = dlopen("libcurl.so", RTLD_LAZY);
    if (!lib) return 0;
    llir_s3_load_sym(lib, "curl_easy_init", &g_llir_curl.easy_init, sizeof(void*));
    llir_s3_load_sym(lib, "curl_easy_cleanup", &g_llir_curl.easy_cleanup, sizeof(void*));
    llir_s3_load_sym(lib, "curl_easy_setopt", &g_llir_curl.easy_setopt, sizeof(void*));
    llir_s3_load_sym(lib, "curl_easy_perform", &g_llir_curl.easy_perform, sizeof(void*));
    llir_s3_load_sym(lib, "curl_easy_getinfo", &g_llir_curl.easy_getinfo, sizeof(void*));
    llir_s3_load_sym(lib, "curl_slist_append", &g_llir_curl.slist_append, sizeof(void*));
    llir_s3_load_sym(lib, "curl_slist_free_all", &g_llir_curl.slist_free_all, sizeof(void*));
    g_llir_curl.ok = (g_llir_curl.easy_init && g_llir_curl.easy_cleanup &&
                      g_llir_curl.easy_setopt && g_llir_curl.easy_perform &&
                      g_llir_curl.easy_getinfo) ? 1 : 0;
    return g_llir_curl.ok;
}

static size_t llir_curl_write_cb(char* ptr, size_t size, size_t nmemb, void* userdata) {
    if (size > 0 && nmemb > SIZE_MAX / size) return 0;
    size_t total = size * nmemb;
    LlirSB* sb = (LlirSB*)userdata;
    if (!sb) return 0;
    const size_t max_body = 16U * 1024U * 1024U;
    if (total > max_body || sb->len > max_body - total) {
        return 0;
    }
    if (ptr && total > 0) llir_sb_append_n(sb, ptr, total);
    return total;
}

LLIR_FN const char* llir_http_inproc(
    const char* method, const char* url, const char* body,
    const char** hdrs, int nhdrs, int* handled
) {
    *handled = 0;
    if (!llir_curl_ensure()) return "";
    LLIR_CURL* c = g_llir_curl.easy_init();
    if (!c) return "";
    *handled = 1;

    LlirSB sb;
    llir_sb_init(&sb);
    llir_curl_slist* list = NULL;
    llir_curl_slist* resolve_list = NULL;
    for (int i = 0; i < nhdrs && g_llir_curl.slist_append; i++) {
        list = g_llir_curl.slist_append(list, hdrs[i]);
    }
    int block_priv = llir_private_net_blocked();
    if (block_priv) {
        LlirUrlParts up;
        char pin_ip[128] = {0};
        if (!llir_parse_url(url, &up) || !llir_resolve_validate_host(up.host, up.port, 1, pin_ip, sizeof(pin_ip))) {
            if (list && g_llir_curl.slist_free_all) g_llir_curl.slist_free_all(list);
            g_llir_curl.easy_cleanup(c);
            llir_set_err("private network target blocked");
            return "";
        }
        if (g_llir_curl.slist_append && pin_ip[0] != '\0') {
            char rspec[512];
            snprintf(rspec, sizeof(rspec), "%s:%d:%s", up.host, up.port, pin_ip);
            resolve_list = g_llir_curl.slist_append(NULL, rspec);
            if (resolve_list) g_llir_curl.easy_setopt(c, 10203 /*CURLOPT_RESOLVE*/, resolve_list);
        }
    }
    g_llir_curl.easy_setopt(c, 10002 /*URL*/, url);
    g_llir_curl.easy_setopt(c, 10036 /*CUSTOMREQUEST*/, method);
    g_llir_curl.easy_setopt(c, 13 /*TIMEOUT*/, 30L);
    g_llir_curl.easy_setopt(c, 52 /*FOLLOWLOCATION*/, block_priv ? 0L : 1L);
    g_llir_curl.easy_setopt(c, 68 /*MAXREDIRS*/, block_priv ? 0L : 10L);
    g_llir_curl.easy_setopt(c, 181 /*CURLOPT_PROTOCOLS*/, 3L /*HTTP|HTTPS*/);
    g_llir_curl.easy_setopt(c, 182 /*CURLOPT_REDIR_PROTOCOLS*/, 3L /*HTTP|HTTPS*/);
    g_llir_curl.easy_setopt(c, 99 /*NOSIGNAL*/, 1L);
    g_llir_curl.easy_setopt(c, 20011 /*WRITEFUNCTION*/, llir_curl_write_cb);
    g_llir_curl.easy_setopt(c, 10001 /*WRITEDATA*/, &sb);
    if (list) g_llir_curl.easy_setopt(c, 10023 /*HTTPHEADER*/, list);
    if (body && body[0] != '\0') {
        size_t blen = strlen(body);
        g_llir_curl.easy_setopt(c, 10015 /*POSTFIELDS*/, body);
        g_llir_curl.easy_setopt(c, 60 /*POSTFIELDSIZE*/, (long)blen);
    }

    int rc = g_llir_curl.easy_perform(c);
    long status = 0;
    if (rc == 0) {
        g_llir_curl.easy_getinfo(c, 0x200002 /*CURLINFO_RESPONSE_CODE*/, &status);
        g_llir_tls_http_status = (int)status;
    } else {
        llir_set_err("http request failed");
    }
    if (list && g_llir_curl.slist_free_all) g_llir_curl.slist_free_all(list);
    if (resolve_list && g_llir_curl.slist_free_all) g_llir_curl.slist_free_all(resolve_list);
    g_llir_curl.easy_cleanup(c);
    return llir_sb_finish_scratch(&sb);
}
#else
typedef void* LLIR_HINTERNET;
typedef LLIR_HINTERNET (WINAPI *llir_wh_open_fn)(LPCWSTR, DWORD, LPCWSTR, LPCWSTR, DWORD);
typedef LLIR_HINTERNET (WINAPI *llir_wh_connect_fn)(LLIR_HINTERNET, LPCWSTR, unsigned short, DWORD);
typedef LLIR_HINTERNET (WINAPI *llir_wh_openreq_fn)(LLIR_HINTERNET, LPCWSTR, LPCWSTR, LPCWSTR, LPCWSTR, LPCWSTR*, DWORD);
typedef BOOL (WINAPI *llir_wh_addhdr_fn)(LLIR_HINTERNET, LPCWSTR, DWORD, DWORD);
typedef BOOL (WINAPI *llir_wh_send_fn)(LLIR_HINTERNET, LPCWSTR, DWORD, LPVOID, DWORD, DWORD, DWORD_PTR);
typedef BOOL (WINAPI *llir_wh_recv_fn)(LLIR_HINTERNET, LPVOID);
typedef BOOL (WINAPI *llir_wh_qhdr_fn)(LLIR_HINTERNET, DWORD, LPCWSTR, LPVOID, LPDWORD, LPDWORD);
typedef BOOL (WINAPI *llir_wh_qavail_fn)(LLIR_HINTERNET, LPDWORD);
typedef BOOL (WINAPI *llir_wh_read_fn)(LLIR_HINTERNET, LPVOID, DWORD, LPDWORD);
typedef BOOL (WINAPI *llir_wh_close_fn)(LLIR_HINTERNET);
typedef BOOL (WINAPI *llir_wh_timeout_fn)(LLIR_HINTERNET, int, int, int, int);
typedef BOOL (WINAPI *llir_wh_setopt_fn)(LLIR_HINTERNET, DWORD, LPVOID, DWORD);

typedef struct LlirWinHttpApi {
    int loaded;
    int ok;
    llir_wh_open_fn open;
    llir_wh_connect_fn connect;
    llir_wh_openreq_fn open_req;
    llir_wh_addhdr_fn add_hdr;
    llir_wh_send_fn send_req;
    llir_wh_recv_fn recv_resp;
    llir_wh_qhdr_fn query_hdrs;
    llir_wh_qavail_fn query_avail;
    llir_wh_read_fn read_data;
    llir_wh_close_fn close_h;
    llir_wh_timeout_fn set_to;
    llir_wh_setopt_fn set_opt;
} LlirWinHttpApi;

LLIR_GLOBAL LlirWinHttpApi g_llir_wh = {0};

LLIR_FN int llir_winhttp_ensure(void) {
    if (g_llir_wh.loaded) return g_llir_wh.ok;
    g_llir_wh.loaded = 1;
    HMODULE lib = LoadLibraryA("winhttp.dll");
    if (!lib) return 0;
    llir_s3_load_sym(lib, "WinHttpOpen", &g_llir_wh.open, sizeof(void*));
    llir_s3_load_sym(lib, "WinHttpConnect", &g_llir_wh.connect, sizeof(void*));
    llir_s3_load_sym(lib, "WinHttpOpenRequest", &g_llir_wh.open_req, sizeof(void*));
    llir_s3_load_sym(lib, "WinHttpAddRequestHeaders", &g_llir_wh.add_hdr, sizeof(void*));
    llir_s3_load_sym(lib, "WinHttpSendRequest", &g_llir_wh.send_req, sizeof(void*));
    llir_s3_load_sym(lib, "WinHttpReceiveResponse", &g_llir_wh.recv_resp, sizeof(void*));
    llir_s3_load_sym(lib, "WinHttpQueryHeaders", &g_llir_wh.query_hdrs, sizeof(void*));
    llir_s3_load_sym(lib, "WinHttpQueryDataAvailable", &g_llir_wh.query_avail, sizeof(void*));
    llir_s3_load_sym(lib, "WinHttpReadData", &g_llir_wh.read_data, sizeof(void*));
    llir_s3_load_sym(lib, "WinHttpCloseHandle", &g_llir_wh.close_h, sizeof(void*));
    llir_s3_load_sym(lib, "WinHttpSetTimeouts", &g_llir_wh.set_to, sizeof(void*));
    llir_s3_load_sym(lib, "WinHttpSetOption", &g_llir_wh.set_opt, sizeof(void*));
    g_llir_wh.ok = (g_llir_wh.open && g_llir_wh.connect && g_llir_wh.open_req &&
                    g_llir_wh.send_req && g_llir_wh.recv_resp && g_llir_wh.query_hdrs &&
                    g_llir_wh.query_avail && g_llir_wh.read_data && g_llir_wh.close_h) ? 1 : 0;
    return g_llir_wh.ok;
}

LLIR_FN const char* llir_http_inproc(
    const char* method, const char* url, const char* body,
    const char** hdrs, int nhdrs, int* handled
) {
    *handled = 0;
    LlirUrlParts up;
    if (!llir_parse_url(url, &up) || !llir_winhttp_ensure()) return "";
    *handled = 1;

    WCHAR whost[256], wpath[1024], wmeth[32];
    if (MultiByteToWideChar(CP_UTF8, 0, up.host, -1, whost, 256) <= 0 ||
        MultiByteToWideChar(CP_UTF8, 0, up.path, -1, wpath, 1024) <= 0 ||
        MultiByteToWideChar(CP_UTF8, 0, method, -1, wmeth, 32) <= 0) {
        llir_set_err("http url/method encoding error");
        return "";
    }
    LLIR_HINTERNET sess = g_llir_wh.open(L"llir/0.2", 0, NULL, NULL, 0);
    if (!sess) { llir_set_err("WinHttpOpen failed"); return ""; }
    if (g_llir_wh.set_to) g_llir_wh.set_to(sess, 5000, 10000, 30000, 30000);
    LLIR_HINTERNET conn = g_llir_wh.connect(sess, whost, (unsigned short)up.port, 0);
    if (!conn) { g_llir_wh.close_h(sess); llir_set_err("WinHttpConnect failed"); return ""; }
    LLIR_HINTERNET req = g_llir_wh.open_req(
        conn, wmeth, wpath, NULL, NULL, NULL, up.is_tls ? 0x00800000u : 0u
    );
    if (!req) {
        g_llir_wh.close_h(conn);
        g_llir_wh.close_h(sess);
        llir_set_err("WinHttpOpenRequest failed");
        return "";
    }
    if (llir_private_net_blocked() && g_llir_wh.set_opt) {
        DWORD never_redir = 0u; /* WINHTTP_OPTION_REDIRECT_POLICY_NEVER */
        g_llir_wh.set_opt(req, 88u /* WINHTTP_OPTION_REDIRECT_POLICY */, &never_redir, sizeof(never_redir));
    }
    if (g_llir_wh.add_hdr) {
        for (int i = 0; i < nhdrs; i++) {
            WCHAR wh[512];
            if (MultiByteToWideChar(CP_UTF8, 0, hdrs[i], -1, wh, 512) > 0) {
                g_llir_wh.add_hdr(req, wh, (DWORD)-1L, 0x20000000u);
            }
        }
    }
    DWORD blen = (body && body[0] != '\0') ? (DWORD)strlen(body) : 0;
    BOOL ok = g_llir_wh.send_req(req, NULL, 0, (LPVOID)(blen ? body : NULL), blen, blen, 0);
    if (ok) ok = g_llir_wh.recv_resp(req, NULL);
    LlirSB sb;
    llir_sb_init(&sb);
    const size_t max_body = 16U * 1024U * 1024U;
    if (ok) {
        DWORD st = 0, st_sz = sizeof(st);
        if (g_llir_wh.query_hdrs(req, 0x20000013u, NULL, &st, &st_sz, NULL)) {
            g_llir_tls_http_status = (int)st;
        }
        DWORD avail = 0;
        while (sb.len < max_body && g_llir_wh.query_avail(req, &avail) && avail > 0) {
            if (avail > 65536u) avail = 65536u;
            if ((size_t)avail > max_body - sb.len) avail = (DWORD)(max_body - sb.len);
            char chunk[65536];
            DWORD read_n = 0;
            if (!g_llir_wh.read_data(req, chunk, avail, &read_n) || read_n == 0) break;
            llir_sb_append_n(&sb, chunk, read_n);
        }
    } else {
        llir_set_err("http request failed");
    }
    g_llir_wh.close_h(req);
    g_llir_wh.close_h(conn);
    g_llir_wh.close_h(sess);
    return llir_sb_finish_scratch(&sb);
}
#endif

LLIR_FN const char* llir_http_exec_ex(
    const char* method, const char* url, const char* body,
    const LlirMap* hmap, const LlirDynMap* dhmap, const char* raw_hdr
) {
    g_llir_tls_http_status = 0;
    if (!method || !url || !llir_hdr_is_safe(method) || !llir_hdr_is_safe(url)) return "";
    if (llir_ascii_strncasecmp(url, "http://", 7) != 0 &&
        llir_ascii_strncasecmp(url, "https://", 8) != 0) {
        llir_set_err("unsupported url scheme");
        return "";
    }
    int block_priv = llir_private_net_blocked();
    char pin_ip[128] = {0};
    char resolve_arg[512] = {0};
    if (block_priv) {
        LlirUrlParts up;
        llir_net_init();
        if (!llir_parse_url(url, &up) || !llir_resolve_validate_host(up.host, up.port, 1, pin_ip, sizeof(pin_ip))) {
            llir_set_err("private network target blocked");
            return "";
        }
        if (pin_ip[0] != '\0') {
            snprintf(resolve_arg, sizeof(resolve_arg), "%s:%d:%s", up.host, up.port, pin_ip);
        }
    }

    const char* hdrs[64];
    int nhdrs = 0;
    int has_ct = 0;
    if (hmap && hmap->buckets) {
        for (size_t i = 0; i < hmap->cap && nhdrs < 60; i++) {
            LlirMapEntry* e = hmap->buckets[i];
            while (e && nhdrs < 60) {
                if (llir_hdr_is_safe(e->key) && llir_hdr_is_safe(e->val)) {
                    if (llir_ascii_strncasecmp(e->key, "content-type", 12) == 0 && strlen(e->key) == 12) {
                        has_ct = 1;
                    }
                    hdrs[nhdrs++] = llir_str_concat(e->key, llir_str_concat(": ", e->val));
                }
                e = e->next;
            }
        }
    }
    if (dhmap && dhmap->buckets) {
        for (size_t i = 0; i < dhmap->cap && nhdrs < 60; i++) {
            LlirDynMapEntry* e = dhmap->buckets[i];
            while (e && nhdrs < 60) {
                const char* val_s = llir_val_to_str(e->val);
                if (llir_hdr_is_safe(e->key) && llir_hdr_is_safe(val_s)) {
                    if (llir_ascii_strncasecmp(e->key, "content-type", 12) == 0 && strlen(e->key) == 12) {
                        has_ct = 1;
                    }
                    hdrs[nhdrs++] = llir_str_concat(e->key, llir_str_concat(": ", val_s));
                }
                e = e->next;
            }
        }
    }
    if (raw_hdr && raw_hdr[0] != '\0' && llir_hdr_is_safe(raw_hdr) && nhdrs < 60) {
        if (llir_ascii_strncasecmp(raw_hdr, "content-type:", 13) == 0) has_ct = 1;
        hdrs[nhdrs++] = raw_hdr;
    }
    if (body && body[0] != '\0' && !has_ct && nhdrs < 62) {
        hdrs[nhdrs++] = "Content-Type: application/json";
    }

    int handled = 0;
    const char* inproc = llir_http_inproc(method, url, body, hdrs, nhdrs, &handled);
    if (handled) return inproc;

    const char* tool =
#ifdef _WIN32
        "curl.exe";
#else
        "curl";
#endif
    const char* argv[140];
    int argc = 0;
    argv[argc++] = tool;
    argv[argc++] = "-sS";
    argv[argc++] = "--proto";
    argv[argc++] = "=http,https";
    argv[argc++] = "--proto-redir";
    argv[argc++] = "=http,https";
    argv[argc++] = "--max-redirs";
    argv[argc++] = block_priv ? "0" : "10";
    if (block_priv && resolve_arg[0] != '\0') {
        argv[argc++] = "--resolve";
        argv[argc++] = resolve_arg;
    }
    argv[argc++] = "--max-time";
    argv[argc++] = "30";
    argv[argc++] = "-X";
    argv[argc++] = method;
    for (int i = 0; i < nhdrs && argc + 2 < 130; i++) {
        argv[argc++] = "-H";
        argv[argc++] = hdrs[i];
    }
    if (body && body[0] != '\0') {
        argv[argc++] = "-d";
        argv[argc++] = body;
    }
    argv[argc++] = "-w";
    argv[argc++] = "\n__LLIR_HTTP_ST__:%{http_code}";
    argv[argc++] = url;
    argv[argc] = NULL;

    int exit_code = 0;
    const char* raw_out = llir_exec_argv_status(argv, &exit_code);
    if (!raw_out) return "";
    const char* marker = "\n__LLIR_HTTP_ST__:";
    const char* pos = strstr(raw_out, marker);
    if (pos) {
        const char* next = pos;
        while ((next = strstr(next + 1, marker)) != NULL) {
            pos = next;
        }
        g_llir_tls_http_status = llir_str_to_int(pos + strlen(marker));
        return llir_scratch_strndup(raw_out, (size_t)(pos - raw_out));
    }
    if (exit_code != 0) llir_set_err("http request failed");
    return raw_out;
}

LLIR_FN const char* llir_http_exec(const char* method, const char* url, const char* body) {
    return llir_http_exec_ex(method, url, body, NULL, NULL, NULL);
}

/* Parameterized SQLite Engine (in-process libsqlite3 via dlopen on Linux, safe fallback on Win32) */

#define LLIR_SQL_BIND_TEXT 0
#define LLIR_SQL_BIND_INT  1
#define LLIR_SQL_BIND_FLT  2

typedef struct LlirSqlBind {
    int kind;
    int64_t i;
    double f;
    const char* s;
} LlirSqlBind;

LLIR_FN LlirSqlBind llir_sql_bind_str(const char* s) {
    LlirSqlBind b;
    b.kind = LLIR_SQL_BIND_TEXT;
    b.i = 0;
    b.f = 0.0;
    b.s = s ? s : "";
    return b;
}

LLIR_FN LlirSqlBind llir_sql_bind_int(int64_t i) {
    LlirSqlBind b;
    b.kind = LLIR_SQL_BIND_INT;
    b.i = i;
    b.f = 0.0;
    b.s = NULL;
    return b;
}

LLIR_FN LlirSqlBind llir_sql_bind_flt(double f) {
    LlirSqlBind b;
    b.kind = LLIR_SQL_BIND_FLT;
    b.i = 0;
    b.f = f;
    b.s = NULL;
    return b;
}

LLIR_FN LlirSqlBind llir_sql_bind_val(LlirVal v) {
    if (v.tag == LLIR_VAL_INT) return llir_sql_bind_int(v.i);
    if (v.tag == LLIR_VAL_FLT) return llir_sql_bind_flt(v.f);
    return llir_sql_bind_str(llir_val_to_str(v));
}

LLIR_FN const char* llir_sql_format_cli_query(const char* sql, int nparams, const LlirSqlBind* params) {
    if (!sql) return "";
    if (nparams <= 0 || !params) return sql;
    LlirSB sb;
    llir_sb_init(&sb);
    int pi = 0;
    int in_sq = 0;
    int in_line_cmt = 0;
    int in_blk_cmt = 0;
    for (const char* p = sql; *p; p++) {
        if (in_line_cmt) {
            llir_sb_append_n(&sb, p, 1);
            if (*p == '\n') in_line_cmt = 0;
        } else if (in_blk_cmt) {
            if (*p == '*' && p[1] == '/') {
                llir_sb_append_n(&sb, "*/", 2);
                in_blk_cmt = 0;
                p++;
            } else {
                llir_sb_append_n(&sb, p, 1);
            }
        } else if (in_sq) {
            if (*p == '\'') {
                if (p[1] == '\'') {
                    llir_sb_append_n(&sb, "''", 2);
                    p++;
                } else {
                    in_sq = 0;
                    llir_sb_append_n(&sb, p, 1);
                }
            } else {
                llir_sb_append_n(&sb, p, 1);
            }
        } else if (*p == '-' && p[1] == '-') {
            in_line_cmt = 1;
            llir_sb_append_n(&sb, "--", 2);
            p++;
        } else if (*p == '/' && p[1] == '*') {
            in_blk_cmt = 1;
            llir_sb_append_n(&sb, "/*", 2);
            p++;
        } else if (*p == '\'') {
            in_sq = 1;
            llir_sb_append_n(&sb, p, 1);
        } else if (*p == '?' && pi < nparams) {
            const LlirSqlBind* b = &params[pi++];
            char nbuf[64];
            if (b->kind == LLIR_SQL_BIND_INT) {
                snprintf(nbuf, sizeof(nbuf), "%lld", (long long)b->i);
                llir_sb_append(&sb, nbuf);
            } else if (b->kind == LLIR_SQL_BIND_FLT) {
                if (!isfinite(b->f)) {
                    llir_sb_append(&sb, "NULL");
                } else {
                    snprintf(nbuf, sizeof(nbuf), "%.15g", b->f);
                    llir_sb_append(&sb, nbuf);
                }
            } else {
                llir_sb_append_n(&sb, "'", 1);
                const char* s = b->s ? b->s : "";
                for (const char* sp = s; *sp; sp++) {
                    if (*sp == '\'') llir_sb_append_n(&sb, "''", 2);
                    else llir_sb_append_n(&sb, sp, 1);
                }
                llir_sb_append_n(&sb, "'", 1);
            }
        } else {
            llir_sb_append_n(&sb, p, 1);
        }
    }
    return llir_sb_finish_scratch(&sb);
}

LLIR_FN int llir_file_exists(const char* path) {
    if (!path || path[0] == '\0') return 0;
#ifdef _WIN32
    DWORD attr = GetFileAttributesA(path);
    return (attr != INVALID_FILE_ATTRIBUTES) ? 1 : 0;
#else
    struct stat st;
    return (stat(path, &st) == 0) ? 1 : 0;
#endif
}

LLIR_FN int llir_mkdir(const char* path) {
    if (!path || path[0] == '\0') return -1;
#ifdef _WIN32
    if (_mkdir(path) == 0) return 0;
#else
    if (mkdir(path, 0755) == 0) return 0;
#endif
    return llir_file_exists(path) ? 0 : -1;
}

LLIR_FN LlirDynVec* llir_dir_list(const char* path) {
    LlirDynVec* dv = llir_dynvec_new();
    if (!dv || !path || path[0] == '\0') return dv;
#ifdef _WIN32
    char pat[1024];
    size_t plen = strlen(path);
    if (plen + 4 >= sizeof(pat)) return dv;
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
                llir_dynvec_push(dv, llir_val_str(fd.cFileName));
            }
        } while (FindNextFileA(h, &fd));
        FindClose(h);
    }
#else
    DIR* d = opendir(path);
    if (d) {
        struct dirent* ent;
        while ((ent = readdir(d)) != NULL) {
            if (strcmp(ent->d_name, ".") != 0 && strcmp(ent->d_name, "..") != 0) {
                llir_dynvec_push(dv, llir_val_str(ent->d_name));
            }
        }
        closedir(d);
    }
#endif
    return dv;
}

typedef struct sqlite3 sqlite3;
typedef struct sqlite3_stmt sqlite3_stmt;

typedef int (*llir_s3_open_fn)(const char*, sqlite3**);
typedef int (*llir_s3_close_fn)(sqlite3*);
typedef int (*llir_s3_busy_fn)(sqlite3*, int);
typedef int (*llir_s3_prep_fn)(sqlite3*, const char*, int, sqlite3_stmt**, const char**);
typedef int (*llir_s3_btext_fn)(sqlite3_stmt*, int, const char*, int, void(*)(void*));
typedef int (*llir_s3_bint64_fn)(sqlite3_stmt*, int, int64_t);
typedef int (*llir_s3_bdbl_fn)(sqlite3_stmt*, int, double);
typedef int (*llir_s3_step_fn)(sqlite3_stmt*);
typedef int (*llir_s3_fin_fn)(sqlite3_stmt*);
typedef int (*llir_s3_colcnt_fn)(sqlite3_stmt*);
typedef const char* (*llir_s3_colname_fn)(sqlite3_stmt*, int);
typedef int (*llir_s3_coltype_fn)(sqlite3_stmt*, int);
typedef int64_t (*llir_s3_colint_fn)(sqlite3_stmt*, int);
typedef double (*llir_s3_coldbl_fn)(sqlite3_stmt*, int);
typedef const unsigned char* (*llir_s3_coltxt_fn)(sqlite3_stmt*, int);
typedef int (*llir_s3_colbytes_fn)(sqlite3_stmt*, int);
typedef int (*llir_s3_changes_fn)(sqlite3*);
typedef int64_t (*llir_s3_lastid_fn)(sqlite3*);
typedef const char* (*llir_s3_errmsg_fn)(sqlite3*);

typedef struct LlirSqliteApi {
    int loaded;
    int ok;
    llir_s3_open_fn open;
    llir_s3_close_fn close;
    llir_s3_busy_fn busy_timeout;
    llir_s3_prep_fn prepare_v2;
    llir_s3_btext_fn bind_text;
    llir_s3_bint64_fn bind_int64;
    llir_s3_bdbl_fn bind_double;
    llir_s3_step_fn step;
    llir_s3_fin_fn finalize;
    llir_s3_colcnt_fn column_count;
    llir_s3_colname_fn column_name;
    llir_s3_coltype_fn column_type;
    llir_s3_colint_fn column_int64;
    llir_s3_coldbl_fn column_double;
    llir_s3_coltxt_fn column_text;
    llir_s3_colbytes_fn column_bytes;
    llir_s3_changes_fn changes;
    llir_s3_lastid_fn last_insert_rowid;
    llir_s3_errmsg_fn errmsg;
} LlirSqliteApi;

LLIR_GLOBAL LlirSqliteApi g_llir_s3 = {0};

LLIR_FN int llir_s3_ensure(void) {
    if (g_llir_s3.loaded) return g_llir_s3.ok;
    g_llir_s3.loaded = 1;
#ifdef _WIN32
    llir_s3_lib_t lib = LoadLibraryA("winsqlite3.dll");
    if (!lib) lib = LoadLibraryA("sqlite3.dll");
#else
    llir_s3_lib_t lib = dlopen("libsqlite3.so.0", RTLD_LAZY);
    if (!lib) lib = dlopen("libsqlite3.so", RTLD_LAZY);
#endif
    if (!lib) {
        g_llir_s3.ok = 0;
        return 0;
    }
    llir_s3_load_sym(lib, "sqlite3_open", &g_llir_s3.open, sizeof(void*));
    llir_s3_load_sym(lib, "sqlite3_close", &g_llir_s3.close, sizeof(void*));
    llir_s3_load_sym(lib, "sqlite3_busy_timeout", &g_llir_s3.busy_timeout, sizeof(void*));
    llir_s3_load_sym(lib, "sqlite3_prepare_v2", &g_llir_s3.prepare_v2, sizeof(void*));
    llir_s3_load_sym(lib, "sqlite3_bind_text", &g_llir_s3.bind_text, sizeof(void*));
    llir_s3_load_sym(lib, "sqlite3_bind_int64", &g_llir_s3.bind_int64, sizeof(void*));
    llir_s3_load_sym(lib, "sqlite3_bind_double", &g_llir_s3.bind_double, sizeof(void*));
    llir_s3_load_sym(lib, "sqlite3_step", &g_llir_s3.step, sizeof(void*));
    llir_s3_load_sym(lib, "sqlite3_finalize", &g_llir_s3.finalize, sizeof(void*));
    llir_s3_load_sym(lib, "sqlite3_column_count", &g_llir_s3.column_count, sizeof(void*));
    llir_s3_load_sym(lib, "sqlite3_column_name", &g_llir_s3.column_name, sizeof(void*));
    llir_s3_load_sym(lib, "sqlite3_column_type", &g_llir_s3.column_type, sizeof(void*));
    llir_s3_load_sym(lib, "sqlite3_column_int64", &g_llir_s3.column_int64, sizeof(void*));
    llir_s3_load_sym(lib, "sqlite3_column_double", &g_llir_s3.column_double, sizeof(void*));
    llir_s3_load_sym(lib, "sqlite3_column_text", &g_llir_s3.column_text, sizeof(void*));
    llir_s3_load_sym(lib, "sqlite3_column_bytes", &g_llir_s3.column_bytes, sizeof(void*));
    llir_s3_load_sym(lib, "sqlite3_changes", &g_llir_s3.changes, sizeof(void*));
    llir_s3_load_sym(lib, "sqlite3_last_insert_rowid", &g_llir_s3.last_insert_rowid, sizeof(void*));
    llir_s3_load_sym(lib, "sqlite3_errmsg", &g_llir_s3.errmsg, sizeof(void*));
    g_llir_s3.ok = (g_llir_s3.open && g_llir_s3.close && g_llir_s3.prepare_v2 &&
                    g_llir_s3.step && g_llir_s3.finalize) ? 1 : 0;
    return g_llir_s3.ok;
}

LLIR_FN const char* llir_sql_exec_params(const char* db_path, const char* query, int nparams, const LlirSqlBind* params) {
    if (!db_path || !query) return "[]";
    if (llir_s3_ensure()) {
        sqlite3* db = NULL;
        if (g_llir_s3.open(db_path, &db) != 0) {
            llir_set_err(db && g_llir_s3.errmsg ? g_llir_s3.errmsg(db) : "sqlite open failed");
            if (db) g_llir_s3.close(db);
            return "[]";
        }
        if (g_llir_s3.busy_timeout) g_llir_s3.busy_timeout(db, 3000);
        sqlite3_stmt* stmt = NULL;
        if (g_llir_s3.prepare_v2(db, query, -1, &stmt, NULL) != 0) {
            llir_set_err(g_llir_s3.errmsg ? g_llir_s3.errmsg(db) : "sqlite prepare failed");
            g_llir_s3.close(db);
            return "[]";
        }
        for (int i = 0; i < nparams && params; i++) {
            const LlirSqlBind* b = &params[i];
            if (b->kind == LLIR_SQL_BIND_INT && g_llir_s3.bind_int64) {
                g_llir_s3.bind_int64(stmt, i + 1, b->i);
            } else if (b->kind == LLIR_SQL_BIND_FLT && g_llir_s3.bind_double) {
                g_llir_s3.bind_double(stmt, i + 1, b->f);
            } else if (g_llir_s3.bind_text) {
                g_llir_s3.bind_text(stmt, i + 1, b->s ? b->s : "", -1, (void(*)(void*))(intptr_t)-1);
            }
        }
        LlirSB sb;
        llir_sb_init(&sb);
        llir_sb_append_n(&sb, "[", 1);
        int ncols = g_llir_s3.column_count(stmt);
        int first_row = 1;
        int rc;
        while ((rc = g_llir_s3.step(stmt)) == 100) { /* SQLITE_ROW == 100 */
            if (!first_row) llir_sb_append_n(&sb, ",", 1);
            first_row = 0;
            llir_sb_append_n(&sb, "{", 1);
            for (int c = 0; c < ncols; c++) {
                if (c > 0) llir_sb_append_n(&sb, ",", 1);
                const char* cname = g_llir_s3.column_name(stmt, c);
                llir_sb_append_json_str(&sb, cname ? cname : "");
                llir_sb_append_n(&sb, ":", 1);
                int ctype = g_llir_s3.column_type(stmt, c);
                char nbuf[64];
                if (ctype == 1) { /* SQLITE_INTEGER */
                    snprintf(nbuf, sizeof(nbuf), "%lld", (long long)g_llir_s3.column_int64(stmt, c));
                    llir_sb_append(&sb, nbuf);
                } else if (ctype == 2) { /* SQLITE_FLOAT */
                    double fv = g_llir_s3.column_double(stmt, c);
                    if (!isfinite(fv)) {
                        llir_sb_append(&sb, "null");
                    } else {
                        snprintf(nbuf, sizeof(nbuf), "%.15g", fv);
                        llir_sb_append(&sb, nbuf);
                    }
                } else if (ctype == 5) { /* SQLITE_NULL */
                    llir_sb_append(&sb, "null");
                } else {
                    const unsigned char* txt = g_llir_s3.column_text(stmt, c);
                    llir_sb_append_json_str(&sb, txt ? (const char*)txt : "");
                }
            }
            llir_sb_append_n(&sb, "}", 1);
        }
        llir_sb_append_n(&sb, "]", 1);
        if (rc != 101 && rc != 100) { /* SQLITE_DONE == 101 */
            llir_set_err(g_llir_s3.errmsg ? g_llir_s3.errmsg(db) : "sqlite step error");
        }
        g_llir_tls_sql_changes = g_llir_s3.changes ? g_llir_s3.changes(db) : 0;
        g_llir_tls_sql_last_id = g_llir_s3.last_insert_rowid ? (int)g_llir_s3.last_insert_rowid(db) : 0;
        g_llir_s3.finalize(stmt);
        g_llir_s3.close(db);
        return llir_sb_finish_scratch(&sb);
    }
    const char* eff_q = llir_sql_format_cli_query(query, nparams, params);
    const char* tool =
#ifdef _WIN32
        "sqlite3.exe";
#else
        "sqlite3";
#endif
    const char* argv[] = { tool, "-json", db_path, eff_q, NULL };
    int code = 0;
    const char* res = llir_exec_argv_status(argv, &code);
    if (code != 0) llir_set_err("sqlite command failed");
    return (res && res[0] != '\0') ? res : "[]";
}

LLIR_FN int llir_sql_stmt_params(const char* db_path, const char* query, int nparams, const LlirSqlBind* params) {
    if (!db_path || !query) return 0;
    if (llir_s3_ensure()) {
        sqlite3* db = NULL;
        if (g_llir_s3.open(db_path, &db) != 0) {
            llir_set_err(db && g_llir_s3.errmsg ? g_llir_s3.errmsg(db) : "sqlite open failed");
            if (db) g_llir_s3.close(db);
            return -1;
        }
        if (g_llir_s3.busy_timeout) g_llir_s3.busy_timeout(db, 3000);
        sqlite3_stmt* stmt = NULL;
        if (g_llir_s3.prepare_v2(db, query, -1, &stmt, NULL) != 0) {
            llir_set_err(g_llir_s3.errmsg ? g_llir_s3.errmsg(db) : "sqlite prepare failed");
            g_llir_s3.close(db);
            return -1;
        }
        for (int i = 0; i < nparams && params; i++) {
            const LlirSqlBind* b = &params[i];
            if (b->kind == LLIR_SQL_BIND_INT && g_llir_s3.bind_int64) {
                g_llir_s3.bind_int64(stmt, i + 1, b->i);
            } else if (b->kind == LLIR_SQL_BIND_FLT && g_llir_s3.bind_double) {
                g_llir_s3.bind_double(stmt, i + 1, b->f);
            } else if (g_llir_s3.bind_text) {
                g_llir_s3.bind_text(stmt, i + 1, b->s ? b->s : "", -1, (void(*)(void*))(intptr_t)-1);
            }
        }
        int rc = g_llir_s3.step(stmt);
        while (rc == 100) {
            rc = g_llir_s3.step(stmt);
        }
        int chg = g_llir_s3.changes ? g_llir_s3.changes(db) : 0;
        g_llir_tls_sql_changes = chg;
        g_llir_tls_sql_last_id = g_llir_s3.last_insert_rowid ? (int)g_llir_s3.last_insert_rowid(db) : 0;
        if (rc != 101) {
            llir_set_err(g_llir_s3.errmsg ? g_llir_s3.errmsg(db) : "sqlite exec failed");
            chg = -1;
        }
        g_llir_s3.finalize(stmt);
        g_llir_s3.close(db);
        return chg;
    }
    const char* eff_q = llir_sql_format_cli_query(query, nparams, params);
    const char* wrapped = llir_str_concat(eff_q, "; SELECT changes() AS c, last_insert_rowid() AS id;");
    const char* tool =
#ifdef _WIN32
        "sqlite3.exe";
#else
        "sqlite3";
#endif
    const char* argv[] = { tool, "-json", db_path, wrapped, NULL };
    int code = 0;
    const char* out = llir_exec_argv_status(argv, &code);
    if (code != 0) {
        llir_set_err("sqlite stmt failed");
        return -1;
    }
    if (out && out[0] == '[') {
        const char* id_s = llir_json_get(out + 1, "id");
        const char* chg_s = llir_json_get(out + 1, "c");
        if (id_s) g_llir_tls_sql_last_id = llir_str_to_int(id_s);
        if (chg_s) g_llir_tls_sql_changes = llir_str_to_int(chg_s);
    }
    return g_llir_tls_sql_changes;
}

LLIR_FN const char* llir_sql_exec(const char* db_path, const char* query) {
    return llir_sql_exec_params(db_path, query, 0, NULL);
}

/* =========================================================================
 * WebSocket Client Engine (RFC 6455 ws:// & wss:// via OpenSSL dlopen)
 * ========================================================================= */

typedef struct LLIR_SSL LLIR_SSL;
typedef struct LLIR_SSL_CTX LLIR_SSL_CTX;
typedef struct LLIR_SSL_METHOD LLIR_SSL_METHOD;

typedef const LLIR_SSL_METHOD* (*llir_tls_method_fn)(void);
typedef LLIR_SSL_CTX* (*llir_ssl_ctx_new_fn)(const LLIR_SSL_METHOD*);
typedef void (*llir_ssl_ctx_free_fn)(LLIR_SSL_CTX*);
typedef int (*llir_ssl_ctx_defverify_fn)(LLIR_SSL_CTX*);
typedef LLIR_SSL* (*llir_ssl_new_fn)(LLIR_SSL_CTX*);
typedef void (*llir_ssl_free_fn)(LLIR_SSL*);
typedef int (*llir_ssl_set_fd_fn)(LLIR_SSL*, int);
typedef long (*llir_ssl_ctrl_fn)(LLIR_SSL*, int, long, void*);
typedef int (*llir_ssl_connect_fn)(LLIR_SSL*);
typedef int (*llir_ssl_accept_fn)(LLIR_SSL*);
typedef int (*llir_ssl_use_cert_fn)(LLIR_SSL_CTX*, const char*);
typedef int (*llir_ssl_use_key_fn)(LLIR_SSL_CTX*, const char*, int);
typedef int (*llir_ssl_check_key_fn)(const LLIR_SSL_CTX*);
typedef void (*llir_ssl_ctx_set_verify_fn)(LLIR_SSL_CTX*, int, void*);
typedef int (*llir_ssl_set1_host_fn)(LLIR_SSL*, const char*);
typedef void* (*llir_ssl_get0_param_fn)(LLIR_SSL*);
typedef int (*llir_x509_set1_ip_asc_fn)(void*, const char*);
typedef int (*llir_ssl_read_fn)(LLIR_SSL*, void*, int);
typedef int (*llir_ssl_write_fn)(LLIR_SSL*, const void*, int);

typedef struct LlirSslApi {
    int loaded;
    int ok;
    llir_tls_method_fn client_method;
    llir_tls_method_fn server_method;
    llir_ssl_ctx_new_fn ctx_new;
    llir_ssl_ctx_free_fn ctx_free;
    llir_ssl_ctx_defverify_fn ctx_defverify;
    llir_ssl_ctx_set_verify_fn ctx_set_verify;
    llir_ssl_use_cert_fn ctx_use_chain;
    llir_ssl_use_key_fn ctx_use_key;
    llir_ssl_check_key_fn ctx_check_key;
    llir_ssl_new_fn ssl_new;
    llir_ssl_free_fn ssl_free;
    llir_ssl_set_fd_fn ssl_set_fd;
    llir_ssl_ctrl_fn ssl_ctrl;
    llir_ssl_set1_host_fn ssl_set1_host;
    llir_ssl_get0_param_fn ssl_get0_param;
    llir_x509_set1_ip_asc_fn param_set1_ip_asc;
    llir_ssl_connect_fn ssl_connect;
    llir_ssl_accept_fn ssl_accept;
    llir_ssl_read_fn ssl_read;
    llir_ssl_write_fn ssl_write;
    LLIR_SSL_CTX* shared_ctx;
} LlirSslApi;

LLIR_GLOBAL LlirSslApi g_llir_ssl = {0};

LLIR_FN int llir_ssl_ensure(void) {
    if (g_llir_ssl.loaded) return g_llir_ssl.ok;
    g_llir_ssl.loaded = 1;
#ifdef _WIN32
    llir_s3_lib_t lib = LoadLibraryA("libssl-3-x64.dll");
    if (!lib) lib = LoadLibraryA("libssl-1_1-x64.dll");
#else
    llir_s3_lib_t lib = dlopen("libssl.so.3", RTLD_LAZY);
    if (!lib) lib = dlopen("libssl.so.1.1", RTLD_LAZY);
    if (!lib) lib = dlopen("libssl.so", RTLD_LAZY);
#endif
    if (!lib) return 0;
    llir_s3_load_sym(lib, "TLS_client_method", &g_llir_ssl.client_method, sizeof(void*));
    if (!g_llir_ssl.client_method) llir_s3_load_sym(lib, "SSLv23_client_method", &g_llir_ssl.client_method, sizeof(void*));
    llir_s3_load_sym(lib, "TLS_server_method", &g_llir_ssl.server_method, sizeof(void*));
    if (!g_llir_ssl.server_method) llir_s3_load_sym(lib, "SSLv23_server_method", &g_llir_ssl.server_method, sizeof(void*));
    llir_s3_load_sym(lib, "SSL_CTX_new", &g_llir_ssl.ctx_new, sizeof(void*));
    llir_s3_load_sym(lib, "SSL_CTX_free", &g_llir_ssl.ctx_free, sizeof(void*));
    llir_s3_load_sym(lib, "SSL_CTX_set_default_verify_paths", &g_llir_ssl.ctx_defverify, sizeof(void*));
    llir_s3_load_sym(lib, "SSL_CTX_set_verify", &g_llir_ssl.ctx_set_verify, sizeof(void*));
    llir_s3_load_sym(lib, "SSL_CTX_use_certificate_chain_file", &g_llir_ssl.ctx_use_chain, sizeof(void*));
    llir_s3_load_sym(lib, "SSL_CTX_use_PrivateKey_file", &g_llir_ssl.ctx_use_key, sizeof(void*));
    llir_s3_load_sym(lib, "SSL_CTX_check_private_key", &g_llir_ssl.ctx_check_key, sizeof(void*));
    llir_s3_load_sym(lib, "SSL_new", &g_llir_ssl.ssl_new, sizeof(void*));
    llir_s3_load_sym(lib, "SSL_free", &g_llir_ssl.ssl_free, sizeof(void*));
    llir_s3_load_sym(lib, "SSL_set_fd", &g_llir_ssl.ssl_set_fd, sizeof(void*));
    llir_s3_load_sym(lib, "SSL_ctrl", &g_llir_ssl.ssl_ctrl, sizeof(void*));
    llir_s3_load_sym(lib, "SSL_set1_host", &g_llir_ssl.ssl_set1_host, sizeof(void*));
    llir_s3_load_sym(lib, "SSL_get0_param", &g_llir_ssl.ssl_get0_param, sizeof(void*));
    llir_s3_load_sym(lib, "X509_VERIFY_PARAM_set1_ip_asc", &g_llir_ssl.param_set1_ip_asc, sizeof(void*));
    llir_s3_load_sym(lib, "SSL_connect", &g_llir_ssl.ssl_connect, sizeof(void*));
    llir_s3_load_sym(lib, "SSL_accept", &g_llir_ssl.ssl_accept, sizeof(void*));
    llir_s3_load_sym(lib, "SSL_read", &g_llir_ssl.ssl_read, sizeof(void*));
    llir_s3_load_sym(lib, "SSL_write", &g_llir_ssl.ssl_write, sizeof(void*));
    if (g_llir_ssl.client_method && g_llir_ssl.ctx_new && g_llir_ssl.ssl_new &&
        g_llir_ssl.ssl_set_fd && g_llir_ssl.ssl_connect && g_llir_ssl.ssl_read && g_llir_ssl.ssl_write) {
        g_llir_ssl.shared_ctx = g_llir_ssl.ctx_new(g_llir_ssl.client_method());
        if (g_llir_ssl.shared_ctx) {
            if (g_llir_ssl.ctx_defverify) g_llir_ssl.ctx_defverify(g_llir_ssl.shared_ctx);
            if (g_llir_ssl.ctx_set_verify) g_llir_ssl.ctx_set_verify(g_llir_ssl.shared_ctx, 1 /*SSL_VERIFY_PEER*/, NULL);
            g_llir_ssl.ok = 1;
        }
    }
    return g_llir_ssl.ok;
}

static int llir_tls_srv_read_shim(void* ssl, void* buf, int n) {
    return g_llir_ssl.ssl_read((LLIR_SSL*)ssl, buf, n);
}

static int llir_tls_srv_write_shim(void* ssl, const void* buf, int n) {
    return g_llir_ssl.ssl_write((LLIR_SSL*)ssl, buf, n);
}

static void llir_tls_srv_free_shim(void* ssl) {
    if (g_llir_ssl.ssl_free) g_llir_ssl.ssl_free((LLIR_SSL*)ssl);
}

LLIR_FN void* llir_tls_srv_bind(const char* cert_path, const char* key_path) {
    if (!cert_path || !key_path || !llir_ssl_ensure() ||
        !g_llir_ssl.server_method || !g_llir_ssl.ctx_use_chain ||
        !g_llir_ssl.ctx_use_key || !g_llir_ssl.ssl_accept) {
        llir_set_err("libssl server support unavailable");
        return NULL;
    }
    LLIR_SSL_CTX* ctx = g_llir_ssl.ctx_new(g_llir_ssl.server_method());
    if (!ctx) { llir_set_err("SSL_CTX_new failed"); return NULL; }
    if (g_llir_ssl.ctx_use_chain(ctx, cert_path) <= 0 ||
        g_llir_ssl.ctx_use_key(ctx, key_path, 1 /*SSL_FILETYPE_PEM*/) <= 0 ||
        (g_llir_ssl.ctx_check_key && g_llir_ssl.ctx_check_key(ctx) <= 0)) {
        llir_set_err("invalid TLS cert or private key");
        if (g_llir_ssl.ctx_free) g_llir_ssl.ctx_free(ctx);
        return NULL;
    }
    return (void*)ctx;
}

LLIR_FN int llir_tls_srv_accept(void* ctx_ptr, int sock) {
    if (!ctx_ptr || sock < 0 || !llir_ssl_ensure()) return 0;
    LLIR_SSL* ssl = g_llir_ssl.ssl_new((LLIR_SSL_CTX*)ctx_ptr);
    if (!ssl) return 0;
    g_llir_ssl.ssl_set_fd(ssl, sock);
    if (g_llir_ssl.ssl_accept(ssl) <= 0) {
        g_llir_ssl.ssl_free(ssl);
        return 0;
    }
    g_llir_tls_sock = sock;
    g_llir_tls_srv_ssl = (void*)ssl;
    g_llir_tls_srv_read = llir_tls_srv_read_shim;
    g_llir_tls_srv_write = llir_tls_srv_write_shim;
    g_llir_tls_srv_free = llir_tls_srv_free_shim;
    return 1;
}

LLIR_FN void llir_tls_srv_ctx_free(void* ctx_ptr) {
    if (ctx_ptr && g_llir_ssl.ctx_free) g_llir_ssl.ctx_free((LLIR_SSL_CTX*)ctx_ptr);
}

#define LLIR_MAX_WS 32
typedef struct LlirWsConn {
    int open;
    int closing;
    int busy;
    int sock;
    LLIR_SSL* ssl;
    unsigned int rng;
} LlirWsConn;

LLIR_GLOBAL LlirWsConn g_llir_ws[LLIR_MAX_WS];
LLIR_GLOBAL atomic_flag g_llir_ws_lock = ATOMIC_FLAG_INIT;

LLIR_FN void llir_csprng_bytes(unsigned char* out, size_t len) {
    if (!out || len == 0) return;
#ifdef _WIN32
    typedef LONG (WINAPI *llir_bcrypt_gen_fn)(void*, unsigned char*, ULONG, ULONG);
    HMODULE bc = LoadLibraryA("bcrypt.dll");
    if (bc) {
        llir_bcrypt_gen_fn gen = NULL;
        llir_s3_load_sym(bc, "BCryptGenRandom", &gen, sizeof(void*));
        if (gen && gen(NULL, out, (ULONG)len, 2u /* BCRYPT_USE_SYSTEM_PREFERRED_RNG */) == 0) {
            return;
        }
    }
#else
    FILE* uf = fopen("/dev/urandom", "rb");
    if (uf) {
        size_t rd = fread(out, 1, len, uf);
        fclose(uf);
        if (rd == len) return;
    }
#endif
    uint64_t seed = (uint64_t)(uintptr_t)out ^ (uint64_t)llir_time_epoch() ^ 0x9E3779B97F4A7C15ULL;
    for (size_t i = 0; i < len; i++) {
        seed = seed * 6364136223846793005ULL + 1442695040888963407ULL;
        out[i] = (unsigned char)((seed >> 24) & 0xFFu);
    }
}

LLIR_FN void llir_sha1_raw(const unsigned char* data, size_t len, unsigned char out[20]) {
    uint32_t h0 = 0x67452301u, h1 = 0xEFCDAB89u, h2 = 0x98BADCFEu, h3 = 0x10325476u, h4 = 0xC3D2E1F0u;
    size_t padded_len = ((len + 9u + 63u) / 64u) * 64u;
    unsigned char* buf = (unsigned char*)calloc(1, padded_len);
    if (!buf) { memset(out, 0, 20); return; }
    if (len > 0) memcpy(buf, data, len);
    buf[len] = 0x80u;
    uint64_t bits = (uint64_t)len * 8ULL;
    for (int i = 0; i < 8; i++) buf[padded_len - 1u - (size_t)i] = (unsigned char)((bits >> (i * 8)) & 0xFFu);
    for (size_t off = 0; off < padded_len; off += 64u) {
        uint32_t w[80];
        for (int i = 0; i < 16; i++) {
            const unsigned char* p = buf + off + (size_t)i * 4u;
            w[i] = ((uint32_t)p[0] << 24) | ((uint32_t)p[1] << 16) | ((uint32_t)p[2] << 8) | (uint32_t)p[3];
        }
        for (int i = 16; i < 80; i++) {
            uint32_t v = w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16];
            w[i] = (v << 1) | (v >> 31);
        }
        uint32_t a = h0, b = h1, c = h2, d = h3, e = h4;
        for (int i = 0; i < 80; i++) {
            uint32_t f, k;
            if (i < 20) { f = (b & c) | ((~b) & d); k = 0x5A827999u; }
            else if (i < 40) { f = b ^ c ^ d; k = 0x6ED9EBA1u; }
            else if (i < 60) { f = (b & c) | (b & d) | (c & d); k = 0x8F1BBCDCu; }
            else { f = b ^ c ^ d; k = 0xCA62C1D6u; }
            uint32_t tmp = ((a << 5) | (a >> 27)) + f + e + k + w[i];
            e = d; d = c; c = (b << 30) | (b >> 2); b = a; a = tmp;
        }
        h0 += a; h1 += b; h2 += c; h3 += d; h4 += e;
    }
    free(buf);
    uint32_t hs[5] = { h0, h1, h2, h3, h4 };
    for (int i = 0; i < 5; i++) {
        out[i * 4 + 0] = (unsigned char)((hs[i] >> 24) & 0xFFu);
        out[i * 4 + 1] = (unsigned char)((hs[i] >> 16) & 0xFFu);
        out[i * 4 + 2] = (unsigned char)((hs[i] >> 8) & 0xFFu);
        out[i * 4 + 3] = (unsigned char)(hs[i] & 0xFFu);
    }
}

LLIR_FN void llir_b64_encode(const unsigned char* in, size_t len, char* out, size_t cap) {
    static const char tbl[] = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    size_t wi = 0;
    for (size_t i = 0; i < len && wi + 5 <= cap; i += 3) {
        uint32_t b0 = in[i];
        uint32_t b1 = (i + 1 < len) ? in[i + 1] : 0;
        uint32_t b2 = (i + 2 < len) ? in[i + 2] : 0;
        uint32_t tri = (b0 << 16) | (b1 << 8) | b2;
        out[wi++] = tbl[(tri >> 18) & 0x3Fu];
        out[wi++] = tbl[(tri >> 12) & 0x3Fu];
        out[wi++] = (i + 1 < len) ? tbl[(tri >> 6) & 0x3Fu] : '=';
        out[wi++] = (i + 2 < len) ? tbl[tri & 0x3Fu] : '=';
    }
    if (wi < cap) out[wi] = '\0';
}

LLIR_FN int llir_ws_io_write(LlirWsConn* c, const unsigned char* buf, size_t len) {
    size_t off = 0;
    while (off < len) {
        int n = c->ssl
            ? g_llir_ssl.ssl_write(c->ssl, buf + off, (int)(len - off))
            : (int)send((
#ifdef _WIN32
                SOCKET
#else
                int
#endif
            )c->sock, (const char*)(buf + off), (int)(len - off), 0);
        if (n <= 0) return -1;
        off += (size_t)n;
    }
    return 0;
}

LLIR_FN int llir_ws_io_read_exact(LlirWsConn* c, unsigned char* buf, size_t len) {
    size_t off = 0;
    while (off < len) {
        int n = c->ssl
            ? g_llir_ssl.ssl_read(c->ssl, buf + off, (int)(len - off))
            : (int)recv((
#ifdef _WIN32
                SOCKET
#else
                int
#endif
            )c->sock, (char*)(buf + off), (int)(len - off), 0);
        if (n <= 0) return -1;
        off += (size_t)n;
    }
    return 0;
}

LLIR_FN void llir_ws_destroy_conn(LlirWsConn* c) {
    if (!c) return;
    if (c->ssl && g_llir_ssl.ssl_free) g_llir_ssl.ssl_free(c->ssl);
    if (c->sock >= 0) llir_sock_close(c->sock);
}

LLIR_FN int llir_ws_acquire(int handle, LlirWsConn* out_c) {
    if (handle < 0 || handle >= LLIR_MAX_WS || !out_c) return 0;
    while (atomic_flag_test_and_set_explicit(&g_llir_ws_lock, memory_order_acquire)) {}
    LlirWsConn* s = &g_llir_ws[handle];
    int ok = (s->open && !s->closing);
    if (ok) {
        s->busy++;
        *out_c = *s;
    }
    atomic_flag_clear_explicit(&g_llir_ws_lock, memory_order_release);
    return ok;
}

LLIR_FN void llir_ws_release(int handle, unsigned int new_rng) {
    if (handle < 0 || handle >= LLIR_MAX_WS) return;
    LlirWsConn to_free = {0};
    int should_free = 0;
    while (atomic_flag_test_and_set_explicit(&g_llir_ws_lock, memory_order_acquire)) {}
    LlirWsConn* s = &g_llir_ws[handle];
    if (s->open) {
        s->rng = new_rng;
        if (s->busy > 0) s->busy--;
        if (s->closing && s->busy == 0) {
            to_free = *s;
            memset(s, 0, sizeof(*s));
            s->sock = -1;
            should_free = 1;
        }
    }
    atomic_flag_clear_explicit(&g_llir_ws_lock, memory_order_release);
    if (should_free) llir_ws_destroy_conn(&to_free);
}

LLIR_FN void llir_ws_close(int handle) {
    if (handle < 0 || handle >= LLIR_MAX_WS) return;
    LlirWsConn to_free = {0};
    int should_free = 0;
    int wake_sock = -1;
    while (atomic_flag_test_and_set_explicit(&g_llir_ws_lock, memory_order_acquire)) {}
    LlirWsConn* s = &g_llir_ws[handle];
    if (s->open) {
        s->closing = 1;
        if (s->busy == 0) {
            to_free = *s;
            memset(s, 0, sizeof(*s));
            s->sock = -1;
            should_free = 1;
        } else {
            wake_sock = s->sock;
        }
    }
    atomic_flag_clear_explicit(&g_llir_ws_lock, memory_order_release);
    if (wake_sock >= 0) {
#ifdef _WIN32
        shutdown((SOCKET)wake_sock, 2);
#else
        shutdown(wake_sock, 2);
#endif
    }
    if (should_free) llir_ws_destroy_conn(&to_free);
}

LLIR_FN int llir_ws_send_frame(LlirWsConn* c, unsigned char opcode, const unsigned char* payload, size_t plen) {
    unsigned char hdr[14];
    size_t hlen = 2;
    hdr[0] = (unsigned char)(0x80u | (opcode & 0x0Fu));
    if (plen <= 125) {
        hdr[1] = (unsigned char)(0x80u | plen);
    } else if (plen <= 65535) {
        hdr[1] = (unsigned char)(0x80u | 126u);
        hdr[2] = (unsigned char)((plen >> 8) & 0xFFu);
        hdr[3] = (unsigned char)(plen & 0xFFu);
        hlen = 4;
    } else {
        hdr[1] = (unsigned char)(0x80u | 127u);
        uint64_t l64 = (uint64_t)plen;
        for (int i = 0; i < 8; i++) hdr[2 + i] = (unsigned char)((l64 >> ((7 - i) * 8)) & 0xFFu);
        hlen = 10;
    }
    unsigned char mask[4] = {0};
    llir_csprng_bytes(mask, 4);
    memcpy(hdr + hlen, mask, 4);
    hlen += 4;
    if (llir_ws_io_write(c, hdr, hlen) != 0) return -1;
    if (plen > 0 && payload) {
        unsigned char* masked = (unsigned char*)malloc(plen);
        if (!masked) return -1;
        for (size_t i = 0; i < plen; i++) masked[i] = (unsigned char)(payload[i] ^ mask[i & 3u]);
        int rc = llir_ws_io_write(c, masked, plen);
        free(masked);
        return rc;
    }
    return 0;
}

LLIR_FN int llir_ws_is_ipv4(const char* s) {
    if (!s || s[0] == '\0') return 0;
    int dots = 0, part = 0, digits = 0;
    for (const char* p = s; *p; p++) {
        if (*p >= '0' && *p <= '9') {
            part = part * 10 + (*p - '0');
            if (part > 255 || ++digits > 3) return 0;
        } else if (*p == '.') {
            if (digits == 0 || ++dots > 3) return 0;
            part = 0; digits = 0;
        } else {
            return 0;
        }
    }
    return (dots == 3 && digits > 0);
}

LLIR_FN int llir_ws_has_hdr_ci(const char* hbuf, const char* name, const char* expected) {
    if (!hbuf || !name || !expected) return 0;
    size_t nlen = strlen(name);
    size_t elen = strlen(expected);
    const char* p = hbuf;
    while (*p) {
        const char* nl = strchr(p, '\n');
        size_t llen = nl ? (size_t)(nl - p) : strlen(p);
        if (llen > 0 && p[llen - 1] == '\r') llen--;
        if (llen > nlen && p[nlen] == ':' && llir_ascii_strncasecmp(p, name, nlen) == 0) {
            size_t vs = nlen + 1;
            while (vs < llen && (p[vs] == ' ' || p[vs] == '\t')) vs++;
            size_t ve = llen;
            while (ve > vs && (p[ve - 1] == ' ' || p[ve - 1] == '\t')) ve--;
            if (ve - vs == elen && llir_ascii_strncasecmp(p + vs, expected, elen) == 0) return 1;
        }
        if (!nl) break;
        p = nl + 1;
    }
    return 0;
}

LLIR_FN int llir_ws_connect(const char* url) {
    LlirUrlParts up;
    if (!llir_parse_url(url, &up)) {
        llir_set_err("invalid WebSocket URL");
        return -1;
    }
    if (!llir_hdr_is_safe(up.host) || !llir_hdr_is_safe(up.path)) {
        llir_set_err("unsafe WebSocket URL");
        return -1;
    }
    if (up.is_tls && !llir_ssl_ensure()) {
        llir_set_err("libssl not available for wss://");
        return -1;
    }
    llir_net_init();
    int block_priv = llir_private_net_blocked();
    struct addrinfo hints = {0}, *res = NULL;
    hints.ai_family = AF_UNSPEC;
    hints.ai_socktype = SOCK_STREAM;
    char port_s[16];
    snprintf(port_s, sizeof(port_s), "%d", up.port);
    if (getaddrinfo(up.host, port_s, &hints, &res) != 0 || !res) {
        llir_set_err("WebSocket DNS resolve failed");
        return -1;
    }
    if (block_priv) {
        for (struct addrinfo* cur = res; cur != NULL; cur = cur->ai_next) {
            if (llir_sockaddr_is_private(cur->ai_addr)) {
                freeaddrinfo(res);
                llir_set_err("private network target blocked");
                return -1;
            }
        }
    }
    int sock = -1;
    for (struct addrinfo* cur = res; cur != NULL; cur = cur->ai_next) {
        if (cur->ai_family != AF_INET && cur->ai_family != AF_INET6) continue;
        sock = (int)socket(cur->ai_family, cur->ai_socktype, cur->ai_protocol);
        if (sock < 0) continue;
        if (connect((
#ifdef _WIN32
            SOCKET
#else
            int
#endif
        )sock, cur->ai_addr, (int)cur->ai_addrlen) == 0) {
            break;
        }
        llir_sock_close(sock);
        sock = -1;
    }
    freeaddrinfo(res);
    if (sock < 0) {
        llir_set_err("WebSocket TCP connect failed");
        return -1;
    }

#ifdef _WIN32
    DWORD wto = 30000;
    setsockopt((SOCKET)sock, SOL_SOCKET, SO_RCVTIMEO, (const char*)&wto, sizeof(wto));
    setsockopt((SOCKET)sock, SOL_SOCKET, SO_SNDTIMEO, (const char*)&wto, sizeof(wto));
#else
    struct timeval wtv;
    wtv.tv_sec = 30;
    wtv.tv_usec = 0;
    setsockopt(sock, SOL_SOCKET, SO_RCVTIMEO, &wtv, sizeof(wtv));
    setsockopt(sock, SOL_SOCKET, SO_SNDTIMEO, &wtv, sizeof(wtv));
#endif

    LLIR_SSL* ssl = NULL;
    if (up.is_tls) {
        ssl = g_llir_ssl.ssl_new(g_llir_ssl.shared_ctx);
        if (!ssl) { llir_sock_close(sock); llir_set_err("SSL_new failed"); return -1; }
        g_llir_ssl.ssl_set_fd(ssl, sock);
        if (g_llir_ssl.ssl_ctrl && !llir_ws_is_ipv4(up.host) && strchr(up.host, ':') == NULL) {
            g_llir_ssl.ssl_ctrl(ssl, 55 /*SNI*/, 0, up.host);
        }
        if (llir_ws_is_ipv4(up.host) || strchr(up.host, ':') != NULL) {
            if (g_llir_ssl.ssl_get0_param && g_llir_ssl.param_set1_ip_asc) {
                void* vp = g_llir_ssl.ssl_get0_param(ssl);
                if (vp) g_llir_ssl.param_set1_ip_asc(vp, up.host);
            }
        } else if (g_llir_ssl.ssl_set1_host) {
            g_llir_ssl.ssl_set1_host(ssl, up.host);
        }
        if (g_llir_ssl.ssl_connect(ssl) <= 0) {
            g_llir_ssl.ssl_free(ssl);
            llir_sock_close(sock);
            llir_set_err("TLS handshake/verification failed");
            return -1;
        }
    }

    unsigned char nonce_raw[16];
    llir_csprng_bytes(nonce_raw, sizeof(nonce_raw));
    char ws_key[64] = {0};
    llir_b64_encode(nonce_raw, sizeof(nonce_raw), ws_key, sizeof(ws_key));

    char key_guid[128];
    snprintf(key_guid, sizeof(key_guid), "%s258EAFA5-E914-47DA-95CA-C5AB0DC85B11", ws_key);
    unsigned char accept_digest[20];
    llir_sha1_raw((const unsigned char*)key_guid, strlen(key_guid), accept_digest);
    char expected_accept[64] = {0};
    llir_b64_encode(accept_digest, sizeof(accept_digest), expected_accept, sizeof(expected_accept));

    LlirWsConn conn = {1, 0, 0, sock, ssl, (unsigned int)llir_time_epoch() ^ (unsigned int)sock};
    char req[2048];
    int rlen = snprintf(
        req, sizeof(req),
        "GET %s HTTP/1.1\r\nHost: %s:%d\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n"
        "Sec-WebSocket-Key: %s\r\nSec-WebSocket-Version: 13\r\n\r\n",
        up.path, up.host, up.port, ws_key
    );
    if (rlen <= 0 || (size_t)rlen >= sizeof(req) ||
        llir_ws_io_write(&conn, (const unsigned char*)req, (size_t)rlen) != 0) {
        if (ssl) g_llir_ssl.ssl_free(ssl);
        llir_sock_close(sock);
        llir_set_err("WebSocket handshake send failed");
        return -1;
    }

    char hbuf[4096];
    size_t hoff = 0;
    int upgraded = 0;
    while (hoff + 1 < sizeof(hbuf)) {
        unsigned char ch = 0;
        if (llir_ws_io_read_exact(&conn, &ch, 1) != 0) break;
        hbuf[hoff++] = (char)ch;
        hbuf[hoff] = '\0';
        if (hoff >= 4 && strcmp(hbuf + hoff - 4, "\r\n\r\n") == 0) {
            int status_101 = (llir_ascii_strncasecmp(hbuf, "HTTP/1.1 101", 12) == 0 ||
                              llir_ascii_strncasecmp(hbuf, "HTTP/1.0 101", 12) == 0);
            int has_upg = llir_ws_has_hdr_ci(hbuf, "Upgrade", "websocket");
            int has_accept = llir_ws_has_hdr_ci(hbuf, "Sec-WebSocket-Accept", expected_accept);
            if (status_101 && has_upg && has_accept) upgraded = 1;
            break;
        }
    }
    if (!upgraded) {
        if (ssl) g_llir_ssl.ssl_free(ssl);
        llir_sock_close(sock);
        llir_set_err("WebSocket server did not upgrade cleanly (101/accept)");
        return -1;
    }

    int slot = -1;
    while (atomic_flag_test_and_set_explicit(&g_llir_ws_lock, memory_order_acquire)) {}
    for (int i = 0; i < LLIR_MAX_WS; i++) {
        if (!g_llir_ws[i].open) {
            g_llir_ws[i] = conn;
            slot = i;
            break;
        }
    }
    atomic_flag_clear_explicit(&g_llir_ws_lock, memory_order_release);
    if (slot < 0) {
        if (ssl) g_llir_ssl.ssl_free(ssl);
        llir_sock_close(sock);
        llir_set_err("WebSocket pool full");
    }
    return slot;
}

LLIR_FN int llir_ws_send(int handle, const char* msg) {
    LlirWsConn c;
    if (!llir_ws_acquire(handle, &c)) return -1;
    const char* s = msg ? msg : "";
    int rc = llir_ws_send_frame(&c, 0x01u, (const unsigned char*)s, strlen(s));
    llir_ws_release(handle, c.rng);
    return rc;
}

LLIR_FN const char* llir_ws_recv(int handle) {
    LlirWsConn c;
    if (!llir_ws_acquire(handle, &c)) return "";
    const char* result = "";
    for (int guard = 0; guard < 16; guard++) {
        unsigned char hdr[2];
        if (llir_ws_io_read_exact(&c, hdr, 2) != 0) {
            llir_set_err("WebSocket read closed");
            break;
        }
        unsigned char op = (unsigned char)(hdr[0] & 0x0Fu);
        int masked = (hdr[1] & 0x80u) != 0;
        uint64_t plen = (uint64_t)(hdr[1] & 0x7Fu);
        if (plen == 126u) {
            unsigned char ext[2];
            if (llir_ws_io_read_exact(&c, ext, 2) != 0) break;
            plen = ((uint64_t)ext[0] << 8) | ext[1];
        } else if (plen == 127u) {
            unsigned char ext[8];
            if (llir_ws_io_read_exact(&c, ext, 8) != 0) break;
            plen = 0;
            for (int i = 0; i < 8; i++) plen = (plen << 8) | ext[i];
        }
        unsigned char mask[4] = {0};
        if (masked && llir_ws_io_read_exact(&c, mask, 4) != 0) break;
        if (plen > 16ULL * 1024ULL * 1024ULL) {
            llir_set_err("WebSocket frame too large");
            break;
        }
        char* buf = (char*)llir_scratch_alloc((size_t)plen + 1);
        if (!buf) break;
        if (plen > 0 && llir_ws_io_read_exact(&c, (unsigned char*)buf, (size_t)plen) != 0) break;
        if (masked) {
            for (size_t i = 0; i < (size_t)plen; i++) buf[i] = (char)((unsigned char)buf[i] ^ mask[i & 3u]);
        }
        buf[plen] = '\0';
        if (op == 0x09u) { /* PING -> reply PONG */
            llir_ws_send_frame(&c, 0x0Au, (const unsigned char*)buf, (size_t)plen);
            continue;
        }
        if (op == 0x08u) { /* CLOSE */
            llir_ws_release(handle, c.rng);
            llir_ws_close(handle);
            return "";
        }
        result = buf;
        break;
    }
    llir_ws_release(handle, c.rng);
    return result;
}

/* =========================================================================
 * GPU Compute Acceleration (OpenCL 1.2 Hardware GPU + CPU Tiled Fallback)
 * ========================================================================= */

typedef int32_t llir_cl_int;
typedef uint32_t llir_cl_uint;
typedef uint64_t llir_cl_ulong;
typedef void* llir_cl_platform;
typedef void* llir_cl_device;
typedef void* llir_cl_context;
typedef void* llir_cl_queue;
typedef void* llir_cl_mem;
typedef void* llir_cl_program;
typedef void* llir_cl_kernel;

typedef llir_cl_int (*llir_clGetPlatformIDs_fn)(llir_cl_uint, llir_cl_platform*, llir_cl_uint*);
typedef llir_cl_int (*llir_clGetPlatformInfo_fn)(llir_cl_platform, llir_cl_uint, size_t, void*, size_t*);
typedef llir_cl_int (*llir_clGetDeviceIDs_fn)(llir_cl_platform, llir_cl_ulong, llir_cl_uint, llir_cl_device*, llir_cl_uint*);
typedef llir_cl_int (*llir_clGetDeviceInfo_fn)(llir_cl_device, llir_cl_uint, size_t, void*, size_t*);
typedef llir_cl_context (*llir_clCreateContext_fn)(const intptr_t*, llir_cl_uint, const llir_cl_device*, void*, void*, llir_cl_int*);
typedef llir_cl_queue (*llir_clCreateCommandQueue_fn)(llir_cl_context, llir_cl_device, llir_cl_ulong, llir_cl_int*);
typedef llir_cl_mem (*llir_clCreateBuffer_fn)(llir_cl_context, llir_cl_ulong, size_t, void*, llir_cl_int*);
typedef llir_cl_program (*llir_clCreateProgramWithSource_fn)(llir_cl_context, llir_cl_uint, const char**, const size_t*, llir_cl_int*);
typedef llir_cl_int (*llir_clBuildProgram_fn)(llir_cl_program, llir_cl_uint, const llir_cl_device*, const char*, void*, void*);
typedef llir_cl_kernel (*llir_clCreateKernel_fn)(llir_cl_program, const char*, llir_cl_int*);
typedef llir_cl_int (*llir_clSetKernelArg_fn)(llir_cl_kernel, llir_cl_uint, size_t, const void*);
typedef llir_cl_int (*llir_clEnqueueNDRangeKernel_fn)(llir_cl_queue, llir_cl_kernel, llir_cl_uint, const size_t*, const size_t*, const size_t*, llir_cl_uint, const void*, void**);
typedef llir_cl_int (*llir_clEnqueueReadBuffer_fn)(llir_cl_queue, llir_cl_mem, llir_cl_uint, size_t, size_t, void*, llir_cl_uint, const void*, void**);
typedef llir_cl_int (*llir_clFinish_fn)(llir_cl_queue);
typedef llir_cl_int (*llir_clReleaseMemObject_fn)(llir_cl_mem);
typedef llir_cl_int (*llir_clReleaseKernel_fn)(llir_cl_kernel);
typedef llir_cl_int (*llir_clReleaseProgram_fn)(llir_cl_program);

typedef struct LlirGpuApi {
    int loaded;
    int ok;
    llir_cl_device dev;
    llir_cl_context ctx;
    llir_cl_queue queue;
    char platform_name[128];
    char device_name[128];
    llir_cl_uint compute_units;
    llir_clGetPlatformIDs_fn get_platforms;
    llir_clGetPlatformInfo_fn get_platform_info;
    llir_clGetDeviceIDs_fn get_devices;
    llir_clGetDeviceInfo_fn get_device_info;
    llir_clCreateContext_fn create_ctx;
    llir_clCreateCommandQueue_fn create_queue;
    llir_clCreateBuffer_fn create_buf;
    llir_clCreateProgramWithSource_fn create_prog;
    llir_clBuildProgram_fn build_prog;
    llir_clCreateKernel_fn create_kernel;
    llir_clSetKernelArg_fn set_arg;
    llir_clEnqueueNDRangeKernel_fn enqueue_nd;
    llir_clEnqueueReadBuffer_fn enqueue_read;
    llir_clFinish_fn finish;
    llir_clReleaseMemObject_fn rel_mem;
    llir_clReleaseKernel_fn rel_kernel;
    llir_clReleaseProgram_fn rel_prog;
} LlirGpuApi;

LLIR_GLOBAL LlirGpuApi g_llir_gpu = {0};

LLIR_FN int llir_gpu_ensure(void) {
    if (g_llir_gpu.loaded) return g_llir_gpu.ok;
    g_llir_gpu.loaded = 1;
#ifdef _WIN32
    llir_s3_lib_t lib = LoadLibraryA("OpenCL.dll");
#else
    llir_s3_lib_t lib = dlopen("libOpenCL.so.1", RTLD_LAZY);
    if (!lib) lib = dlopen("libOpenCL.so", RTLD_LAZY);
#endif
    if (!lib) return 0;
    llir_s3_load_sym(lib, "clGetPlatformIDs", &g_llir_gpu.get_platforms, sizeof(void*));
    llir_s3_load_sym(lib, "clGetPlatformInfo", &g_llir_gpu.get_platform_info, sizeof(void*));
    llir_s3_load_sym(lib, "clGetDeviceIDs", &g_llir_gpu.get_devices, sizeof(void*));
    llir_s3_load_sym(lib, "clGetDeviceInfo", &g_llir_gpu.get_device_info, sizeof(void*));
    llir_s3_load_sym(lib, "clCreateContext", &g_llir_gpu.create_ctx, sizeof(void*));
    llir_s3_load_sym(lib, "clCreateCommandQueue", &g_llir_gpu.create_queue, sizeof(void*));
    llir_s3_load_sym(lib, "clCreateBuffer", &g_llir_gpu.create_buf, sizeof(void*));
    llir_s3_load_sym(lib, "clCreateProgramWithSource", &g_llir_gpu.create_prog, sizeof(void*));
    llir_s3_load_sym(lib, "clBuildProgram", &g_llir_gpu.build_prog, sizeof(void*));
    llir_s3_load_sym(lib, "clCreateKernel", &g_llir_gpu.create_kernel, sizeof(void*));
    llir_s3_load_sym(lib, "clSetKernelArg", &g_llir_gpu.set_arg, sizeof(void*));
    llir_s3_load_sym(lib, "clEnqueueNDRangeKernel", &g_llir_gpu.enqueue_nd, sizeof(void*));
    llir_s3_load_sym(lib, "clEnqueueReadBuffer", &g_llir_gpu.enqueue_read, sizeof(void*));
    llir_s3_load_sym(lib, "clFinish", &g_llir_gpu.finish, sizeof(void*));
    llir_s3_load_sym(lib, "clReleaseMemObject", &g_llir_gpu.rel_mem, sizeof(void*));
    llir_s3_load_sym(lib, "clReleaseKernel", &g_llir_gpu.rel_kernel, sizeof(void*));
    llir_s3_load_sym(lib, "clReleaseProgram", &g_llir_gpu.rel_prog, sizeof(void*));

    if (!g_llir_gpu.get_platforms || !g_llir_gpu.get_devices || !g_llir_gpu.create_ctx ||
        !g_llir_gpu.create_queue || !g_llir_gpu.create_buf || !g_llir_gpu.create_prog ||
        !g_llir_gpu.build_prog || !g_llir_gpu.create_kernel || !g_llir_gpu.set_arg ||
        !g_llir_gpu.enqueue_nd || !g_llir_gpu.enqueue_read || !g_llir_gpu.finish) {
        return 0;
    }

    llir_cl_uint np = 0;
    if (g_llir_gpu.get_platforms(0, NULL, &np) != 0 || np == 0) return 0;
    if (np > 16) np = 16;
    llir_cl_platform plats[16];
    if (g_llir_gpu.get_platforms(np, plats, NULL) != 0) return 0;

    llir_cl_platform chosen_p = NULL;
    llir_cl_device chosen_d = NULL;
    for (llir_cl_uint i = 0; i < np && !chosen_d; i++) {
        llir_cl_uint nd = 0;
        if (g_llir_gpu.get_devices(plats[i], 4ULL /*CL_DEVICE_TYPE_GPU*/, 1, &chosen_d, &nd) == 0 && nd > 0) {
            chosen_p = plats[i];
        }
    }
    if (!chosen_d) {
        for (llir_cl_uint i = 0; i < np && !chosen_d; i++) {
            llir_cl_uint nd = 0;
            if (g_llir_gpu.get_devices(plats[i], 0xFFFFFFFFULL, 1, &chosen_d, &nd) == 0 && nd > 0) {
                chosen_p = plats[i];
            }
        }
    }
    if (!chosen_d) return 0;

    llir_cl_int err = 0;
    g_llir_gpu.ctx = g_llir_gpu.create_ctx(NULL, 1, &chosen_d, NULL, NULL, &err);
    if (!g_llir_gpu.ctx || err != 0) return 0;
    g_llir_gpu.queue = g_llir_gpu.create_queue(g_llir_gpu.ctx, chosen_d, 0, &err);
    if (!g_llir_gpu.queue || err != 0) return 0;
    g_llir_gpu.dev = chosen_d;
    snprintf(g_llir_gpu.platform_name, sizeof(g_llir_gpu.platform_name), "OpenCL");
    snprintf(g_llir_gpu.device_name, sizeof(g_llir_gpu.device_name), "GPU");
    if (g_llir_gpu.get_platform_info && chosen_p) {
        g_llir_gpu.get_platform_info(chosen_p, 0x0902u, sizeof(g_llir_gpu.platform_name), g_llir_gpu.platform_name, NULL);
    }
    if (g_llir_gpu.get_device_info) {
        g_llir_gpu.get_device_info(chosen_d, 0x102Bu, sizeof(g_llir_gpu.device_name), g_llir_gpu.device_name, NULL);
        g_llir_gpu.get_device_info(chosen_d, 0x1002u, sizeof(g_llir_gpu.compute_units), &g_llir_gpu.compute_units, NULL);
    }
    g_llir_gpu.ok = 1;
    return 1;
}

LLIR_FN int llir_gpu_available(void) {
    return llir_gpu_ensure();
}

LLIR_FN int llir_vk_device_count(void) {
    static int cached = -1;
    if (cached >= 0) return cached;
    cached = 0;
#ifdef _WIN32
    llir_s3_lib_t lib = LoadLibraryA("vulkan-1.dll");
#else
    llir_s3_lib_t lib = dlopen("libvulkan.so.1", RTLD_LAZY);
#endif
    if (!lib) return 0;
    typedef struct LlirVkInstInfo {
        int sType; const void* pNext; uint32_t flags; const void* pApp;
        uint32_t enabledLayers; const char* const* ppLayers;
        uint32_t enabledExts; const char* const* ppExts;
    } LlirVkInstInfo;
    typedef int (*vkCreate_fn)(const LlirVkInstInfo*, const void*, void**);
    typedef int (*vkEnum_fn)(void*, uint32_t*, void*);
    typedef void (*vkDestroy_fn)(void*, const void*);
    vkCreate_fn vkCreate = NULL;
    vkEnum_fn vkEnum = NULL;
    vkDestroy_fn vkDestroy = NULL;
    llir_s3_load_sym(lib, "vkCreateInstance", &vkCreate, sizeof(void*));
    llir_s3_load_sym(lib, "vkEnumeratePhysicalDevices", &vkEnum, sizeof(void*));
    llir_s3_load_sym(lib, "vkDestroyInstance", &vkDestroy, sizeof(void*));
    if (vkCreate && vkEnum) {
        LlirVkInstInfo ii = {1, NULL, 0, NULL, 0, NULL, 0, NULL};
        void* inst = NULL;
        if (vkCreate(&ii, NULL, &inst) == 0 && inst) {
            uint32_t cnt = 0;
            if (vkEnum(inst, &cnt, NULL) == 0) cached = (int)cnt;
            if (vkDestroy) vkDestroy(inst, NULL);
        }
    }
    return cached;
}

LLIR_FN const char* llir_gpu_info(void) {
    LlirDynMap* dm = llir_dynmap_new();
    if (llir_gpu_ensure()) {
        llir_dynmap_set(dm, "backend", llir_val_str("opencl"));
        llir_dynmap_set(dm, "platform", llir_val_str(g_llir_gpu.platform_name));
        llir_dynmap_set(dm, "device", llir_val_str(g_llir_gpu.device_name));
        llir_dynmap_set(dm, "compute_units", llir_val_int((int64_t)g_llir_gpu.compute_units));
    } else {
        llir_dynmap_set(dm, "backend", llir_val_str("cpu-fallback"));
        llir_dynmap_set(dm, "platform", llir_val_str("native-c11"));
        llir_dynmap_set(dm, "device", llir_val_str("CPU"));
        llir_dynmap_set(dm, "compute_units", llir_val_int(1));
    }
    llir_dynmap_set(dm, "vulkan_devices", llir_val_int((int64_t)llir_vk_device_count()));
    return llir_json_encode_val(llir_val_map(dm));
}

LLIR_FN float* llir_dynvec_to_f32(const LlirDynVec* dv, size_t* out_n) {
    size_t n = dv ? dv->len : 0;
    *out_n = n;
    if (n == 0) return NULL;
    float* buf = (float*)malloc(n * sizeof(float));
    if (!buf) { *out_n = 0; return NULL; }
    for (size_t i = 0; i < n; i++) {
        buf[i] = (float)llir_val_to_flt(dv->items[i]);
    }
    return buf;
}

LLIR_FN LlirDynVec* llir_f32_to_dynvec(const float* buf, size_t n) {
    LlirDynVec* out = llir_dynvec_new();
    for (size_t i = 0; i < n && buf; i++) {
        llir_dynvec_push(out, llir_val_flt((double)buf[i]));
    }
    return out;
}

LLIR_FN int llir_gpu_exec_f32(
    const char* cl_src, const char* fn_name,
    const float* a, size_t na,
    const float* b, size_t nb,
    float* out, size_t nout,
    int is_matmul, llir_cl_uint m, llir_cl_uint k, llir_cl_uint n_cols
) {
    if (!llir_gpu_ensure() || !cl_src || !fn_name || !out || nout == 0) return 0;
    llir_cl_int err = 0;
    size_t slen = strlen(cl_src);
    llir_cl_program prog = g_llir_gpu.create_prog(g_llir_gpu.ctx, 1, &cl_src, &slen, &err);
    if (!prog || err != 0) {
        if (prog && g_llir_gpu.rel_prog) g_llir_gpu.rel_prog(prog);
        return 0;
    }
    if (g_llir_gpu.build_prog(prog, 1, &g_llir_gpu.dev, "", NULL, NULL) != 0) {
        if (g_llir_gpu.rel_prog) g_llir_gpu.rel_prog(prog);
        return 0;
    }
    llir_cl_kernel kern = g_llir_gpu.create_kernel(prog, fn_name, &err);
    if (!kern || err != 0) {
        if (g_llir_gpu.rel_prog) g_llir_gpu.rel_prog(prog);
        return 0;
    }

    llir_cl_mem ma = (a && na > 0) ? g_llir_gpu.create_buf(g_llir_gpu.ctx, 36ULL, na * sizeof(float), (void*)(uintptr_t)a, &err) : NULL;
    llir_cl_mem mb = (b && nb > 0) ? g_llir_gpu.create_buf(g_llir_gpu.ctx, 36ULL, nb * sizeof(float), (void*)(uintptr_t)b, &err) : NULL;
    llir_cl_mem mc = g_llir_gpu.create_buf(g_llir_gpu.ctx, 2ULL, nout * sizeof(float), NULL, &err);
    int ok = 0;
    if (mc && (!a || ma) && (!b || mb)) {
        llir_cl_uint arg = 0;
        if (ma) g_llir_gpu.set_arg(kern, arg++, sizeof(llir_cl_mem), &ma);
        if (mb) g_llir_gpu.set_arg(kern, arg++, sizeof(llir_cl_mem), &mb);
        g_llir_gpu.set_arg(kern, arg++, sizeof(llir_cl_mem), &mc);
        if (is_matmul) {
            g_llir_gpu.set_arg(kern, arg++, sizeof(llir_cl_uint), &m);
            g_llir_gpu.set_arg(kern, arg++, sizeof(llir_cl_uint), &k);
            g_llir_gpu.set_arg(kern, arg++, sizeof(llir_cl_uint), &n_cols);
            size_t gsize[2] = { (size_t)m, (size_t)n_cols };
            if (g_llir_gpu.enqueue_nd(g_llir_gpu.queue, kern, 2, NULL, gsize, NULL, 0, NULL, NULL) == 0) ok = 1;
        } else {
            llir_cl_uint cnt = (llir_cl_uint)nout;
            g_llir_gpu.set_arg(kern, arg++, sizeof(llir_cl_uint), &cnt);
            size_t gsize = nout;
            if (g_llir_gpu.enqueue_nd(g_llir_gpu.queue, kern, 1, NULL, &gsize, NULL, 0, NULL, NULL) == 0) ok = 1;
        }
        if (ok) {
            g_llir_gpu.finish(g_llir_gpu.queue);
            if (g_llir_gpu.enqueue_read(g_llir_gpu.queue, mc, 1u, 0, nout * sizeof(float), out, 0, NULL, NULL) != 0) ok = 0;
        }
    }
    if (ma && g_llir_gpu.rel_mem) g_llir_gpu.rel_mem(ma);
    if (mb && g_llir_gpu.rel_mem) g_llir_gpu.rel_mem(mb);
    if (mc && g_llir_gpu.rel_mem) g_llir_gpu.rel_mem(mc);
    if (g_llir_gpu.rel_kernel) g_llir_gpu.rel_kernel(kern);
    if (g_llir_gpu.rel_prog) g_llir_gpu.rel_prog(prog);
    return ok;
}

LLIR_FN LlirDynVec* llir_gpu_vec_op(const LlirDynVec* a, const LlirDynVec* b, int op) {
    size_t na = 0, nb = 0;
    float* fa = llir_dynvec_to_f32(a, &na);
    float* fb = llir_dynvec_to_f32(b, &nb);
    size_t n = na < nb ? na : nb;
    if (n == 0) { free(fa); free(fb); return llir_dynvec_new(); }
    float* fc = (float*)calloc(n, sizeof(float));
    if (!fc) { free(fa); free(fb); return llir_dynvec_new(); }
    const char* src = (op == 0)
        ? "__kernel void llir_vop(__global const float* a, __global const float* b, __global float* c, uint n) { uint i = get_global_id(0); if (i < n) c[i] = a[i] + b[i]; }"
        : "__kernel void llir_vop(__global const float* a, __global const float* b, __global float* c, uint n) { uint i = get_global_id(0); if (i < n) c[i] = a[i] * b[i]; }";
    if (!llir_gpu_exec_f32(src, "llir_vop", fa, n, fb, n, fc, n, 0, 0, 0, 0)) {
        for (size_t i = 0; i < n; i++) fc[i] = (op == 0) ? (fa[i] + fb[i]) : (fa[i] * fb[i]);
    }
    LlirDynVec* res = llir_f32_to_dynvec(fc, n);
    free(fa); free(fb); free(fc);
    return res;
}



LLIR_FN double llir_gpu_dot(const LlirDynVec* a, const LlirDynVec* b) {
    LlirDynVec* prod = llir_gpu_vec_op(a, b, 1);
    double sum = 0.0;
    if (prod) {
        for (size_t i = 0; i < prod->len; i++) sum += llir_val_to_flt(prod->items[i]);
    }
    return sum;
}

LLIR_FN LlirDynVec* llir_gpu_matmul(const LlirDynVec* a, const LlirDynVec* b, int m, int k, int n) {
    if (m <= 0 || k <= 0 || n <= 0) return llir_dynvec_new();
    size_t um = (size_t)m, uk = (size_t)k, un = (size_t)n;
    if (um > SIZE_MAX / uk || uk > SIZE_MAX / un || um > SIZE_MAX / un) {
        llir_set_err("GPUMatMul dimension overflow");
        return llir_dynvec_new();
    }
    size_t need_a = um * uk;
    size_t need_b = uk * un;
    size_t need_c = um * un;
    if (need_c > SIZE_MAX / sizeof(float)) {
        llir_set_err("GPUMatMul allocation overflow");
        return llir_dynvec_new();
    }
    size_t na = 0, nb = 0;
    float* fa = llir_dynvec_to_f32(a, &na);
    float* fb = llir_dynvec_to_f32(b, &nb);
    if (na < need_a || nb < need_b) {
        free(fa); free(fb);
        llir_set_err("GPUMatMul dimension mismatch");
        return llir_dynvec_new();
    }
    float* fc = (float*)calloc(need_c, sizeof(float));
    if (!fc) { free(fa); free(fb); return llir_dynvec_new(); }
    const char* mm_src =
        "__kernel void llir_mm(__global const float* a, __global const float* b, __global float* c, uint M, uint K, uint N) {"
        "  uint r = get_global_id(0); uint col = get_global_id(1);"
        "  if (r < M && col < N) { float acc = 0.0f; for (uint t = 0; t < K; t++) acc += a[r*K+t]*b[t*N+col]; c[r*N+col] = acc; }"
        "}";
    if (!llir_gpu_exec_f32(mm_src, "llir_mm", fa, need_a, fb, need_b, fc, need_c, 1, (llir_cl_uint)m, (llir_cl_uint)k, (llir_cl_uint)n)) {
        for (int r = 0; r < m; r++) {
            for (int t = 0; t < k; t++) {
                float av = fa[(size_t)r * uk + (size_t)t];
                for (int col = 0; col < n; col++) {
                    fc[(size_t)r * un + (size_t)col] += av * fb[(size_t)t * un + (size_t)col];
                }
            }
        }
    }
    LlirDynVec* res = llir_f32_to_dynvec(fc, need_c);
    free(fa); free(fb); free(fc);
    return res;
}

LLIR_FN LlirDynVec* llir_gpu_kernel(const char* cl_src, const char* fn_name, const LlirDynVec* a, const LlirDynVec* b) {
    size_t na = 0, nb = 0;
    float* fa = llir_dynvec_to_f32(a, &na);
    float* fb = b ? llir_dynvec_to_f32(b, &nb) : NULL;
    size_t n = b ? (na < nb ? na : nb) : na;
    if (n == 0) { free(fa); free(fb); return llir_dynvec_new(); }
    float* fc = (float*)calloc(n, sizeof(float));
    if (!fc) { free(fa); free(fb); return llir_dynvec_new(); }
    if (!llir_gpu_exec_f32(cl_src, fn_name, fa, n, fb, fb ? n : 0, fc, n, 0, 0, 0, 0)) {
        llir_set_err("GPUKernel compile or execution failed");
        free(fa); free(fb); free(fc);
        return llir_dynvec_new();
    }
    LlirDynVec* res = llir_f32_to_dynvec(fc, n);
    free(fa); free(fb); free(fc);
    return res;
}

/* =========================================================================
 * Self-Contained ReDoS-Guarded Regex Engine & RFC-4180 CSV Engine
 * ========================================================================= */

typedef struct LlirRxMatchState {
    const char* text;
    size_t tlen;
    int steps;
    int cap_count;
    size_t cap_start[10];
    size_t cap_end[10];
} LlirRxMatchState;

LLIR_FN int llir_rx_class_match(unsigned char ch, const char* pat, const char* pat_end, const char** next_p) {
    int neg = 0;
    const char* p = pat;
    if (p < pat_end && *p == '^') { neg = 1; p++; }
    int matched = 0;
    int first = 1;
    while (p < pat_end && *p && (*p != ']' || first)) {
        first = 0;
        if (*p == '\\' && p + 1 < pat_end && p[1]) {
            unsigned char esc = (unsigned char)p[1];
            int hit = 0;
            if (esc == 'd') hit = isdigit(ch) != 0;
            else if (esc == 'w') hit = (isalnum(ch) || ch == '_');
            else if (esc == 's') hit = isspace(ch) != 0;
            else hit = (ch == esc);
            if (hit) matched = 1;
            p += 2;
        } else if (p + 2 < pat_end && p[1] == '-' && p[2] && p[2] != ']') {
            unsigned char lo = (unsigned char)p[0];
            unsigned char hi = (unsigned char)p[2];
            if (ch >= lo && ch <= hi) matched = 1;
            p += 3;
        } else {
            if (ch == (unsigned char)*p) matched = 1;
            p++;
        }
    }
    if (p < pat_end && *p == ']') p++;
    if (next_p) *next_p = p;
    return neg ? !matched : matched;
}

LLIR_FN int llir_rx_atom_match(unsigned char ch, const char* atom, size_t alen) {
    if (alen == 1) {
        if (atom[0] == '.') return ch != '\n';
        return ch == (unsigned char)atom[0];
    }
    if (alen >= 2 && atom[0] == '\\') {
        unsigned char e = (unsigned char)atom[1];
        if (e == 'd') return isdigit(ch) != 0;
        if (e == 'D') return isdigit(ch) == 0;
        if (e == 'w') return (isalnum(ch) || ch == '_');
        if (e == 'W') return !(isalnum(ch) || ch == '_');
        if (e == 's') return isspace(ch) != 0;
        if (e == 'S') return isspace(ch) == 0;
        if (e == 'n') return ch == '\n';
        if (e == 'r') return ch == '\r';
        if (e == 't') return ch == '\t';
        return ch == e;
    }
    if (alen >= 2 && atom[0] == '[') {
        const char* dummy = NULL;
        return llir_rx_class_match(ch, atom + 1, atom + alen, &dummy);
    }
    return 0;
}

LLIR_FN const char* llir_rx_find_close_paren(const char* p, const char* pat_end) {
    int depth = 1;
    while (p < pat_end && *p) {
        if (*p == '\\' && p + 1 < pat_end && p[1]) { p += 2; continue; }
        if (*p == '[') {
            p++;
            if (p < pat_end && *p == '^') p++;
            if (p < pat_end && *p == ']') p++;
            while (p < pat_end && *p && *p != ']') {
                if (*p == '\\' && p + 1 < pat_end && p[1]) p += 2;
                else p++;
            }
            if (p < pat_end && *p == ']') p++;
            continue;
        }
        if (*p == '(') depth++;
        else if (*p == ')') { depth--; if (depth == 0) return p; }
        p++;
    }
    return NULL;
}

LLIR_FN const char* llir_rx_next_atom(const char* p, const char* pat_end, const char** atom_end, int* is_group) {
    *is_group = 0;
    if (p >= pat_end) {
        *atom_end = p;
        return p;
    }
    if (*p == '(') {
        const char* cp = llir_rx_find_close_paren(p + 1, pat_end);
        if (cp) {
            *is_group = 1;
            *atom_end = cp + 1;
            return cp + 1;
        }
    }
    if (*p == '[') {
        const char* q = p + 1;
        if (q < pat_end && *q == '^') q++;
        if (q < pat_end && *q == ']') q++;
        while (q < pat_end && *q && *q != ']') {
            if (*q == '\\' && q + 1 < pat_end && q[1]) q += 2;
            else q++;
        }
        if (q < pat_end && *q == ']') q++;
        *atom_end = q;
        return q;
    }
    if (*p == '\\' && p + 1 < pat_end && p[1]) {
        *atom_end = p + 2;
        return p + 2;
    }
    *atom_end = p + 1;
    return p + 1;
}

LLIR_FN int llir_rx_match_branch(LlirRxMatchState* st, const char* pat, const char* pat_end, size_t ti, size_t* out_end, int depth);

LLIR_FN int llir_rx_match_seq(LlirRxMatchState* st, const char* pat, const char* pat_end, size_t ti, size_t* out_end, int depth) {
    if (depth > 96 || ++st->steps > 100000) return 0;
    if (pat >= pat_end) {
        *out_end = ti;
        return 1;
    }
    if (*pat == '$') {
        if (ti != st->tlen) return 0;
        return llir_rx_match_seq(st, pat + 1, pat_end, ti, out_end, depth + 1);
    }
    const char* atom_end = NULL;
    int is_group = 0;
    const char* after = llir_rx_next_atom(pat, pat_end, &atom_end, &is_group);
    char q = (after < pat_end && (*after == '*' || *after == '+' || *after == '?')) ? *after : 0;
    const char* rest = q ? after + 1 : after;

    if (is_group) {
        int gid = (st->cap_count < 9) ? ++st->cap_count : 0;
        const char* inner = pat + 1;
        const char* inner_end = atom_end - 1;
        if (q == '?' || q == '*') {
            size_t g_end = 0;
            if (llir_rx_match_branch(st, inner, inner_end, ti, &g_end, depth + 1)) {
                if (gid > 0) { st->cap_start[gid] = ti; st->cap_end[gid] = g_end; }
                if (q == '*' && g_end > ti) {
                    if (llir_rx_match_seq(st, pat, pat_end, g_end, out_end, depth + 1)) return 1;
                } else {
                    if (llir_rx_match_seq(st, rest, pat_end, g_end, out_end, depth + 1)) return 1;
                }
            }
            if (gid > 0) { st->cap_start[gid] = 0; st->cap_end[gid] = 0; }
            return llir_rx_match_seq(st, rest, pat_end, ti, out_end, depth + 1);
        }
        size_t g_end = 0;
        if (!llir_rx_match_branch(st, inner, inner_end, ti, &g_end, depth + 1)) return 0;
        if (gid > 0) { st->cap_start[gid] = ti; st->cap_end[gid] = g_end; }
        if (q == '+' && g_end > ti) {
            const char* star_rest = rest;
            size_t cur = g_end;
            if (llir_rx_match_seq(st, pat, pat_end, cur, out_end, depth + 1)) return 1;
            return llir_rx_match_seq(st, star_rest, pat_end, cur, out_end, depth + 1);
        }
        return llir_rx_match_seq(st, rest, pat_end, g_end, out_end, depth + 1);
    }

    size_t alen = (size_t)(atom_end - pat);
    if (!q) {
        if (ti < st->tlen && llir_rx_atom_match((unsigned char)st->text[ti], pat, alen)) {
            return llir_rx_match_seq(st, rest, pat_end, ti + 1, out_end, depth + 1);
        }
        return 0;
    }
    if (q == '?') {
        if (ti < st->tlen && llir_rx_atom_match((unsigned char)st->text[ti], pat, alen)) {
            if (llir_rx_match_seq(st, rest, pat_end, ti + 1, out_end, depth + 1)) return 1;
        }
        return llir_rx_match_seq(st, rest, pat_end, ti, out_end, depth + 1);
    }
    size_t min_rep = (q == '+') ? 1 : 0;
    size_t max_ti = ti;
    while (max_ti < st->tlen && llir_rx_atom_match((unsigned char)st->text[max_ti], pat, alen)) {
        max_ti++;
    }
    for (size_t cur = max_ti;; cur--) {
        if (cur - ti >= min_rep) {
            if (llir_rx_match_seq(st, rest, pat_end, cur, out_end, depth + 1)) return 1;
        }
        if (cur == ti) break;
    }
    return 0;
}

LLIR_FN int llir_rx_match_branch(LlirRxMatchState* st, const char* pat, const char* pat_end, size_t ti, size_t* out_end, int depth) {
    const char* bstart = pat;
    const char* p = pat;
    int paren = 0;
    while (p <= pat_end) {
        int at_top_bar = (p == pat_end) || (*p == '|' && paren == 0);
        if (at_top_bar) {
            int save_caps = st->cap_count;
            const char* sub = bstart;
            int anchored_start = 0;
            if (sub < p && *sub == '^') { anchored_start = 1; sub++; }
            if (!anchored_start || ti == 0) {
                if (llir_rx_match_seq(st, sub, p, ti, out_end, depth + 1)) return 1;
            }
            st->cap_count = save_caps;
            bstart = p + 1;
        } else if (*p == '\\' && p + 1 < pat_end) {
            p++;
        } else if (*p == '[') {
            p++;
            if (p < pat_end && *p == '^') p++;
            if (p < pat_end && *p == ']') p++;
            while (p < pat_end && *p != ']') { if (*p == '\\' && p + 1 < pat_end) p++; p++; }
        } else if (*p == '(') {
            paren++;
        } else if (*p == ')' && paren > 0) {
            paren--;
        }
        p++;
    }
    return 0;
}

LLIR_FN int llir_rx_exec(const char* pat, const char* text, size_t start_off, LlirRxMatchState* out_st) {
    if (!pat || !text || !out_st) return 0;
    size_t plen = strlen(pat);
    size_t tlen = strlen(text);
    for (size_t i = start_off; i <= tlen; i++) {
        memset(out_st, 0, sizeof(*out_st));
        out_st->text = text;
        out_st->tlen = tlen;
        size_t mend = 0;
        if (llir_rx_match_branch(out_st, pat, pat + plen, i, &mend, 0)) {
            out_st->cap_start[0] = i;
            out_st->cap_end[0] = mend;
            return 1;
        }
    }
    return 0;
}

LLIR_FN int llir_rx_match(const char* pat, const char* s) {
    LlirRxMatchState st;
    return llir_rx_exec(pat, s, 0, &st);
}

LLIR_FN LlirDynVec* llir_rx_find(const char* pat, const char* s) {
    LlirDynVec* dv = llir_dynvec_new();
    LlirRxMatchState st;
    if (!s || !pat || !llir_rx_exec(pat, s, 0, &st)) return dv;
    for (int i = 0; i <= st.cap_count && i < 10; i++) {
        size_t a = st.cap_start[i], b = st.cap_end[i];
        const char* sub = (b >= a && b <= st.tlen) ? llir_scratch_strndup(s + a, b - a) : "";
        llir_dynvec_push(dv, llir_val_str(sub));
    }
    return dv;
}

LLIR_FN const char* llir_rx_rep(const char* pat, const char* s, const char* repl) {
    if (!s) return "";
    if (!pat || pat[0] == '\0') return s;
    const char* r = repl ? repl : "";
    LlirSB sb;
    llir_sb_init(&sb);
    size_t tlen = strlen(s);
    size_t pos = 0;
    int guard = 0;
    const size_t max_rep_out = 16U * 1024U * 1024U;
    while (pos <= tlen && guard++ < 10000 && sb.len < max_rep_out) {
        LlirRxMatchState st;
        if (!llir_rx_exec(pat, s, pos, &st)) {
            if (pos < tlen) llir_sb_append_n(&sb, s + pos, tlen - pos);
            break;
        }
        size_t ms = st.cap_start[0], me = st.cap_end[0];
        if (ms > pos) llir_sb_append_n(&sb, s + pos, ms - pos);
        for (const char* rp = r; *rp && sb.len < max_rep_out; rp++) {
            if ((*rp == '$' || *rp == '\\') && rp[1] >= '0' && rp[1] <= '9') {
                int gid = rp[1] - '0';
                if (gid <= st.cap_count) {
                    size_t cs = st.cap_start[gid], ce = st.cap_end[gid];
                    if (ce >= cs && ce <= tlen) llir_sb_append_n(&sb, s + cs, ce - cs);
                }
                rp++;
            } else {
                llir_sb_append_n(&sb, rp, 1);
            }
        }
        if (me > pos) {
            pos = me;
        } else {
            if (pos < tlen) llir_sb_append_n(&sb, s + pos, 1);
            pos++;
        }
    }
    return llir_sb_finish_scratch(&sb);
}

LLIR_FN LlirDynVec* llir_csv_decode(const char* s) {
    LlirDynVec* rows = llir_dynvec_new();
    if (!s || s[0] == '\0') return rows;
    LlirDynVec* cur_row = llir_dynvec_new();
    LlirSB cell;
    llir_sb_init(&cell);
    int in_q = 0;
    int has_cell_data = 0;
    for (const char* p = s; ; p++) {
        char c = *p;
        if (in_q) {
            if (c == '"') {
                if (p[1] == '"') { llir_sb_append_n(&cell, "\"", 1); p++; }
                else in_q = 0;
            } else if (c == '\0') {
                llir_dynvec_push(cur_row, llir_val_str(llir_sb_finish_scratch(&cell)));
                llir_dynvec_push(rows, llir_val_vec(cur_row));
                break;
            } else {
                llir_sb_append_n(&cell, &c, 1);
            }
        } else {
            if (c == '"' && !has_cell_data) {
                in_q = 1;
                has_cell_data = 1;
            } else if (c == ',') {
                llir_dynvec_push(cur_row, llir_val_str(llir_sb_finish_scratch(&cell)));
                llir_sb_init(&cell);
                has_cell_data = 0;
            } else if (c == '\r' && p[1] == '\n') {
                llir_dynvec_push(cur_row, llir_val_str(llir_sb_finish_scratch(&cell)));
                llir_dynvec_push(rows, llir_val_vec(cur_row));
                cur_row = llir_dynvec_new();
                llir_sb_init(&cell);
                has_cell_data = 0;
                p++;
                if (p[1] == '\0') { llir_sb_finish_scratch(&cell); break; }
            } else if (c == '\n') {
                llir_dynvec_push(cur_row, llir_val_str(llir_sb_finish_scratch(&cell)));
                llir_dynvec_push(rows, llir_val_vec(cur_row));
                cur_row = llir_dynvec_new();
                llir_sb_init(&cell);
                has_cell_data = 0;
                if (p[1] == '\0') { llir_sb_finish_scratch(&cell); break; }
            } else if (c == '\0') {
                if (has_cell_data || cur_row->len > 0) {
                    llir_dynvec_push(cur_row, llir_val_str(llir_sb_finish_scratch(&cell)));
                    llir_dynvec_push(rows, llir_val_vec(cur_row));
                } else {
                    llir_sb_finish_scratch(&cell);
                }
                break;
            } else {
                has_cell_data = 1;
                llir_sb_append_n(&cell, &c, 1);
            }
        }
    }
    return rows;
}

LLIR_FN const char* llir_csv_encode(const LlirDynVec* rows) {
    LlirSB sb;
    llir_sb_init(&sb);
    if (!rows) return llir_sb_finish_scratch(&sb);
    for (size_t r = 0; r < rows->len; r++) {
        LlirVal rv = rows->items[r];
        if (rv.tag != LLIR_VAL_VEC || !rv.v) continue;
        if (r > 0) llir_sb_append_n(&sb, "\n", 1);
        for (size_t c = 0; c < rv.v->len; c++) {
            if (c > 0) llir_sb_append_n(&sb, ",", 1);
            const char* cell = llir_val_to_str(rv.v->items[c]);
            int needs_q = 0;
            for (const char* p = cell; *p; p++) {
                if (*p == ',' || *p == '"' || *p == '\n' || *p == '\r') { needs_q = 1; break; }
            }
            if (needs_q) {
                llir_sb_append_n(&sb, "\"", 1);
                for (const char* p = cell; *p; p++) {
                    if (*p == '"') llir_sb_append_n(&sb, "\"\"", 2);
                    else llir_sb_append_n(&sb, p, 1);
                }
                llir_sb_append_n(&sb, "\"", 1);
            } else {
                llir_sb_append(&sb, cell);
            }
        }
    }
    return llir_sb_finish_scratch(&sb);
}

/* Native Desktop UI Widget Engine (Win32 controls on Windows, lightweight stub on POSIX) */

typedef void (*LlirUiCallback)(int widget_id);

#define LLIR_UI_LABEL  1
#define LLIR_UI_INPUT  2
#define LLIR_UI_TEXT   3
#define LLIR_UI_BUTTON 4
#define LLIR_UI_CHECK  5
#define LLIR_UI_LIST   6

#ifdef _WIN32
LLIR_GLOBAL HWND g_llir_ui_main = NULL;
LLIR_GLOBAL HFONT g_llir_ui_font = NULL;
LLIR_GLOBAL HWND g_llir_ui_hwnds[256];
LLIR_GLOBAL int g_llir_ui_kinds[256];
LLIR_GLOBAL LlirUiCallback g_llir_ui_cbs[256];
LLIR_GLOBAL int g_llir_ui_count = 0;

static LRESULT CALLBACK llir_ui_wndproc(HWND hwnd, UINT msg, WPARAM wParam, LPARAM lParam) {
    switch (msg) {
        case WM_CTLCOLORSTATIC: {
            HDC hdc = (HDC)wParam;
            SetBkMode(hdc, TRANSPARENT);
            return (LRESULT)GetSysColorBrush(COLOR_BTNFACE);
        }
        case WM_COMMAND: {
            int cid = (int)LOWORD(wParam);
            int code = (int)HIWORD(wParam);
            int idx = cid - 1000;
            if (idx >= 0 && idx < g_llir_ui_count && g_llir_ui_cbs[idx]) {
                int kind = g_llir_ui_kinds[idx];
                if ((kind == LLIR_UI_BUTTON && code == BN_CLICKED) ||
                    (kind == LLIR_UI_CHECK && code == BN_CLICKED) ||
                    (kind == LLIR_UI_LIST && code == LBN_SELCHANGE)) {
                    g_llir_ui_cbs[idx](idx);
                    llir_scratch_reset();
                }
            }
            return 0;
        }
        case WM_CLOSE:
            DestroyWindow(hwnd);
            return 0;
        case WM_DESTROY:
            if (g_llir_ui_font) {
                DeleteObject(g_llir_ui_font);
                g_llir_ui_font = NULL;
            }
            g_llir_ui_main = NULL;
            PostQuitMessage(0);
            return 0;
        default:
            return DefWindowProcA(hwnd, msg, wParam, lParam);
    }
}

LLIR_FN int llir_ui_win_open(const char* title, int width, int height) {
    g_llir_ui_count = 0;
    WNDCLASSA wc = {0};
    wc.lpfnWndProc = llir_ui_wndproc;
    wc.hInstance = GetModuleHandle(NULL);
    wc.lpszClassName = "LLIR_DesktopWin";
    wc.hCursor = LoadCursor(NULL, IDC_ARROW);
    wc.hbrBackground = (HBRUSH)(COLOR_BTNFACE + 1);
    RegisterClassA(&wc);
    RECT r = { 0, 0, width > 0 ? width : 400, height > 0 ? height : 300 };
    AdjustWindowRect(&r, WS_OVERLAPPEDWINDOW, FALSE);
    g_llir_ui_main = CreateWindowExA(
        0, "LLIR_DesktopWin", title ? title : "LLIR",
        WS_OVERLAPPEDWINDOW,
        CW_USEDEFAULT, CW_USEDEFAULT, r.right - r.left, r.bottom - r.top,
        NULL, NULL, wc.hInstance, NULL
    );
    if (!g_llir_ui_main) return -1;
    g_llir_ui_font = (HFONT)GetStockObject(DEFAULT_GUI_FONT);
    return 0;
}

LLIR_FN int llir_ui_ctrl(int kind, const char* text, int x, int y, int w, int h, LlirUiCallback cb) {
    if (!g_llir_ui_main || g_llir_ui_count >= 256) return -1;
    int idx = g_llir_ui_count++;
    DWORD ex_style = 0;
    DWORD style = WS_CHILD | WS_VISIBLE;
    const char* cls = "STATIC";
    if (kind == LLIR_UI_INPUT) {
        cls = "EDIT";
        ex_style = WS_EX_CLIENTEDGE;
        style |= WS_TABSTOP | ES_AUTOHSCROLL;
    } else if (kind == LLIR_UI_TEXT) {
        cls = "EDIT";
        ex_style = WS_EX_CLIENTEDGE;
        style |= WS_TABSTOP | ES_MULTILINE | ES_AUTOVSCROLL | WS_VSCROLL | ES_WANTRETURN;
    } else if (kind == LLIR_UI_BUTTON) {
        cls = "BUTTON";
        style |= WS_TABSTOP | BS_PUSHBUTTON;
    } else if (kind == LLIR_UI_CHECK) {
        cls = "BUTTON";
        style |= WS_TABSTOP | BS_AUTOCHECKBOX;
    } else if (kind == LLIR_UI_LIST) {
        cls = "LISTBOX";
        ex_style = WS_EX_CLIENTEDGE;
        style |= WS_TABSTOP | WS_VSCROLL | LBS_NOTIFY | LBS_NOINTEGRALHEIGHT;
    }
    HWND hw = CreateWindowExA(
        ex_style, cls, text ? text : "", style,
        x, y, w, h,
        g_llir_ui_main, (HMENU)(INT_PTR)(1000 + idx), GetModuleHandle(NULL), NULL
    );
    if (hw && g_llir_ui_font) {
        SendMessageA(hw, WM_SETFONT, (WPARAM)g_llir_ui_font, TRUE);
    }
    g_llir_ui_hwnds[idx] = hw;
    g_llir_ui_kinds[idx] = kind;
    g_llir_ui_cbs[idx] = cb;
    return idx;
}

LLIR_FN void llir_ui_run(void) {
    if (!g_llir_ui_main) return;
    ShowWindow(g_llir_ui_main, SW_SHOW);
    UpdateWindow(g_llir_ui_main);
    MSG msg;
    while (GetMessageA(&msg, NULL, 0, 0) > 0) {
        if (!IsDialogMessageA(g_llir_ui_main, &msg)) {
            TranslateMessage(&msg);
            DispatchMessageA(&msg);
        }
    }
}

LLIR_FN const char* llir_ui_get_text(int idx) {
    if (idx < 0 || idx >= g_llir_ui_count || !g_llir_ui_hwnds[idx]) return "";
    HWND hw = g_llir_ui_hwnds[idx];
    if (g_llir_ui_kinds[idx] == LLIR_UI_CHECK) {
        return SendMessageA(hw, BM_GETCHECK, 0, 0) == BST_CHECKED ? "1" : "0";
    }
    if (g_llir_ui_kinds[idx] == LLIR_UI_LIST) {
        LRESULT sel = SendMessageA(hw, LB_GETCURSEL, 0, 0);
        if (sel == LB_ERR) return "";
        LRESULT tlen = SendMessageA(hw, LB_GETTEXTLEN, (WPARAM)sel, 0);
        if (tlen <= 0) return "";
        char* buf = (char*)llir_scratch_alloc((size_t)tlen + 1);
        if (!buf) return "";
        SendMessageA(hw, LB_GETTEXT, (WPARAM)sel, (LPARAM)buf);
        buf[tlen] = '\0';
        return buf;
    }
    int len = GetWindowTextLengthA(hw);
    if (len <= 0) return "";
    char* buf = (char*)llir_scratch_alloc((size_t)len + 1);
    if (!buf) return "";
    GetWindowTextA(hw, buf, len + 1);
    return buf;
}

LLIR_FN void llir_ui_set_text(int idx, const char* s) {
    if (idx < 0 || idx >= g_llir_ui_count || !g_llir_ui_hwnds[idx]) return;
    HWND hw = g_llir_ui_hwnds[idx];
    if (g_llir_ui_kinds[idx] == LLIR_UI_CHECK) {
        int on = (s && (s[0] == '1' || s[0] == 't' || s[0] == 'T'));
        SendMessageA(hw, BM_SETCHECK, on ? BST_CHECKED : BST_UNCHECKED, 0);
        return;
    }
    SetWindowTextA(hw, s ? s : "");
}

LLIR_FN void llir_ui_list_add(int idx, const char* s) {
    if (idx < 0 || idx >= g_llir_ui_count || !g_llir_ui_hwnds[idx] || !s) return;
    HWND hw = g_llir_ui_hwnds[idx];
    if (g_llir_ui_kinds[idx] == LLIR_UI_LIST) {
        SendMessageA(hw, LB_ADDSTRING, 0, (LPARAM)s);
    } else if (g_llir_ui_kinds[idx] == LLIR_UI_TEXT) {
        int cur_len = GetWindowTextLengthA(hw);
        SendMessageA(hw, EM_SETSEL, (WPARAM)cur_len, (LPARAM)cur_len);
        const char* line = (cur_len > 0) ? llir_str_concat("\r\n", s) : s;
        SendMessageA(hw, EM_REPLACESEL, FALSE, (LPARAM)line);
    }
}

LLIR_FN void llir_ui_clear(int idx) {
    if (idx < 0 || idx >= g_llir_ui_count || !g_llir_ui_hwnds[idx]) return;
    HWND hw = g_llir_ui_hwnds[idx];
    if (g_llir_ui_kinds[idx] == LLIR_UI_LIST) {
        SendMessageA(hw, LB_RESETCONTENT, 0, 0);
    } else {
        SetWindowTextA(hw, "");
    }
}

LLIR_FN void llir_ui_enable(int idx, int enabled) {
    if (idx < 0 || idx >= g_llir_ui_count || !g_llir_ui_hwnds[idx]) return;
    EnableWindow(g_llir_ui_hwnds[idx], enabled ? TRUE : FALSE);
}

LLIR_FN int llir_ui_checked(int idx) {
    if (idx < 0 || idx >= g_llir_ui_count || !g_llir_ui_hwnds[idx]) return 0;
    if (g_llir_ui_kinds[idx] != LLIR_UI_CHECK) return 0;
    return SendMessageA(g_llir_ui_hwnds[idx], BM_GETCHECK, 0, 0) == BST_CHECKED ? 1 : 0;
}
#elif defined(__linux__)
typedef void* (*llir_nc_initscr_fn)(void);
typedef int (*llir_nc_endwin_fn)(void);
typedef int (*llir_nc_void_int_fn)(void);
typedef int (*llir_nc_keypad_fn)(void*, int);
typedef int (*llir_nc_cursset_fn)(int);
typedef int (*llir_nc_win_fn)(void*);
typedef int (*llir_nc_box_fn)(void*, unsigned long, unsigned long);
typedef int (*llir_nc_attr_fn)(void*, int);
typedef int (*llir_nc_mvaddnstr_fn)(int, int, const char*, int);

typedef struct LlirNcursesApi {
    int loaded;
    int ok;
    llir_nc_initscr_fn initscr;
    llir_nc_endwin_fn endwin;
    llir_nc_void_int_fn cbreak;
    llir_nc_void_int_fn noecho;
    llir_nc_keypad_fn keypad;
    llir_nc_cursset_fn curs_set;
    llir_nc_win_fn werase;
    llir_nc_win_fn wrefresh;
    llir_nc_win_fn wgetch;
    llir_nc_win_fn getmaxx;
    llir_nc_win_fn getmaxy;
    llir_nc_box_fn box;
    llir_nc_attr_fn wattron;
    llir_nc_attr_fn wattroff;
    llir_nc_mvaddnstr_fn mvaddnstr;
} LlirNcursesApi;

LLIR_GLOBAL LlirNcursesApi g_llir_nc = {0};
LLIR_GLOBAL char g_llir_ui_title[256];
LLIR_GLOBAL int g_llir_ui_win_w = 400;
LLIR_GLOBAL int g_llir_ui_win_h = 300;
LLIR_GLOBAL int g_llir_ui_kinds[256];
LLIR_GLOBAL int g_llir_ui_x[256];
LLIR_GLOBAL int g_llir_ui_y[256];
LLIR_GLOBAL int g_llir_ui_w[256];
LLIR_GLOBAL int g_llir_ui_h[256];
LLIR_GLOBAL int g_llir_ui_enabled[256];
LLIR_GLOBAL int g_llir_ui_sel[256];
LLIR_GLOBAL char g_llir_ui_texts[256][1024];
LLIR_GLOBAL LlirUiCallback g_llir_ui_cbs[256];
LLIR_GLOBAL int g_llir_ui_count = 0;

LLIR_FN int llir_nc_ensure(void) {
    if (g_llir_nc.loaded) return g_llir_nc.ok;
    g_llir_nc.loaded = 1;
    void* lib = dlopen("libncursesw.so.6", RTLD_LAZY);
    if (!lib) lib = dlopen("libncurses.so.6", RTLD_LAZY);
    if (!lib) lib = dlopen("libncurses.so.5", RTLD_LAZY);
    if (!lib) return 0;
    llir_s3_load_sym(lib, "initscr", &g_llir_nc.initscr, sizeof(void*));
    llir_s3_load_sym(lib, "endwin", &g_llir_nc.endwin, sizeof(void*));
    llir_s3_load_sym(lib, "cbreak", &g_llir_nc.cbreak, sizeof(void*));
    llir_s3_load_sym(lib, "noecho", &g_llir_nc.noecho, sizeof(void*));
    llir_s3_load_sym(lib, "keypad", &g_llir_nc.keypad, sizeof(void*));
    llir_s3_load_sym(lib, "curs_set", &g_llir_nc.curs_set, sizeof(void*));
    llir_s3_load_sym(lib, "werase", &g_llir_nc.werase, sizeof(void*));
    llir_s3_load_sym(lib, "wrefresh", &g_llir_nc.wrefresh, sizeof(void*));
    llir_s3_load_sym(lib, "wgetch", &g_llir_nc.wgetch, sizeof(void*));
    llir_s3_load_sym(lib, "getmaxx", &g_llir_nc.getmaxx, sizeof(void*));
    llir_s3_load_sym(lib, "getmaxy", &g_llir_nc.getmaxy, sizeof(void*));
    llir_s3_load_sym(lib, "box", &g_llir_nc.box, sizeof(void*));
    llir_s3_load_sym(lib, "wattron", &g_llir_nc.wattron, sizeof(void*));
    llir_s3_load_sym(lib, "wattroff", &g_llir_nc.wattroff, sizeof(void*));
    llir_s3_load_sym(lib, "mvaddnstr", &g_llir_nc.mvaddnstr, sizeof(void*));
    g_llir_nc.ok = (g_llir_nc.initscr && g_llir_nc.endwin && g_llir_nc.werase &&
                    g_llir_nc.wrefresh && g_llir_nc.wgetch && g_llir_nc.mvaddnstr) ? 1 : 0;
    return g_llir_nc.ok;
}

LLIR_FN int llir_tui_focusable(int idx) {
    if (idx < 0 || idx >= g_llir_ui_count || !g_llir_ui_enabled[idx]) return 0;
    int k = g_llir_ui_kinds[idx];
    return (k == LLIR_UI_INPUT || k == LLIR_UI_BUTTON || k == LLIR_UI_CHECK || k == LLIR_UI_LIST);
}

LLIR_FN int llir_tui_list_count(const char* buf) {
    if (!buf || !buf[0]) return 0;
    int n = 1;
    for (const char* p = buf; *p; p++) {
        if (*p == '\n') n++;
    }
    return n;
}

LLIR_FN const char* llir_tui_list_item(const char* buf, int target) {
    if (!buf || !buf[0] || target < 0) return "";
    int cur = 0;
    const char* start = buf;
    for (const char* p = buf; ; p++) {
        if (*p == '\n' || *p == '\0') {
            if (cur == target) {
                size_t len = (size_t)(p - start);
                char* out = (char*)llir_scratch_alloc(len + 1);
                if (!out) return "";
                memcpy(out, start, len);
                out[len] = '\0';
                return out;
            }
            if (*p == '\0') break;
            cur++;
            start = p + 1;
        }
    }
    return "";
}

LLIR_FN int llir_ui_win_open(const char* title, int width, int height) {
    g_llir_ui_count = 0;
    g_llir_ui_win_w = width > 0 ? width : 400;
    g_llir_ui_win_h = height > 0 ? height : 300;
    snprintf(g_llir_ui_title, sizeof(g_llir_ui_title), "%s", title ? title : "LLIR");
    return 0;
}

LLIR_FN int llir_ui_ctrl(int kind, const char* text, int x, int y, int w, int h, LlirUiCallback cb) {
    if (g_llir_ui_count >= 256) return -1;
    int idx = g_llir_ui_count++;
    g_llir_ui_kinds[idx] = kind;
    g_llir_ui_x[idx] = x;
    g_llir_ui_y[idx] = y;
    g_llir_ui_w[idx] = w;
    g_llir_ui_h[idx] = h;
    g_llir_ui_enabled[idx] = 1;
    g_llir_ui_sel[idx] = 0;
    g_llir_ui_cbs[idx] = cb;
    snprintf(g_llir_ui_texts[idx], sizeof(g_llir_ui_texts[idx]), "%s", text ? text : "");
    return idx;
}

LLIR_FN void llir_ui_run(void) {
    if (!isatty(0) || !isatty(1) || !llir_nc_ensure()) {
        printf("[TUI: %s (%d widgets)]\n", g_llir_ui_title, g_llir_ui_count);
        for (int i = 0; i < g_llir_ui_count; i++) {
            printf("  #%d kind=%d text=\"%s\"\n", i, g_llir_ui_kinds[i], g_llir_ui_texts[i]);
        }
        return;
    }
    void* win = g_llir_nc.initscr();
    if (!win) return;
    if (g_llir_nc.cbreak) g_llir_nc.cbreak();
    if (g_llir_nc.noecho) g_llir_nc.noecho();
    if (g_llir_nc.keypad) g_llir_nc.keypad(win, 1);
    if (g_llir_nc.curs_set) g_llir_nc.curs_set(0);

    int focus = -1;
    for (int i = 0; i < g_llir_ui_count; i++) {
        if (llir_tui_focusable(i)) { focus = i; break; }
    }

    const int attr_rev = 0x40000;
    const int attr_dim = 0x100000;
    for (;;) {
        int rows = g_llir_nc.getmaxy ? g_llir_nc.getmaxy(win) : 24;
        int cols = g_llir_nc.getmaxx ? g_llir_nc.getmaxx(win) : 80;
        if (rows < 8) rows = 8;
        if (cols < 20) cols = 20;

        g_llir_nc.werase(win);
        if (g_llir_nc.box) g_llir_nc.box(win, 0, 0);
        if (g_llir_ui_title[0]) {
            char hdr[320];
            snprintf(hdr, sizeof(hdr), " %s [Tab:Next  Enter:Act  Ctrl-Q/Esc:Quit] ", g_llir_ui_title);
            g_llir_nc.mvaddnstr(0, 2, hdr, cols - 4);
        }

        for (int i = 0; i < g_llir_ui_count; i++) {
            int r = 1 + (g_llir_ui_y[i] * (rows - 3)) / g_llir_ui_win_h;
            int c = 2 + (g_llir_ui_x[i] * (cols - 4)) / g_llir_ui_win_w;
            int cw = (g_llir_ui_w[i] * (cols - 4)) / g_llir_ui_win_w;
            if (r < 1) r = 1;
            if (r >= rows - 1) r = rows - 2;
            if (c < 2) c = 2;
            if (c >= cols - 2) c = cols - 3;
            if (cw < 8) cw = 8;
            if (c + cw > cols - 2) cw = cols - 2 - c;

            int k = g_llir_ui_kinds[i];
            int focused = (i == focus);
            int disabled = !g_llir_ui_enabled[i];
            if (focused && g_llir_nc.wattron) g_llir_nc.wattron(win, attr_rev);
            else if (disabled && g_llir_nc.wattron) g_llir_nc.wattron(win, attr_dim);

            char line[1056];
            if (k == LLIR_UI_BUTTON) {
                snprintf(line, sizeof(line), "[ %s ]", g_llir_ui_texts[i]);
                g_llir_nc.mvaddnstr(r, c, line, cw);
            } else if (k == LLIR_UI_INPUT) {
                snprintf(line, sizeof(line), "> %-*.*s", cw > 4 ? cw - 3 : 4, cw > 4 ? cw - 3 : 4, g_llir_ui_texts[i]);
                g_llir_nc.mvaddnstr(r, c, line, cw);
            } else if (k == LLIR_UI_CHECK) {
                int on = (g_llir_ui_texts[i][0] == '1' || g_llir_ui_texts[i][0] == 't' || g_llir_ui_texts[i][0] == 'T');
                snprintf(line, sizeof(line), "[%c] %s", on ? 'X' : ' ', g_llir_ui_texts[i]);
                g_llir_nc.mvaddnstr(r, c, line, cw);
            } else if (k == LLIR_UI_LIST) {
                int total = llir_tui_list_count(g_llir_ui_texts[i]);
                int max_rows = (g_llir_ui_h[i] * (rows - 3)) / g_llir_ui_win_h;
                if (max_rows < 2) max_rows = 2;
                int start = 0;
                if (g_llir_ui_sel[i] >= max_rows) start = g_llir_ui_sel[i] - max_rows + 1;
                if (total == 0) {
                    g_llir_nc.mvaddnstr(r, c, "(empty list)", cw);
                } else {
                    for (int li = 0; li < max_rows && (start + li) < total && (r + li) < rows - 1; li++) {
                        int item_idx = start + li;
                        const char* item = llir_tui_list_item(g_llir_ui_texts[i], item_idx);
                        snprintf(line, sizeof(line), "%c %s", item_idx == g_llir_ui_sel[i] ? '*' : ' ', item);
                        g_llir_nc.mvaddnstr(r + li, c, line, cw);
                    }
                }
            } else if (k == LLIR_UI_TEXT) {
                int total = llir_tui_list_count(g_llir_ui_texts[i]);
                int max_rows = (g_llir_ui_h[i] * (rows - 3)) / g_llir_ui_win_h;
                if (max_rows < 1) max_rows = 1;
                for (int li = 0; li < max_rows && li < total && (r + li) < rows - 1; li++) {
                    g_llir_nc.mvaddnstr(r + li, c, llir_tui_list_item(g_llir_ui_texts[i], li), cw);
                }
            } else {
                g_llir_nc.mvaddnstr(r, c, g_llir_ui_texts[i], cw);
            }

            if (focused && g_llir_nc.wattroff) g_llir_nc.wattroff(win, attr_rev);
            else if (disabled && g_llir_nc.wattroff) g_llir_nc.wattroff(win, attr_dim);
        }

        llir_scratch_reset();
        g_llir_nc.wrefresh(win);

        int ch = g_llir_nc.wgetch(win);
        if (ch == 27 || ch == 17 || ch == -1) break; /* Esc, Ctrl-Q, EOF */
        if (ch == '\t' || ch == 353) {
            int step = (ch == 353) ? -1 : 1;
            for (int tries = 0; tries < g_llir_ui_count; tries++) {
                focus = (focus + step + g_llir_ui_count) % g_llir_ui_count;
                if (llir_tui_focusable(focus)) break;
            }
            continue;
        }
        if (focus < 0 || !llir_tui_focusable(focus)) continue;
        int fk = g_llir_ui_kinds[focus];
        if (fk == LLIR_UI_BUTTON && (ch == '\n' || ch == '\r' || ch == ' ')) {
            if (g_llir_ui_cbs[focus]) {
                g_llir_ui_cbs[focus](focus);
                llir_scratch_reset();
            }
        } else if (fk == LLIR_UI_CHECK && (ch == '\n' || ch == '\r' || ch == ' ')) {
            int on = (g_llir_ui_texts[focus][0] == '1');
            snprintf(g_llir_ui_texts[focus], sizeof(g_llir_ui_texts[focus]), "%s", on ? "0" : "1");
            if (g_llir_ui_cbs[focus]) {
                g_llir_ui_cbs[focus](focus);
                llir_scratch_reset();
            }
        } else if (fk == LLIR_UI_LIST) {
            int total = llir_tui_list_count(g_llir_ui_texts[focus]);
            if (ch == 258 && total > 0 && g_llir_ui_sel[focus] + 1 < total) { /* KEY_DOWN */
                g_llir_ui_sel[focus]++;
                if (g_llir_ui_cbs[focus]) { g_llir_ui_cbs[focus](focus); llir_scratch_reset(); }
            } else if (ch == 259 && g_llir_ui_sel[focus] > 0) { /* KEY_UP */
                g_llir_ui_sel[focus]--;
                if (g_llir_ui_cbs[focus]) { g_llir_ui_cbs[focus](focus); llir_scratch_reset(); }
            }
        } else if (fk == LLIR_UI_INPUT) {
            size_t len = strlen(g_llir_ui_texts[focus]);
            if (ch == 127 || ch == 8 || ch == 263) {
                if (len > 0) g_llir_ui_texts[focus][len - 1] = '\0';
            } else if (ch >= 32 && ch < 127 && len + 2 < sizeof(g_llir_ui_texts[focus])) {
                g_llir_ui_texts[focus][len] = (char)ch;
                g_llir_ui_texts[focus][len + 1] = '\0';
            } else if (ch == '\n' || ch == '\r') {
                for (int tries = 0; tries < g_llir_ui_count; tries++) {
                    focus = (focus + 1) % g_llir_ui_count;
                    if (llir_tui_focusable(focus)) break;
                }
            }
        }
    }
    g_llir_nc.endwin();
}

LLIR_FN const char* llir_ui_get_text(int idx) {
    if (idx < 0 || idx >= g_llir_ui_count) return "";
    if (g_llir_ui_kinds[idx] == LLIR_UI_LIST) {
        return llir_tui_list_item(g_llir_ui_texts[idx], g_llir_ui_sel[idx]);
    }
    return g_llir_ui_texts[idx];
}

LLIR_FN void llir_ui_set_text(int idx, const char* s) {
    if (idx < 0 || idx >= g_llir_ui_count) return;
    snprintf(g_llir_ui_texts[idx], sizeof(g_llir_ui_texts[idx]), "%s", s ? s : "");
}

LLIR_FN void llir_ui_list_add(int idx, const char* s) {
    if (idx < 0 || idx >= g_llir_ui_count || !s) return;
    size_t cur = strlen(g_llir_ui_texts[idx]);
    size_t add = strlen(s);
    if (cur == 0) {
        snprintf(g_llir_ui_texts[idx], sizeof(g_llir_ui_texts[idx]), "%s", s);
    } else if (cur + 1 + add + 1 < sizeof(g_llir_ui_texts[idx])) {
        g_llir_ui_texts[idx][cur] = '\n';
        memcpy(g_llir_ui_texts[idx] + cur + 1, s, add + 1);
    }
}

LLIR_FN void llir_ui_clear(int idx) {
    if (idx < 0 || idx >= g_llir_ui_count) return;
    g_llir_ui_texts[idx][0] = '\0';
    g_llir_ui_sel[idx] = 0;
}

LLIR_FN void llir_ui_enable(int idx, int enabled) {
    if (idx < 0 || idx >= g_llir_ui_count) return;
    g_llir_ui_enabled[idx] = enabled ? 1 : 0;
}

LLIR_FN int llir_ui_checked(int idx) {
    if (idx < 0 || idx >= g_llir_ui_count) return 0;
    return g_llir_ui_texts[idx][0] == '1' ? 1 : 0;
}
#else
LLIR_GLOBAL int g_llir_ui_kinds[256];
LLIR_GLOBAL char g_llir_ui_texts[256][512];
LLIR_GLOBAL LlirUiCallback g_llir_ui_cbs[256];
LLIR_GLOBAL int g_llir_ui_count = 0;

LLIR_FN int llir_ui_win_open(const char* title, int width, int height) {
    g_llir_ui_count = 0;
    printf("[DesktopWin: %s (%dx%d)]\n", title ? title : "", width, height);
    return 0;
}

LLIR_FN int llir_ui_ctrl(int kind, const char* text, int x, int y, int w, int h, LlirUiCallback cb) {
    (void)x; (void)y; (void)w; (void)h;
    if (g_llir_ui_count >= 256) return -1;
    int idx = g_llir_ui_count++;
    g_llir_ui_kinds[idx] = kind;
    g_llir_ui_cbs[idx] = cb;
    snprintf(g_llir_ui_texts[idx], sizeof(g_llir_ui_texts[idx]), "%s", text ? text : "");
    return idx;
}

LLIR_FN void llir_ui_run(void) {}

LLIR_FN const char* llir_ui_get_text(int idx) {
    if (idx < 0 || idx >= g_llir_ui_count) return "";
    return g_llir_ui_texts[idx];
}

LLIR_FN void llir_ui_set_text(int idx, const char* s) {
    if (idx < 0 || idx >= g_llir_ui_count) return;
    snprintf(g_llir_ui_texts[idx], sizeof(g_llir_ui_texts[idx]), "%s", s ? s : "");
}

LLIR_FN void llir_ui_list_add(int idx, const char* s) {
    if (idx < 0 || idx >= g_llir_ui_count || !s) return;
    snprintf(g_llir_ui_texts[idx], sizeof(g_llir_ui_texts[idx]), "%s", s);
}

LLIR_FN void llir_ui_clear(int idx) {
    if (idx < 0 || idx >= g_llir_ui_count) return;
    g_llir_ui_texts[idx][0] = '\0';
}

LLIR_FN void llir_ui_enable(int idx, int enabled) {
    (void)idx; (void)enabled;
}

LLIR_FN int llir_ui_checked(int idx) {
    if (idx < 0 || idx >= g_llir_ui_count) return 0;
    return g_llir_ui_texts[idx][0] == '1' ? 1 : 0;
}
#endif

#define LLIR_MAX_THREADS 256
#ifdef _WIN32
LLIR_GLOBAL HANDLE g_llir_threads[LLIR_MAX_THREADS];
#else
LLIR_GLOBAL pthread_t g_llir_threads[LLIR_MAX_THREADS];
#endif
LLIR_GLOBAL size_t g_llir_thread_count = 0;

typedef void (*LlirThreadFn)(void);
typedef struct LlirThreadCtx {
    LlirThreadFn fn;
} LlirThreadCtx;

#ifdef _WIN32
static DWORD WINAPI llir_win_thread_trampoline(LPVOID p) {
    LlirThreadCtx* ctx = (LlirThreadCtx*)p;
    LlirThreadFn fn = ctx->fn;
    free(ctx);
    fn();
    llir_scratch_thread_cleanup();
    return 0;
}
#else
static void* llir_posix_thread_trampoline(void* p) {
    LlirThreadCtx* ctx = (LlirThreadCtx*)p;
    LlirThreadFn fn = ctx->fn;
    free(ctx);
    fn();
    llir_scratch_thread_cleanup();
    return NULL;
}
#endif

LLIR_FN void llir_thread_spawn(void (*fn)(void)) {
    if (!fn) return;
    LlirThreadCtx* ctx = (LlirThreadCtx*)malloc(sizeof(LlirThreadCtx));
    if (!ctx) return;
    ctx->fn = fn;
#ifdef _WIN32
    HANDLE ht = CreateThread(NULL, 0, llir_win_thread_trampoline, ctx, 0, NULL);
    if (ht != NULL) {
        if (g_llir_thread_count < LLIR_MAX_THREADS) {
            g_llir_threads[g_llir_thread_count++] = ht;
        } else {
            CloseHandle(ht);
        }
    } else {
        free(ctx);
    }
#else
    pthread_t pt;
    if (pthread_create(&pt, NULL, llir_posix_thread_trampoline, ctx) == 0) {
        if (g_llir_thread_count < LLIR_MAX_THREADS) {
            g_llir_threads[g_llir_thread_count++] = pt;
        } else {
            pthread_detach(pt);
        }
    } else {
        free(ctx);
    }
#endif
}

LLIR_FN void llir_wait_threads(void) {
    for (size_t i = 0; i < g_llir_thread_count; i++) {
#ifdef _WIN32
        if (g_llir_threads[i] != NULL) {
            WaitForSingleObject(g_llir_threads[i], INFINITE);
            CloseHandle(g_llir_threads[i]);
            g_llir_threads[i] = NULL;
        }
#else
        pthread_join(g_llir_threads[i], NULL);
#endif
    }
    g_llir_thread_count = 0;
}

LLIR_FN void llir_exit_cleanup(int last_sock, int client_sock) {
    llir_wait_threads();
    llir_sock_close(client_sock);
    llir_sock_close(last_sock);
}

#endif /* LLIR_OS_RUNTIME */

#ifdef __cplusplus
}
#endif

#endif /* LLIR_RUNTIME_STDLIB_H */
