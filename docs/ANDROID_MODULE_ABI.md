# LLIR Android Native Module ABI v1

**Status** A2 contract and A3 library-emission prototype are verified on Windows, Linux, and a physical Android arm64 device. A4 lifecycle/profile work is in progress. It remains experimental and is not a supported or released ABI.  
**Scope** Synchronous, in-process LLIR modules called by an Android JNI host.  
**Last reviewed** 2026-12-15

## Goals

- Let an Android host call explicitly exported LLIR functions without including generated C or depending on internal symbols.
- Keep C runtime structures, arena pointers, and compiler-private names out of the public contract.
- Make input borrowing, output ownership, errors, and concurrent calls explicit.
- Reject unsupported module behavior at compile time instead of producing a library with ambiguous lifecycle semantics.

## Module source and build shape

An LLIR module declares functions and marks a subset for export.

```llir
(Fn add ((left Int) (right Int)) -> Int
  (Ret (+ left right)))
(Export add)
```

The proposed C-emission invocation is:

```text
llirc module.llir -c --library --header module.h -o module.c
```

`--library` emits no process `main()`. The generated translation unit contains the LLIR implementation and private runtime code. The generated header contains only the selected ABI wrappers and ABI type declarations. An Android CMake target compiles `module.c` and the JNI host adapter as separate translation units.

The current compiler prototype accepts only top-level `Fn` and `Export` forms. It requires at least one export, rejects duplicate and unknown exports, rejects top-level state, and rejects ABI-incompatible signatures or unsupported runtime operations with source-located diagnostics. These checks are prototype behavior under ongoing A3 verification.

## ABI version and symbol names

- Header defines `LLIR_MODULE_ABI_VERSION` as `1`.
- Header defines `LLIR_ABI_MAX_ARGS` as `64` and `LLIR_ABI_MAX_STRING_BYTES` as `1,048,576`.
- `(Export name)` generates `llir_abi_name` with the exact source identifier `name`.
- Internal LLIR functions retain internal linkage. Only explicitly exported wrappers are visible outside the shared library.
- The generated header uses `<stdint.h>` and `<stddef.h>` and wraps prototypes in `extern "C"` when included from C++.
- ABI v1 does not promise binary compatibility across major ABI versions. A library reports its ABI version through `llir_abi_version()`.

## Public values

The generated header defines the following conceptual C layout.

```c
#define LLIR_MODULE_ABI_VERSION 1U
#define LLIR_ABI_MAX_ARGS 64U
#define LLIR_ABI_MAX_STRING_BYTES 1048576U

enum LlirAbiTag {
    LLIR_ABI_VOID = 0,
    LLIR_ABI_INT = 1,
    LLIR_ABI_FLOAT = 2,
    LLIR_ABI_UTF8 = 3
};

enum LlirAbiFlags {
    LLIR_ABI_VALUE_OWNED = 1U
};

typedef struct LlirAbiValue {
    uint32_t tag;
    uint32_t flags;
    union {
        int32_t integer;
        double floating;
        struct {
            const uint8_t *data;
            size_t len;
        } utf8;
    } as;
} LlirAbiValue;

typedef struct LlirAbiError {
    const uint8_t *message;
    size_t message_len;
} LlirAbiError;

int32_t llir_abi_name(
    const LlirAbiValue *args,
    size_t argc,
    LlirAbiValue *out,
    LlirAbiError *error);

void llir_abi_value_release(LlirAbiValue *value);
void llir_abi_error_release(LlirAbiError *error);
void llir_abi_thread_cleanup(void);
uint32_t llir_abi_version(void);
```

Export wrappers require non-null `out` and `error` pointers. For a null output or error pointer, the function returns status `1` and cannot write an error message if `error` itself is null. For nonzero `argc`, the caller must supply a valid readable array with at least `argc` elements. This contract cannot make arbitrary invalid native addresses safe.

The generated header uses C11 `_Static_assert` or C++ `static_assert` to lock `sizeof` and `offsetof` expectations for 32-bit and 64-bit pointer ABIs. `tag` values are `VOID=0`, `INT=1`, `FLOAT=2`, and `UTF8=3`. `flags` is zero for inputs and carries `OWNED=1` for returned UTF-8 values. All other flag bits are reserved and must be zero.

## LLIR type mapping

| LLIR type | ABI input/output | Contract |
|---|---|---|
| `Int` | `int32_t` in `LlirAbiValue.as.integer` | Signed 32-bit integer, matching current generated C `int` on supported Android ABIs |
| `Flt` | `double` in `LlirAbiValue.as.floating` | IEEE-754 binary64 |
| `Str` | UTF-8 byte slice | Valid UTF-8, no embedded NUL, maximum 1 MiB per value. Input bytes are borrowed only for the call and copied into call-local runtime storage. Returned strings are copied into ABI-owned memory |
| `Void` | `VOID` output tag | No result payload |
| `Arr`, `Vec`, `Map`, `Dyn`, `Result`, `Struct`, `Shared`, `Weak`, handles | Rejected in exported signatures for ABI v1 | They lack a stable cross-module representation or ownership contract in this version |

Every exported wrapper takes an argument array and its explicit count. Zero-argument functions accept `args == NULL` with `argc == 0`. A nonzero count requires a non-null pointer to a readable array containing `argc` values. The host is responsible for passing valid readable memory because portable C cannot safely validate arbitrary non-null addresses. Wrappers validate argument count, tags, flags, lengths, null/data combinations, and UTF-8 before calling LLIR.

## Status and error behavior

The exported wrapper returns one status code.

| Code | Meaning |
|---:|---|
| `0` | Success |
| `1` | Null pointer or malformed ABI value |
| `2` | Wrong argument count |
| `3` | Argument tag mismatch |
| `4` | Value exceeds a configured ABI bound |
| `5` | Allocation failure |
| `6` | LLIR runtime operation failed |

At call entry the wrapper clears the current thread's LLIR error state and zero-initializes output and error structs. The caller must release any previous output before reusing the same structs. On failure, `out` remains `VOID`. If an error message is available, it is copied into ABI-owned memory before call-local arenas are released, up to the runtime's current 255-byte error-text limit. Callers release error messages with `llir_abi_error_release` and returned UTF-8 values with `llir_abi_value_release`. Release functions accept only zero-initialized or library-produced values. Passing a forged `OWNED` pointer is a caller contract violation. Releasing a valid value clears its fields and is safe to repeat.

The contract exposes returned errors directly instead of asking host code to read the LLIR `Err` opcode. Current runtime errors are thread-local in `rt_core.c`, and the wrapper snapshots them before cleanup.

## Ownership and per-call cleanup

1. Caller owns every input byte slice and keeps it valid and immutable until the wrapper returns.
2. The wrapper validates UTF-8 and copies input strings into LLIR-owned call-local storage. LLIR code cannot retain the caller's raw pointer.
3. The wrapper enters a request arena and uses thread-local scratch for the duration of the call.
4. Before leaving the arena, the wrapper copies a returned string or error message into ABI-owned memory. Error text is truncated to the runtime's fixed error buffer limit.
5. The wrapper leaves the request arena and resets scratch on every exit path, including validation and runtime errors.
6. Caller owns returned buffers and releases them through the generated module's release function. It must not call the platform `free()` directly.
7. When a host thread will no longer call the module, it calls `llir_abi_thread_cleanup()` from that same thread, outside any active ABI invocation. This releases that thread's retained scratch buffer and thread-local runtime resources.

```mermaid
sequenceDiagram
    participant H as Host / JNI
    participant W as Generated ABI wrapper
    participant F as LLIR function
    H->>W: call(args, argc, out, error)
    W->>W: validate and copy borrowed inputs
    W->>W: enter request arena, clear thread-local error
    W->>F: call with LLIR values
    F-->>W: scalar, string, or runtime error
    W->>W: copy output/error to ABI-owned buffers
    W->>W: leave request arena and reset scratch
    W-->>H: status and owned output
    H->>W: release output/error
    H->>W: thread_cleanup when host thread retires
```

## Reentrancy and module lifetime

- ABI v1 calls are synchronous and may run concurrently on different host threads only when compiler effect analysis proves that the exported call graph does not read or mutate process-global LLIR variables, start workers, serve network requests, create UI state, invoke arbitrary FFI, or perform process shutdown.
- Call-local request arenas, scratch allocators, and runtime error buffers are thread-local in the current runtime. This is necessary evidence, but the compiler must still reject unsafe effects in the transitive call graph.
- Calls are not reentrant on the same host thread. The runtime currently has one thread-local scratch arena, so a nested ABI entry would invalidate the outer call's temporaries. Concurrent calls on separate threads are supported.
- The host must call `llir_abi_thread_cleanup()` before retiring a long-lived calling thread to release retained thread-local scratch capacity. It must not call cleanup during an active ABI invocation.
- ABI effect checks restrict available operations, but they do not bound execution time or recursion depth. ABI v1 is not a sandbox for untrusted LLIR source. Compile and load trusted modules only, or isolate untrusted code in a separate process with host-enforced limits.
- A module must contain only function declarations and export declarations at top level. Runtime initialization cannot depend on top-level executable statements.
- The host keeps the module loaded for the process lifetime. Explicit unload/reload and `dlclose` cleanup are unsupported in ABI v1 because the runtime cannot safely reclaim every other thread's thread-local allocations during library unload.
- A later ABI may add stateful module instances with explicit handles and shutdown. Such a change requires a separate design and compatibility review.

## Required A3 tests

- Exported ABI symbols exactly match `(Export ...)` declarations. Non-exported function symbols remain private.
- Header prototypes match generated C definitions on `arm64-v8a`, `x86_64`, Windows x86_64, and Linux x86_64.
- Valid scalar and UTF-8 calls succeed. Empty strings, invalid UTF-8, embedded NUL, null pointer/count combinations, wrong tags, wrong arity, reserved flags, and values above 1 MiB return the documented status.
- Returned string and error bytes remain valid after per-call arena cleanup and until explicit release.
- Repeated calls do not grow retained runtime memory without bound.
- Parallel calls produce deterministic results and do not cross-contaminate thread-local errors.
- The compiler rejects unsupported exported types, top-level state, and unsafe effects with a source location.
- A separately compiled JNI translation unit includes the generated header and calls the exported symbol. It does not include the generated C file.

## Current limitations

- Windows and Linux A3 tests compile generated C with strict warnings, link it as a shared library, call exported integer and UTF-8 functions from a separate C translation unit, verify ownership/error release and string boundary/input validation, and ensure a private implementation symbol cannot be linked by the host. The A3 probe was also built with the Android NDK and passed on a connected physical API 36 arm64 device.
- ABI v1 does not expose Android APIs, JNI types, audio buffers, socket handles, callbacks, dynamic collections, or shared mutable state.
- Android remains experimental until A3–A10 pass. This contract is not a production-readiness claim.

## Binary and native-resource extensions needed for platform APIs

ABI v1 `Str` is UTF-8, forbids embedded NUL, and has no binary ownership contract. It must not be used to carry PCM frames or arbitrary network payloads. ABI v1 also rejects handles, and raw C pointers must stay inside the JNI/native adapter boundary.

Before exposing Android audio or binary networking to LLIR, design an ABI v2 extension with:

1. A bounded `Bytes` value with explicit input borrowing, output ownership, release, and maximum-size rules.
2. Opaque, generation-checked native resource handles, with stale-handle rejection and deterministic close semantics.
3. Capability-gated audio operations with documented foreground, permission, callback-thread, and shutdown behavior.
4. ABI compatibility tests for generated headers, JNI callers, concurrent calls, stale handles, malformed byte spans, and cleanup after errors.

Do not encode native pointers as `Int`, or pass binary data through `Str`. This ABI work belongs in the LLIR compiler/runtime. Android UI presentation and application-specific session orchestration remain in downstream host applications.
