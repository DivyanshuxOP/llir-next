#include "rt_prelude.h"

#ifdef LLIR_OS_RUNTIME

#define LLIR_FFI_SLOT_CAP 128U
#define LLIR_FFI_KIND_LIB 1U
#define LLIR_FFI_KIND_FN 2U

typedef struct LlirFfiSlot {
    uint8_t occupied;
    uint8_t kind;
    uint32_t generation;
    intptr_t ptr;
    uint32_t lib_slot;
    uint32_t lib_gen;
} LlirFfiSlot;

static atomic_flag g_llir_ffi_lock = ATOMIC_FLAG_INIT;
static LlirFfiSlot g_llir_ffi_slots[LLIR_FFI_SLOT_CAP];

static void llir_ffi_lock(void) {
    while (atomic_flag_test_and_set_explicit(&g_llir_ffi_lock, memory_order_acquire)) {
    }
}

static void llir_ffi_unlock(void) {
    atomic_flag_clear_explicit(&g_llir_ffi_lock, memory_order_release);
}

static uint32_t llir_ffi_next_gen(uint32_t gen) {
    uint32_t next = (gen + 1U) & 0xFFFFFFU;
    return next ? next : 1U;
}

static int64_t llir_ffi_pack(uint8_t kind, uint32_t gen, uint32_t slot) {
    uint64_t raw = ((uint64_t)kind << 56) | ((uint64_t)(gen & 0xFFFFFFU) << 32) | (uint64_t)slot;
    return (int64_t)raw;
}

static int llir_ffi_unpack(int64_t raw_i, uint8_t* kind, uint32_t* gen, uint32_t* slot) {
    uint64_t raw = (uint64_t)raw_i;
    if (!raw) return 0;
    *kind = (uint8_t)(raw >> 56);
    *gen = (uint32_t)((raw >> 32) & 0xFFFFFFU);
    *slot = (uint32_t)(raw & 0xFFFFFFFFU);
    return (*kind == LLIR_FFI_KIND_LIB || *kind == LLIR_FFI_KIND_FN) &&
           *gen != 0U && *slot < LLIR_FFI_SLOT_CAP;
}

static LlirVal llir_ffi_alloc_handle(
    LlirValTag tag,
    uint8_t kind,
    intptr_t ptr,
    uint32_t lib_slot,
    uint32_t lib_gen
) {
    int64_t packed = 0;
    llir_ffi_lock();
    for (uint32_t i = 0U; i < LLIR_FFI_SLOT_CAP; i++) {
        if (!g_llir_ffi_slots[i].occupied) {
            uint32_t gen = g_llir_ffi_slots[i].generation;
            if (gen == 0U) gen = 1U;
            g_llir_ffi_slots[i].occupied = 1U;
            g_llir_ffi_slots[i].kind = kind;
            g_llir_ffi_slots[i].generation = gen;
            g_llir_ffi_slots[i].ptr = ptr;
            g_llir_ffi_slots[i].lib_slot = lib_slot;
            g_llir_ffi_slots[i].lib_gen = lib_gen;
            packed = llir_ffi_pack(kind, gen, i);
            break;
        }
    }
    llir_ffi_unlock();
    if (!packed) {
        return llir_result_fail("ffi handle table full");
    }
    LlirVal v = { .tag = tag, .i = packed };
    return llir_result_ok(v);
}

static int llir_ffi_resolve_lib(LlirVal lib, intptr_t* out_ptr, uint32_t* out_slot, uint32_t* out_gen) {
    if (lib.tag != LLIR_VAL_FFI_LIB) return 0;
    uint8_t kind = 0U;
    uint32_t gen = 0U;
    uint32_t slot = 0U;
    if (!llir_ffi_unpack(lib.i, &kind, &gen, &slot) || kind != LLIR_FFI_KIND_LIB) return 0;
    int ok = 0;
    llir_ffi_lock();
    LlirFfiSlot* s = &g_llir_ffi_slots[slot];
    if (s->occupied && s->kind == LLIR_FFI_KIND_LIB && s->generation == gen && s->ptr) {
        *out_ptr = s->ptr;
        if (out_slot) *out_slot = slot;
        if (out_gen) *out_gen = gen;
        ok = 1;
    }
    llir_ffi_unlock();
    return ok;
}

static intptr_t llir_ffi_arg_to_intptr(LlirVal v) {
    switch (v.tag) {
        case LLIR_VAL_INT:
            return (intptr_t)v.i;
        case LLIR_VAL_STR:
            return (intptr_t)(v.s ? v.s : "");
        case LLIR_VAL_NIL:
        default:
            return 0;
    }
}

static int llir_ffi_fn_ptr(LlirVal fn_handle, void* fp_out, size_t fp_size) {
    if (fn_handle.tag != LLIR_VAL_FFI_FN) return 0;
    uint8_t kind = 0U;
    uint32_t gen = 0U;
    uint32_t slot = 0U;
    if (!llir_ffi_unpack(fn_handle.i, &kind, &gen, &slot) || kind != LLIR_FFI_KIND_FN) return 0;
    int ok = 0;
    intptr_t addr = 0;
    llir_ffi_lock();
    LlirFfiSlot* s = &g_llir_ffi_slots[slot];
    if (s->occupied && s->kind == LLIR_FFI_KIND_FN && s->generation == gen && s->ptr &&
        s->lib_slot < LLIR_FFI_SLOT_CAP) {
        LlirFfiSlot* parent = &g_llir_ffi_slots[s->lib_slot];
        if (parent->occupied && parent->kind == LLIR_FFI_KIND_LIB && parent->generation == s->lib_gen) {
            addr = s->ptr;
            ok = 1;
        }
    }
    llir_ffi_unlock();
    if (!ok) return 0;
    memcpy(fp_out, &addr, fp_size);
    return 1;
}

LLIR_FN LlirVal llir_ffi_open(const char* path) {
    if (!path || path[0] == '\0') {
        return llir_result_fail("invalid ffi library path");
    }
#ifdef _WIN32
    DWORD flags = (strchr(path, '\\') || strchr(path, '/')) ? 0 : LOAD_LIBRARY_SEARCH_SYSTEM32;
    HMODULE lib = LoadLibraryExA(path, NULL, flags);
    if (!lib) {
        return llir_result_fail("ffi library open failed");
    }
    LlirVal res = llir_ffi_alloc_handle(LLIR_VAL_FFI_LIB, LLIR_FFI_KIND_LIB, (intptr_t)lib, 0U, 0U);
    if (!res.i) FreeLibrary(lib);
    return res;
#else
    void* lib = dlopen(path, RTLD_NOW | RTLD_LOCAL);
    if (!lib) {
        const char* msg = dlerror();
        return llir_result_fail(msg ? msg : "ffi library open failed");
    }
    LlirVal res = llir_ffi_alloc_handle(LLIR_VAL_FFI_LIB, LLIR_FFI_KIND_LIB, (intptr_t)lib, 0U, 0U);
    if (!res.i) dlclose(lib);
    return res;
#endif
}

LLIR_FN LlirVal llir_ffi_sym(LlirVal lib, const char* name) {
    if (!name || name[0] == '\0') {
        return llir_result_fail("invalid ffi library or symbol name");
    }
    intptr_t lib_ptr = 0;
    uint32_t lib_slot = 0U;
    uint32_t lib_gen = 0U;
    if (!llir_ffi_resolve_lib(lib, &lib_ptr, &lib_slot, &lib_gen)) {
        return llir_result_fail("stale or invalid ffi library handle");
    }
#ifdef _WIN32
    FARPROC sym = GetProcAddress((HMODULE)lib_ptr, name);
    if (!sym) {
        return llir_result_fail("ffi symbol not found");
    }
    return llir_ffi_alloc_handle(LLIR_VAL_FFI_FN, LLIR_FFI_KIND_FN, (intptr_t)sym, lib_slot, lib_gen);
#else
    void* sym = dlsym((void*)lib_ptr, name);
    if (!sym) {
        const char* msg = dlerror();
        return llir_result_fail(msg ? msg : "ffi symbol not found");
    }
    return llir_ffi_alloc_handle(LLIR_VAL_FFI_FN, LLIR_FFI_KIND_FN, (intptr_t)sym, lib_slot, lib_gen);
#endif
}

LLIR_FN LlirVal llir_ffi_call0(LlirVal fn_handle) {
    typedef int64_t (*llir_ffi_fn0)(void);
    llir_ffi_fn0 fp = NULL;
    if (!llir_ffi_fn_ptr(fn_handle, &fp, sizeof(fp))) {
        return llir_result_fail("stale or invalid ffi symbol handle");
    }
    return llir_result_ok(llir_val_int(fp()));
}

LLIR_FN LlirVal llir_ffi_call1(LlirVal fn_handle, LlirVal a1) {
    typedef int64_t (*llir_ffi_fn1)(intptr_t);
    llir_ffi_fn1 fp = NULL;
    if (!llir_ffi_fn_ptr(fn_handle, &fp, sizeof(fp))) {
        return llir_result_fail("stale or invalid ffi symbol handle");
    }
    return llir_result_ok(llir_val_int(fp(llir_ffi_arg_to_intptr(a1))));
}

LLIR_FN LlirVal llir_ffi_call2(LlirVal fn_handle, LlirVal a1, LlirVal a2) {
    typedef int64_t (*llir_ffi_fn2)(intptr_t, intptr_t);
    llir_ffi_fn2 fp = NULL;
    if (!llir_ffi_fn_ptr(fn_handle, &fp, sizeof(fp))) {
        return llir_result_fail("stale or invalid ffi symbol handle");
    }
    return llir_result_ok(llir_val_int(fp(llir_ffi_arg_to_intptr(a1), llir_ffi_arg_to_intptr(a2))));
}

LLIR_FN int llir_ffi_close(LlirVal lib) {
    if (lib.tag != LLIR_VAL_FFI_LIB) return 0;
    uint8_t kind = 0U;
    uint32_t gen = 0U;
    uint32_t slot = 0U;
    if (!llir_ffi_unpack(lib.i, &kind, &gen, &slot) || kind != LLIR_FFI_KIND_LIB) return 0;
    intptr_t lib_ptr = 0;
    llir_ffi_lock();
    LlirFfiSlot* s = &g_llir_ffi_slots[slot];
    if (s->occupied && s->kind == LLIR_FFI_KIND_LIB && s->generation == gen && s->ptr) {
        lib_ptr = s->ptr;
        s->occupied = 0U;
        s->kind = 0U;
        s->generation = llir_ffi_next_gen(s->generation);
        s->ptr = 0;
        for (uint32_t i = 0U; i < LLIR_FFI_SLOT_CAP; i++) {
            if (g_llir_ffi_slots[i].occupied && g_llir_ffi_slots[i].kind == LLIR_FFI_KIND_FN &&
                g_llir_ffi_slots[i].lib_slot == slot && g_llir_ffi_slots[i].lib_gen == gen) {
                g_llir_ffi_slots[i].occupied = 0U;
                g_llir_ffi_slots[i].kind = 0U;
                g_llir_ffi_slots[i].generation = llir_ffi_next_gen(g_llir_ffi_slots[i].generation);
                g_llir_ffi_slots[i].ptr = 0;
            }
        }
    }
    llir_ffi_unlock();
    if (!lib_ptr) return 0;
#ifdef _WIN32
    FreeLibrary((HMODULE)lib_ptr);
#else
    dlclose((void*)lib_ptr);
#endif
    return 1;
}

#endif /* LLIR_OS_RUNTIME */
