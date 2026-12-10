#include "rt_prelude.h"

#ifdef LLIR_OS_RUNTIME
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

static LlirVal llir_ffi_handle_ok(LlirValTag tag, intptr_t ptr) {
    LlirVal v = { tag, (int64_t)ptr, 0.0, NULL, NULL, NULL, NULL };
    return llir_result_ok(v);
}

static int llir_ffi_fn_ptr(LlirVal fn_handle, void* fp_out, size_t fp_size) {
    if (fn_handle.tag != LLIR_VAL_FFI_FN || !fn_handle.i) return 0;
    intptr_t addr = (intptr_t)fn_handle.i;
    memcpy(fp_out, &addr, fp_size);
    return 1;
}

LLIR_FN LlirVal llir_ffi_open(const char* path) {
#ifdef LLIR_OS_RUNTIME
    if (!path || path[0] == '\0') {
        return llir_result_fail("invalid ffi library path");
    }
#ifdef _WIN32
    DWORD flags = (strchr(path, '\\') || strchr(path, '/')) ? 0 : LOAD_LIBRARY_SEARCH_SYSTEM32;
    HMODULE lib = LoadLibraryExA(path, NULL, flags);
    if (!lib) {
        return llir_result_fail("ffi library open failed");
    }
    return llir_ffi_handle_ok(LLIR_VAL_FFI_LIB, (intptr_t)lib);
#else
    void* lib = dlopen(path, RTLD_NOW | RTLD_LOCAL);
    if (!lib) {
        const char* msg = dlerror();
        return llir_result_fail(msg ? msg : "ffi library open failed");
    }
    return llir_ffi_handle_ok(LLIR_VAL_FFI_LIB, (intptr_t)lib);
#endif
#else
    (void)path;
    return llir_result_fail("ffi requires OS runtime");
#endif
}

LLIR_FN LlirVal llir_ffi_sym(LlirVal lib, const char* name) {
#ifdef LLIR_OS_RUNTIME
    if (lib.tag != LLIR_VAL_FFI_LIB || !lib.i || !name || name[0] == '\0') {
        return llir_result_fail("invalid ffi library or symbol name");
    }
#ifdef _WIN32
    FARPROC sym = GetProcAddress((HMODULE)(intptr_t)lib.i, name);
    if (!sym) {
        return llir_result_fail("ffi symbol not found");
    }
    return llir_ffi_handle_ok(LLIR_VAL_FFI_FN, (intptr_t)sym);
#else
    void* sym = dlsym((void*)(intptr_t)lib.i, name);
    if (!sym) {
        const char* msg = dlerror();
        return llir_result_fail(msg ? msg : "ffi symbol not found");
    }
    return llir_ffi_handle_ok(LLIR_VAL_FFI_FN, (intptr_t)sym);
#endif
#else
    (void)lib;
    (void)name;
    return llir_result_fail("ffi requires OS runtime");
#endif
}

LLIR_FN LlirVal llir_ffi_call0(LlirVal fn_handle) {
    typedef int64_t (*llir_ffi_fn0)(void);
    llir_ffi_fn0 fp = NULL;
    if (!llir_ffi_fn_ptr(fn_handle, &fp, sizeof(fp))) {
        return llir_result_fail("invalid ffi symbol handle");
    }
    return llir_result_ok(llir_val_int(fp()));
}

LLIR_FN LlirVal llir_ffi_call1(LlirVal fn_handle, LlirVal a1) {
    typedef int64_t (*llir_ffi_fn1)(intptr_t);
    llir_ffi_fn1 fp = NULL;
    if (!llir_ffi_fn_ptr(fn_handle, &fp, sizeof(fp))) {
        return llir_result_fail("invalid ffi symbol handle");
    }
    return llir_result_ok(llir_val_int(fp(llir_ffi_arg_to_intptr(a1))));
}

LLIR_FN LlirVal llir_ffi_call2(LlirVal fn_handle, LlirVal a1, LlirVal a2) {
    typedef int64_t (*llir_ffi_fn2)(intptr_t, intptr_t);
    llir_ffi_fn2 fp = NULL;
    if (!llir_ffi_fn_ptr(fn_handle, &fp, sizeof(fp))) {
        return llir_result_fail("invalid ffi symbol handle");
    }
    return llir_result_ok(llir_val_int(fp(llir_ffi_arg_to_intptr(a1), llir_ffi_arg_to_intptr(a2))));
}

LLIR_FN int llir_ffi_close(LlirVal lib) {
#ifdef LLIR_OS_RUNTIME
    if (lib.tag != LLIR_VAL_FFI_LIB || !lib.i) return 0;
#ifdef _WIN32
    FreeLibrary((HMODULE)(intptr_t)lib.i);
#else
    dlclose((void*)(intptr_t)lib.i);
#endif
    return 1;
#else
    (void)lib;
    return 0;
#endif
}

#endif /* LLIR_OS_RUNTIME */
