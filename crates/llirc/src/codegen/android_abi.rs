use super::{CodegenError, FnSig, ValType};
use llir_syntax::ast::{Expr, Opcode};

const ABI_TYPES: &str = r#"
#define LLIR_MODULE_ABI_VERSION 2U
#define LLIR_ABI_MIN_COMPAT_VERSION 1U
#define LLIR_ABI_MAX_ARGS 64U
#define LLIR_ABI_MAX_STRING_BYTES 1048576U
#define LLIR_ABI_MAX_BYTES 4194304U
#define LLIR_ABI_MAX_ERROR_BYTES 255U
#define LLIR_ABI_HANDLE_CAP 256U

typedef uint64_t LlirAbiHandle;

enum LlirAbiTag {
    LLIR_ABI_VOID = 0,
    LLIR_ABI_INT = 1,
    LLIR_ABI_FLOAT = 2,
    LLIR_ABI_UTF8 = 3,
    LLIR_ABI_BYTES = 4,
    LLIR_ABI_HANDLE = 5
};

enum LlirAbiFlags {
    LLIR_ABI_VALUE_OWNED = 1U
};

enum LlirAbiStatus {
    LLIR_ABI_OK = 0,
    LLIR_ABI_INVALID = 1,
    LLIR_ABI_ARITY = 2,
    LLIR_ABI_TYPE = 3,
    LLIR_ABI_LIMIT = 4,
    LLIR_ABI_OOM = 5,
    LLIR_ABI_RUNTIME = 6,
    LLIR_ABI_STALE = 7
};

typedef struct LlirAbiValue {
    uint32_t tag;
    uint32_t flags;
    union {
        int32_t integer;
        double floating;
        struct { const uint8_t* data; size_t len; } utf8;
        struct { const uint8_t* data; size_t len; } bytes;
        LlirAbiHandle handle;
    } as;
} LlirAbiValue;

typedef struct LlirAbiError {
    const uint8_t* message;
    size_t message_len;
} LlirAbiError;

#if defined(__cplusplus)
static_assert(sizeof(int) == 4U, "LLIR ABI requires 32-bit int");
static_assert(offsetof(LlirAbiValue, as) == 8U, "LlirAbiValue layout mismatch");
static_assert(sizeof(LlirAbiValue) == (sizeof(void*) == 8U ? 24U : 16U), "LlirAbiValue size mismatch");
static_assert(offsetof(LlirAbiError, message_len) == sizeof(void*), "LlirAbiError layout mismatch");
static_assert(sizeof(LlirAbiError) == 2U * sizeof(void*), "LlirAbiError size mismatch");
#else
_Static_assert(sizeof(int) == 4U, "LLIR ABI requires 32-bit int");
_Static_assert(offsetof(LlirAbiValue, as) == 8U, "LlirAbiValue layout mismatch");
_Static_assert(sizeof(LlirAbiValue) == (sizeof(void*) == 8U ? 24U : 16U), "LlirAbiValue size mismatch");
_Static_assert(offsetof(LlirAbiError, message_len) == sizeof(void*), "LlirAbiError layout mismatch");
_Static_assert(sizeof(LlirAbiError) == 2U * sizeof(void*), "LlirAbiError size mismatch");
#endif

#if defined(_WIN32)
#define LLIR_ABI_EXPORT __declspec(dllexport)
#else
#define LLIR_ABI_EXPORT __attribute__((visibility("default")))
#endif
"#;

const ABI_SUPPORT: &str = r#"
static int32_t llir_abi_error_set(LlirAbiError* error, int32_t status, const char* message) {
    if (!error) return LLIR_ABI_INVALID;
    error->message = NULL;
    error->message_len = 0;
    if (!message || !message[0]) return status;
    size_t len = strlen(message);
    if (len > LLIR_ABI_MAX_ERROR_BYTES) len = LLIR_ABI_MAX_ERROR_BYTES;
    uint8_t* copy = (uint8_t*)malloc(len ? len : 1);
    if (!copy) return LLIR_ABI_OOM;
    if (len) memcpy(copy, message, len);
    error->message = copy;
    error->message_len = len;
    return status;
}

#define LLIR_ABI_POOL_SLOTS 64U
#define LLIR_ABI_POOL_SLOT_BYTES 256U
static uint8_t g_llir_abi_pool[LLIR_ABI_POOL_SLOTS * LLIR_ABI_POOL_SLOT_BYTES];
static atomic_uint_least64_t g_llir_abi_pool_used = 0;

static uint8_t* llir_abi_str_alloc(size_t len) {
    if (len <= LLIR_ABI_POOL_SLOT_BYTES) {
        uint64_t cur = atomic_load_explicit(&g_llir_abi_pool_used, memory_order_relaxed);
        while (cur != UINT64_MAX) {
            uint64_t free_bits = ~cur;
            uint64_t lsb = free_bits & (~free_bits + UINT64_C(1));
            unsigned idx = 0;
            uint64_t tmp = lsb;
            while (tmp > UINT64_C(1)) { tmp >>= 1; idx++; }
            if (atomic_compare_exchange_weak_explicit(
                    &g_llir_abi_pool_used, &cur, cur | lsb,
                    memory_order_acquire, memory_order_relaxed)) {
                return &g_llir_abi_pool[(size_t)idx * LLIR_ABI_POOL_SLOT_BYTES];
            }
        }
    }
    return (uint8_t*)malloc(len ? len : 1U);
}

LLIR_ABI_EXPORT void llir_abi_value_release(LlirAbiValue* value) {
    if (!value) return;
    if ((value->tag == LLIR_ABI_UTF8 || value->tag == LLIR_ABI_BYTES) &&
        (value->flags & LLIR_ABI_VALUE_OWNED) != 0U) {
        const uint8_t* p = (value->tag == LLIR_ABI_BYTES) ? value->as.bytes.data : value->as.utf8.data;
        uintptr_t address = (uintptr_t)p;
        uintptr_t pool_start = (uintptr_t)&g_llir_abi_pool[0];
        uintptr_t pool_end = pool_start + sizeof(g_llir_abi_pool);
        if (address >= pool_start && address < pool_end) {
            size_t offset = (size_t)(address - pool_start);
            size_t idx = offset / LLIR_ABI_POOL_SLOT_BYTES;
            if ((offset % LLIR_ABI_POOL_SLOT_BYTES) != 0U || idx >= LLIR_ABI_POOL_SLOTS) {
                memset(value, 0, sizeof(*value));
                return;
            }
            atomic_fetch_and_explicit(&g_llir_abi_pool_used, ~(UINT64_C(1) << idx), memory_order_release);
        } else {
            free((void*)p);
        }
    }
    memset(value, 0, sizeof(*value));
}

LLIR_ABI_EXPORT void llir_abi_error_release(LlirAbiError* error) {
    if (!error) return;
    free((void*)error->message);
    error->message = NULL;
    error->message_len = 0;
}

/* The high bit closes admission. The low bits count admitted calls. */
#define LLIR_ABI_GATE_OPEN UINT32_C(0x80000000)
#define LLIR_ABI_GATE_COUNT_MASK UINT32_C(0x7FFFFFFF)
static atomic_uint g_llir_abi_gate = LLIR_ABI_GATE_OPEN;

static int llir_abi_enter(void) {
    uint32_t state = atomic_load_explicit(&g_llir_abi_gate, memory_order_acquire);
    for (;;) {
        if ((state & LLIR_ABI_GATE_OPEN) == 0U || (state & LLIR_ABI_GATE_COUNT_MASK) == LLIR_ABI_GATE_COUNT_MASK) return 0;
        if (atomic_compare_exchange_weak_explicit(&g_llir_abi_gate, &state, state + 1U,
                memory_order_acq_rel, memory_order_acquire)) return 1;
    }
}

static void llir_abi_leave(void) {
    atomic_fetch_sub_explicit(&g_llir_abi_gate, 1U, memory_order_release);
}

typedef struct LlirAbiHandleSlot {
    uint8_t occupied;
    uint8_t closing;
    uint8_t retired;
    uint8_t type_tag;
    uint32_t generation;
    uint32_t borrows;
    void* payload;
    void (*dtor)(void*);
} LlirAbiHandleSlot;

static atomic_flag g_llir_abi_handle_lock = ATOMIC_FLAG_INIT;
static LlirAbiHandleSlot g_llir_abi_handles[LLIR_ABI_HANDLE_CAP];
static atomic_uint g_llir_abi_retiring = 0U;

static void llir_abi_handles_lock(void) {
    while (atomic_flag_test_and_set_explicit(&g_llir_abi_handle_lock, memory_order_acquire)) {
    }
}

static void llir_abi_handles_unlock(void) {
    atomic_flag_clear_explicit(&g_llir_abi_handle_lock, memory_order_release);
}

static uint32_t llir_abi_next_gen(uint32_t gen) {
    return (gen == 0xFFFFFFU) ? 0U : (gen + 1U);
}

static LlirAbiHandle llir_abi_handle_pack(uint8_t tag, uint32_t gen, uint32_t slot) {
    return ((uint64_t)tag << 56) | ((uint64_t)(gen & 0xFFFFFFU) << 32) | (uint64_t)slot;
}

static void llir_abi_handle_unpack(LlirAbiHandle h, uint8_t* tag, uint32_t* gen, uint32_t* slot) {
    *tag = (uint8_t)(h >> 56);
    *gen = (uint32_t)((h >> 32) & 0xFFFFFFU);
    *slot = (uint32_t)(h & 0xFFFFFFFFU);
}

LLIR_ABI_EXPORT int32_t llir_abi_bytes_copy(
    const uint8_t* data,
    size_t len,
    LlirAbiValue* out,
    LlirAbiError* error
) {
    if (!out || !error) return LLIR_ABI_INVALID;
    memset(out, 0, sizeof(*out));
    memset(error, 0, sizeof(*error));
    if (!llir_abi_enter()) {
        return llir_abi_error_set(error, LLIR_ABI_RUNTIME, "LLIR ABI module is shut down");
    }
    if (len > LLIR_ABI_MAX_BYTES) {
        int32_t status = llir_abi_error_set(error, LLIR_ABI_LIMIT, "bytes payload exceeds 4 MiB");
        llir_abi_leave();
        return status;
    }
    if (len != 0U && !data) {
        int32_t status = llir_abi_error_set(error, LLIR_ABI_INVALID, "invalid null bytes pointer");
        llir_abi_leave();
        return status;
    }
    uint8_t* copy = llir_abi_str_alloc(len);
    if (!copy) {
        int32_t status = llir_abi_error_set(error, LLIR_ABI_OOM, "ABI bytes allocation failed");
        llir_abi_leave();
        return status;
    }
    if (len) memcpy(copy, data, len);
    out->tag = LLIR_ABI_BYTES;
    out->flags = LLIR_ABI_VALUE_OWNED;
    out->as.bytes.data = copy;
    out->as.bytes.len = len;
    llir_abi_leave();
    return LLIR_ABI_OK;
}

LLIR_ABI_EXPORT int32_t llir_abi_handle_create(
    uint8_t type_tag,
    void* payload,
    void (*dtor)(void*),
    LlirAbiHandle* out_handle,
    LlirAbiError* error
) {
    if (!out_handle || !error) return LLIR_ABI_INVALID;
    *out_handle = 0ULL;
    memset(error, 0, sizeof(*error));
    if (type_tag == 0U) {
        return llir_abi_error_set(error, LLIR_ABI_INVALID, "handle type tag must be nonzero");
    }
    if (!llir_abi_enter()) {
        return llir_abi_error_set(error, LLIR_ABI_RUNTIME, "LLIR ABI module is shut down");
    }
    llir_abi_handles_lock();
    int32_t status = LLIR_ABI_LIMIT;
    for (uint32_t i = 0U; i < LLIR_ABI_HANDLE_CAP; i++) {
        if (!g_llir_abi_handles[i].occupied && !g_llir_abi_handles[i].closing && !g_llir_abi_handles[i].retired && g_llir_abi_handles[i].borrows == 0U) {
            uint32_t gen = g_llir_abi_handles[i].generation;
            if (gen == 0U) gen = 1U;
            g_llir_abi_handles[i].occupied = 1U;
            g_llir_abi_handles[i].closing = 0U;
            g_llir_abi_handles[i].type_tag = type_tag;
            g_llir_abi_handles[i].generation = gen;
            g_llir_abi_handles[i].borrows = 0U;
            g_llir_abi_handles[i].payload = payload;
            g_llir_abi_handles[i].dtor = dtor;
            *out_handle = llir_abi_handle_pack(type_tag, gen, i);
            status = LLIR_ABI_OK;
            break;
        }
    }
    llir_abi_handles_unlock();
    if (status != LLIR_ABI_OK) {
        int32_t error_status = llir_abi_error_set(error, LLIR_ABI_LIMIT, "ABI handle table full");
        llir_abi_leave();
        return error_status;
    }
    llir_abi_leave();
    return LLIR_ABI_OK;
}

LLIR_ABI_EXPORT int32_t llir_abi_handle_resolve(
    LlirAbiHandle handle,
    uint8_t expected_tag,
    void** out_payload,
    LlirAbiError* error
) {
    if (!out_payload || !error) return LLIR_ABI_INVALID;
    *out_payload = NULL;
    memset(error, 0, sizeof(*error));
    if (handle == 0ULL || expected_tag == 0U) {
        return llir_abi_error_set(error, LLIR_ABI_INVALID, "invalid handle");
    }
    uint8_t tag = 0U;
    uint32_t gen = 0U;
    uint32_t slot = 0U;
    llir_abi_handle_unpack(handle, &tag, &gen, &slot);
    if (tag == 0U || gen == 0U || slot >= LLIR_ABI_HANDLE_CAP) {
        return llir_abi_error_set(error, LLIR_ABI_INVALID, "malformed handle");
    }
    if (!llir_abi_enter()) {
        return llir_abi_error_set(error, LLIR_ABI_RUNTIME, "LLIR ABI module is shut down");
    }
    llir_abi_handles_lock();
    LlirAbiHandleSlot* entry = &g_llir_abi_handles[slot];
    int32_t status = LLIR_ABI_OK;
    if (!entry->occupied || entry->generation != gen) {
        status = LLIR_ABI_STALE;
    } else if (entry->type_tag != expected_tag || tag != expected_tag) {
        status = LLIR_ABI_TYPE;
    } else {
        *out_payload = entry->payload;
    }
    llir_abi_handles_unlock();
    if (status == LLIR_ABI_STALE) {
        int32_t error_status = llir_abi_error_set(error, LLIR_ABI_STALE, "stale or closed handle");
        llir_abi_leave();
        return error_status;
    }
    if (status == LLIR_ABI_TYPE) {
        int32_t error_status = llir_abi_error_set(error, LLIR_ABI_TYPE, "handle type mismatch");
        llir_abi_leave();
        return error_status;
    }
    llir_abi_leave();
    return LLIR_ABI_OK;
}

/* Prefer borrow/release when another thread may close the handle concurrently. */
LLIR_ABI_EXPORT int32_t llir_abi_handle_borrow(
    LlirAbiHandle handle,
    uint8_t expected_tag,
    void** out_payload,
    LlirAbiError* error
) {
    if (!out_payload || !error) return LLIR_ABI_INVALID;
    *out_payload = NULL;
    memset(error, 0, sizeof(*error));
    uint8_t tag = 0U;
    uint32_t gen = 0U;
    uint32_t slot = 0U;
    llir_abi_handle_unpack(handle, &tag, &gen, &slot);
    if (handle == 0ULL || tag == 0U || gen == 0U || slot >= LLIR_ABI_HANDLE_CAP || expected_tag == 0U) {
        return llir_abi_error_set(error, LLIR_ABI_INVALID, "invalid handle");
    }
    if (!llir_abi_enter()) return llir_abi_error_set(error, LLIR_ABI_RUNTIME, "LLIR ABI module is shut down");
    llir_abi_handles_lock();
    LlirAbiHandleSlot* entry = &g_llir_abi_handles[slot];
    int32_t status = LLIR_ABI_OK;
    if (!entry->occupied || entry->closing || entry->generation != gen) status = LLIR_ABI_STALE;
    else if (entry->type_tag != expected_tag || tag != expected_tag) status = LLIR_ABI_TYPE;
    else if (entry->borrows == UINT32_MAX) status = LLIR_ABI_LIMIT;
    else { entry->borrows++; *out_payload = entry->payload; }
    llir_abi_handles_unlock();
    if (status == LLIR_ABI_STALE || status == LLIR_ABI_TYPE || status == LLIR_ABI_LIMIT) {
        const char* message = (status == LLIR_ABI_STALE) ? "stale or closing handle" :
            (status == LLIR_ABI_TYPE) ? "handle type mismatch" : "handle borrow limit reached";
        int32_t error_status = llir_abi_error_set(error, status, message);
        llir_abi_leave();
        return error_status;
    }
    llir_abi_leave();
    return LLIR_ABI_OK;
}

LLIR_ABI_EXPORT int32_t llir_abi_handle_release_borrow(
    LlirAbiHandle handle,
    LlirAbiError* error
) {
    if (!error) return LLIR_ABI_INVALID;
    memset(error, 0, sizeof(*error));
    uint8_t tag = 0U;
    uint32_t gen = 0U;
    uint32_t slot = 0U;
    llir_abi_handle_unpack(handle, &tag, &gen, &slot);
    if (handle == 0ULL || tag == 0U || gen == 0U || slot >= LLIR_ABI_HANDLE_CAP) {
        return llir_abi_error_set(error, LLIR_ABI_INVALID, "invalid handle borrow");
    }
    void* payload = NULL;
    void (*dtor)(void*) = NULL;
    int finalized = 0;
    llir_abi_handles_lock();
    LlirAbiHandleSlot* entry = &g_llir_abi_handles[slot];
    if (entry->generation != gen || entry->type_tag != tag || entry->borrows == 0U) {
        llir_abi_handles_unlock();
        return llir_abi_error_set(error, LLIR_ABI_STALE, "stale or released handle borrow");
    }
    if (entry->closing && entry->borrows == 1U) {
        payload = entry->payload;
        dtor = entry->dtor;
        if (dtor) atomic_fetch_add_explicit(&g_llir_abi_retiring, 1U, memory_order_acq_rel);
        entry->borrows = 0U;
        entry->generation = llir_abi_next_gen(entry->generation);
        if (entry->generation == 0U) entry->retired = 1U;
        entry->type_tag = 0U;
        entry->closing = 0U;
        entry->payload = NULL;
        entry->dtor = NULL;
        finalized = 1;
    } else {
        entry->borrows--;
    }
    llir_abi_handles_unlock();
    if (dtor) dtor(payload);
    if (finalized && dtor) atomic_fetch_sub_explicit(&g_llir_abi_retiring, 1U, memory_order_release);
    return LLIR_ABI_OK;
}

LLIR_ABI_EXPORT int32_t llir_abi_handle_close(
    LlirAbiHandle handle,
    uint8_t expected_tag,
    LlirAbiError* error
) {
    if (!error) return LLIR_ABI_INVALID;
    memset(error, 0, sizeof(*error));
    if (handle == 0ULL || expected_tag == 0U) {
        return llir_abi_error_set(error, LLIR_ABI_INVALID, "invalid handle");
    }
    uint8_t tag = 0U;
    uint32_t gen = 0U;
    uint32_t slot = 0U;
    llir_abi_handle_unpack(handle, &tag, &gen, &slot);
    if (tag == 0U || gen == 0U || slot >= LLIR_ABI_HANDLE_CAP) {
        return llir_abi_error_set(error, LLIR_ABI_INVALID, "malformed handle");
    }
    if (!llir_abi_enter()) {
        return llir_abi_error_set(error, LLIR_ABI_RUNTIME, "LLIR ABI module is shut down");
    }
    void* payload = NULL;
    void (*dtor)(void*) = NULL;
    int32_t status = LLIR_ABI_OK;
    llir_abi_handles_lock();
    LlirAbiHandleSlot* entry = &g_llir_abi_handles[slot];
    if (!entry->occupied || entry->generation != gen) {
        status = LLIR_ABI_STALE;
    } else if (entry->type_tag != expected_tag || tag != expected_tag) {
        status = LLIR_ABI_TYPE;
    } else {
        entry->occupied = 0U;
        entry->closing = 1U;
        if (entry->borrows == 0U) {
            payload = entry->payload;
            dtor = entry->dtor;
            if (dtor) atomic_fetch_add_explicit(&g_llir_abi_retiring, 1U, memory_order_acq_rel);
            entry->type_tag = 0U;
            entry->generation = llir_abi_next_gen(entry->generation);
            if (entry->generation == 0U) entry->retired = 1U;
            entry->closing = 0U;
            entry->payload = NULL;
            entry->dtor = NULL;
        }
    }
    llir_abi_handles_unlock();
    if (status == LLIR_ABI_STALE) {
        int32_t error_status = llir_abi_error_set(error, LLIR_ABI_STALE, "stale or already-closed handle");
        llir_abi_leave();
        return error_status;
    }
    if (status == LLIR_ABI_TYPE) {
        int32_t error_status = llir_abi_error_set(error, LLIR_ABI_TYPE, "handle type mismatch");
        llir_abi_leave();
        return error_status;
    }
    if (dtor) {
        dtor(payload);
        if (dtor) atomic_fetch_sub_explicit(&g_llir_abi_retiring, 1U, memory_order_release);
    }
    llir_abi_leave();
    return LLIR_ABI_OK;
}

LLIR_ABI_EXPORT uint32_t llir_abi_handle_active_count(void) {
    uint32_t count = 0U;
    if (!llir_abi_enter()) return 0U;
    llir_abi_handles_lock();
    for (uint32_t i = 0U; i < LLIR_ABI_HANDLE_CAP; i++) {
        if (g_llir_abi_handles[i].occupied) count++;
    }
    llir_abi_handles_unlock();
    llir_abi_leave();
    return count;
}

LLIR_ABI_EXPORT int32_t llir_abi_init(void) {
    atomic_fetch_or_explicit(&g_llir_abi_gate, LLIR_ABI_GATE_OPEN, memory_order_release);
    return LLIR_ABI_OK;
}

LLIR_ABI_EXPORT void llir_abi_shutdown(void) {
    atomic_fetch_and_explicit(&g_llir_abi_gate, LLIR_ABI_GATE_COUNT_MASK, memory_order_acq_rel);
    while ((atomic_load_explicit(&g_llir_abi_gate, memory_order_acquire) & LLIR_ABI_GATE_COUNT_MASK) != 0U) {
        /* Drain admitted calls before tearing down handles and thread state. */
    }
    for (uint32_t i = 0U; i < LLIR_ABI_HANDLE_CAP; i++) {
        void* payload = NULL;
        void (*dtor)(void*) = NULL;
        llir_abi_handles_lock();
        if (g_llir_abi_handles[i].occupied) {
            g_llir_abi_handles[i].occupied = 0U;
            g_llir_abi_handles[i].closing = 1U;
            if (g_llir_abi_handles[i].borrows == 0U) {
                payload = g_llir_abi_handles[i].payload;
                dtor = g_llir_abi_handles[i].dtor;
                if (dtor) atomic_fetch_add_explicit(&g_llir_abi_retiring, 1U, memory_order_acq_rel);
                g_llir_abi_handles[i].type_tag = 0U;
                g_llir_abi_handles[i].generation = llir_abi_next_gen(g_llir_abi_handles[i].generation);
                if (g_llir_abi_handles[i].generation == 0U) g_llir_abi_handles[i].retired = 1U;
                g_llir_abi_handles[i].closing = 0U;
                g_llir_abi_handles[i].payload = NULL;
                g_llir_abi_handles[i].dtor = NULL;
            }
        }
        llir_abi_handles_unlock();
        if (dtor) {
            dtor(payload);
            if (dtor) atomic_fetch_sub_explicit(&g_llir_abi_retiring, 1U, memory_order_release);
        }
    }
    for (;;) {
        int borrows = 0;
        llir_abi_handles_lock();
        for (uint32_t i = 0U; i < LLIR_ABI_HANDLE_CAP; i++) {
            if (g_llir_abi_handles[i].borrows != 0U) { borrows = 1; break; }
        }
        llir_abi_handles_unlock();
        if (!borrows && atomic_load_explicit(&g_llir_abi_retiring, memory_order_acquire) == 0U) break;
    }
    llir_scratch_thread_cleanup();
    llir_set_err(NULL);
}

LLIR_ABI_EXPORT void llir_abi_thread_cleanup(void) {
    llir_scratch_thread_cleanup();
    llir_set_err(NULL);
}

LLIR_ABI_EXPORT uint32_t llir_abi_version(void) {
    return LLIR_MODULE_ABI_VERSION;
}
"#;

pub(super) fn emit_abi_header(exports: &[String]) -> String {
    let mut out = String::from(
        "#ifndef LLIR_GENERATED_MODULE_ABI_H\n#define LLIR_GENERATED_MODULE_ABI_H\n#include <stddef.h>\n#include <stdint.h>\n\n",
    );
    out.push_str(ABI_TYPES);
    out.push_str("\n#ifdef __cplusplus\nextern \"C\" {\n#endif\n\n");
    out.push_str("LLIR_ABI_EXPORT int32_t llir_abi_init(void);\n");
    out.push_str("LLIR_ABI_EXPORT void llir_abi_shutdown(void);\n");
    out.push_str("LLIR_ABI_EXPORT void llir_abi_value_release(LlirAbiValue* value);\n");
    out.push_str("LLIR_ABI_EXPORT void llir_abi_error_release(LlirAbiError* error);\n");
    out.push_str("LLIR_ABI_EXPORT int32_t llir_abi_bytes_copy(const uint8_t* data, size_t len, LlirAbiValue* out, LlirAbiError* error);\n");
    out.push_str("LLIR_ABI_EXPORT int32_t llir_abi_handle_create(uint8_t type_tag, void* payload, void (*dtor)(void*), LlirAbiHandle* out_handle, LlirAbiError* error);\n");
    out.push_str("/* Raw resolve requires caller serialization. Use borrow/release for concurrent access. */\n");
    out.push_str("LLIR_ABI_EXPORT int32_t llir_abi_handle_resolve(LlirAbiHandle handle, uint8_t expected_tag, void** out_payload, LlirAbiError* error);\n");
    out.push_str("LLIR_ABI_EXPORT int32_t llir_abi_handle_borrow(LlirAbiHandle handle, uint8_t expected_tag, void** out_payload, LlirAbiError* error);\n");
    out.push_str("LLIR_ABI_EXPORT int32_t llir_abi_handle_release_borrow(LlirAbiHandle handle, LlirAbiError* error);\n");
    out.push_str("LLIR_ABI_EXPORT int32_t llir_abi_handle_close(LlirAbiHandle handle, uint8_t expected_tag, LlirAbiError* error);\n");
    out.push_str("LLIR_ABI_EXPORT uint32_t llir_abi_handle_active_count(void);\n");
    out.push_str("LLIR_ABI_EXPORT void llir_abi_thread_cleanup(void);\n");
    out.push_str("LLIR_ABI_EXPORT uint32_t llir_abi_version(void);\n");
    for name in exports {
        out.push_str(&format!(
            "LLIR_ABI_EXPORT int32_t llir_abi_{}(const LlirAbiValue* args, size_t argc, LlirAbiValue* out, LlirAbiError* error);\n",
            name
        ));
    }
    out.push_str("\n#ifdef __cplusplus\n}\n#endif\n#endif\n");
    out
}

pub(super) fn emit_abi_support() -> String {
    let mut out = String::from(ABI_TYPES);
    out.push_str(ABI_SUPPORT);
    out
}

pub(super) fn validate_abi_signature(name: &str, sig: &FnSig) -> Result<(), CodegenError> {
    if sig.params.len() > 64 {
        return Err(CodegenError::CompileError(format!(
            "ABI v1 export '{}' exceeds the 64 argument limit",
            name
        )));
    }
    for (param, ty) in &sig.params {
        if !matches!(ty, ValType::Int | ValType::Flt | ValType::Str) {
            return Err(CodegenError::CompileError(format!(
                "ABI v1 export '{}' parameter '{}' has unsupported type {:?}",
                name, param, ty
            )));
        }
    }
    if !matches!(
        sig.ret_type,
        ValType::Int | ValType::Flt | ValType::Str | ValType::Void
    ) {
        return Err(CodegenError::CompileError(format!(
            "ABI v1 export '{}' has unsupported return type {:?}",
            name, sig.ret_type
        )));
    }
    Ok(())
}

pub(super) fn validate_abi_body(name: &str, expr: &Expr) -> Result<(), CodegenError> {
    let Expr::List(list) = expr else {
        return Ok(());
    };
    let Some(Expr::Atom(op)) = list.first() else {
        return Err(CodegenError::CompileError(format!(
            "ABI v1 function '{}' contains an invalid expression",
            name
        )));
    };
    let allowed = matches!(
        op,
        Opcode::Set
            | Opcode::Ret
            | Opcode::If
            | Opcode::Do
            | Opcode::While
            | Opcode::For
            | Opcode::Loop
            | Opcode::Break
            | Opcode::Continue
            | Opcode::Call
            | Opcode::Add
            | Opcode::Sub
            | Opcode::Mul
            | Opcode::Div
            | Opcode::Mod
            | Opcode::Eq
            | Opcode::Neq
            | Opcode::Lt
            | Opcode::Lte
            | Opcode::Gt
            | Opcode::Gte
            | Opcode::And
            | Opcode::Or
            | Opcode::Not
            | Opcode::Cat
            | Opcode::Len
            | Opcode::EqS
            | Opcode::Has
            | Opcode::Str
            | Opcode::IntCast
            | Opcode::FltCast
            | Opcode::Round
            | Opcode::SubStr
            | Opcode::Idx
            | Opcode::Starts
            | Opcode::ByteAt
            | Opcode::Chr
            | Opcode::Ends
            | Opcode::Trim
            | Opcode::Lower
            | Opcode::Upper
            | Opcode::Rep
            | Opcode::UrlEnc
    );
    if !allowed {
        return Err(CodegenError::CompileError(format!(
            "ABI v1 function '{}' uses unsupported operation {:?}",
            name, op
        )));
    }
    for child in list.iter().skip(1) {
        validate_abi_body(name, child)?;
    }
    Ok(())
}

pub(super) fn emit_abi_wrapper(name: &str, sig: &FnSig) -> String {
    let mut out = format!(
        "\nLLIR_ABI_EXPORT int32_t llir_abi_{name}(const LlirAbiValue* args, size_t argc, LlirAbiValue* out, LlirAbiError* error) {{\n"
    );
    out.push_str("    if (!out || !error) return LLIR_ABI_INVALID;\n");
    out.push_str("    memset(out, 0, sizeof(*out));\n    memset(error, 0, sizeof(*error));\n");
    out.push_str(
        "    if (!llir_abi_enter()) return llir_abi_error_set(error, LLIR_ABI_RUNTIME, \"LLIR ABI module is shut down\");\n",
    );
    out.push_str(&format!(
        "    if (argc != {}U || (argc != 0U && !args)) {{ int32_t status = llir_abi_error_set(error, LLIR_ABI_ARITY, \"invalid argument count\"); llir_abi_leave(); return status; }}\n",
        sig.params.len()
    ));
    out.push_str(
        "    llir_req_arena_enter();\n    llir_scratch_reset();\n    llir_set_err(NULL);\n",
    );
    out.push_str("    int32_t llir_abi_status = LLIR_ABI_OK;\n");

    for (idx, (param, ty)) in sig.params.iter().enumerate() {
        let arg = format!("llir_abi_arg_{idx}");
        match ty {
            ValType::Int => {
                out.push_str(&format!(
                    "    if (args[{idx}].tag != LLIR_ABI_INT || args[{idx}].flags != 0U) {{ llir_abi_status = llir_abi_error_set(error, LLIR_ABI_TYPE, \"integer argument required\"); goto llir_abi_cleanup; }}\n    int {arg} = (int)args[{idx}].as.integer;\n"
                ));
            }
            ValType::Flt => {
                out.push_str(&format!(
                    "    if (args[{idx}].tag != LLIR_ABI_FLOAT || args[{idx}].flags != 0U) {{ llir_abi_status = llir_abi_error_set(error, LLIR_ABI_TYPE, \"float argument required\"); goto llir_abi_cleanup; }}\n    double {arg} = args[{idx}].as.floating;\n"
                ));
            }
            ValType::Str => {
                out.push_str(&format!(
                    "    if (args[{idx}].tag != LLIR_ABI_UTF8 || args[{idx}].flags != 0U) {{ llir_abi_status = llir_abi_error_set(error, LLIR_ABI_TYPE, \"UTF-8 argument required\"); goto llir_abi_cleanup; }}\n    size_t llir_abi_len_{idx} = args[{idx}].as.utf8.len;\n    const uint8_t* llir_abi_data_{idx} = args[{idx}].as.utf8.data;\n    if (llir_abi_len_{idx} > LLIR_ABI_MAX_STRING_BYTES) {{ llir_abi_status = llir_abi_error_set(error, LLIR_ABI_LIMIT, \"UTF-8 argument exceeds 1 MiB\"); goto llir_abi_cleanup; }}\n    if ((llir_abi_len_{idx} != 0U && !llir_abi_data_{idx}) || (llir_abi_len_{idx} != 0U && !llir_utf8_is_valid_no_nul(llir_abi_data_{idx}, llir_abi_len_{idx}))) {{ llir_abi_status = llir_abi_error_set(error, LLIR_ABI_INVALID, \"invalid UTF-8 argument\"); goto llir_abi_cleanup; }}\n    char llir_abi_stk_{idx}[256];\n    char* {arg} = (llir_abi_len_{idx} < sizeof(llir_abi_stk_{idx})) ? llir_abi_stk_{idx} : (char*)llir_scratch_alloc(llir_abi_len_{idx} + 1U);\n    if (!{arg}) {{ llir_abi_status = llir_abi_error_set(error, LLIR_ABI_OOM, \"ABI string allocation failed\"); goto llir_abi_cleanup; }}\n    if (llir_abi_len_{idx}) memcpy({arg}, llir_abi_data_{idx}, llir_abi_len_{idx});\n    {arg}[llir_abi_len_{idx}] = '\\0';\n"
                ));
            }
            _ => unreachable!("validated ABI parameter type"),
        }
        let _ = param;
    }

    let args = (0..sig.params.len())
        .map(|idx| format!("llir_abi_arg_{idx}"))
        .collect::<Vec<_>>()
        .join(", ");
    match sig.ret_type {
        ValType::Void => {
            out.push_str(&format!("    llir_fn_{name}({args});\n"));
            out.push_str("    out->tag = LLIR_ABI_VOID;\n");
        }
        ValType::Int => {
            out.push_str(&format!(
                "    int llir_abi_result = llir_fn_{name}({args});\n    out->tag = LLIR_ABI_INT;\n    out->as.integer = (int32_t)llir_abi_result;\n"
            ));
        }
        ValType::Flt => {
            out.push_str(&format!(
                "    double llir_abi_result = llir_fn_{name}({args});\n    out->tag = LLIR_ABI_FLOAT;\n    out->as.floating = llir_abi_result;\n"
            ));
        }
        ValType::Str => {
            out.push_str(&format!(
                "    const char* llir_abi_result = llir_fn_{name}({args});\n    if (!llir_abi_result) llir_abi_result = \"\";\n    size_t llir_abi_result_len = strlen(llir_abi_result);\n    if (llir_abi_result_len > LLIR_ABI_MAX_STRING_BYTES) {{ llir_abi_status = llir_abi_error_set(error, LLIR_ABI_LIMIT, \"UTF-8 result exceeds 1 MiB\"); goto llir_abi_cleanup; }}\n    if (!llir_utf8_is_valid((const uint8_t*)llir_abi_result, llir_abi_result_len)) {{ llir_abi_status = llir_abi_error_set(error, LLIR_ABI_INVALID, \"LLIR returned invalid UTF-8\"); goto llir_abi_cleanup; }}\n    uint8_t* llir_abi_copy = llir_abi_str_alloc(llir_abi_result_len);\n    if (!llir_abi_copy) {{ llir_abi_status = llir_abi_error_set(error, LLIR_ABI_OOM, \"ABI result allocation failed\"); goto llir_abi_cleanup; }}\n    if (llir_abi_result_len) memcpy(llir_abi_copy, llir_abi_result, llir_abi_result_len);\n    out->tag = LLIR_ABI_UTF8;\n    out->flags = LLIR_ABI_VALUE_OWNED;\n    out->as.utf8.data = llir_abi_copy;\n    out->as.utf8.len = llir_abi_result_len;\n"
            ));
        }
        _ => unreachable!("validated ABI return type"),
    }
    out.push_str("    if (llir_err_get()[0]) llir_abi_status = llir_abi_error_set(error, LLIR_ABI_RUNTIME, llir_err_get());\n");
    out.push_str("llir_abi_cleanup:\n    if (llir_abi_status != LLIR_ABI_OK) llir_abi_value_release(out);\n    llir_set_err(NULL);\n    llir_req_arena_leave();\n    llir_scratch_reset();\n    llir_abi_leave();\n    return llir_abi_status;\n}\n");
    out
}
