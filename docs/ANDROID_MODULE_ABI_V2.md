# LLIR Android Native Module ABI v2

**Status** F5 ABI v2 design and host/sanitizer contract verified on Windows and Linux. Android remains **experimental** until F6–F8 device and platform gates pass.
**Scope** Synchronous and resource-handle-backed in-process LLIR modules called by an Android JNI host.
**Last reviewed** 2026-12-18

## 1. Goals and Compatibility

ABI v2 extends ABI v1 (`LLIR_MODULE_ABI_VERSION == 1U`) so binary payloads (`Bytes`) and native platform resources (audio streams, sockets, UI/service handles) can cross the generated-library/JNI boundary safely without raw pointers, `Int`-encoded pointers, or UTF-8 string hacks.

### Compatibility Matrix

| Host expectation | Library `llir_abi_version()` | Behavior |
|---|---|---|
| ABI v1 host checking `== 1U` | `2U` | Fails fast with explicit version mismatch diagnostic before invoking exports |
| ABI v2 host checking `== 2U` | `2U` | Full access to `VOID`, `INT`, `FLOAT`, `UTF8`, `BYTES`, `HANDLE`, and handle/lifecycle APIs |
| ABI v2 host calling scalar/UTF-8 exports | `2U` | Binary-compatible `LlirAbiValue` (`16` bytes on 32-bit, `24` bytes on 64-bit) and `LlirAbiError` layouts |

## 2. Public Constants, Tags, and Status Codes

```c
#define LLIR_MODULE_ABI_VERSION 2U
#define LLIR_ABI_MIN_COMPAT_VERSION 1U
#define LLIR_ABI_MAX_ARGS 64U
#define LLIR_ABI_MAX_STRING_BYTES 1048576U   /* 1 MiB */
#define LLIR_ABI_MAX_BYTES 4194304U          /* 4 MiB */
#define LLIR_ABI_MAX_ERROR_BYTES 255U
#define LLIR_ABI_HANDLE_CAP 256U

enum LlirAbiTag {
    LLIR_ABI_VOID = 0,
    LLIR_ABI_INT = 1,
    LLIR_ABI_FLOAT = 2,
    LLIR_ABI_UTF8 = 3,
    LLIR_ABI_BYTES = 4,
    LLIR_ABI_HANDLE = 5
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
```

`LlirAbiValue` preserves the exact ABI v1 `offsetof(LlirAbiValue, as) == 8U` and `sizeof(LlirAbiValue)` (`16U` on 32-bit pointers, `24U` on 64-bit pointers) via compile-time `_Static_assert` / `static_assert`.

## 3. Bounded `Bytes` Contract

- `LlirAbiValue.tag == LLIR_ABI_BYTES` uses `as.bytes { const uint8_t* data; size_t len; }`.
- Embedded NUL bytes (`0x00`) are valid; no UTF-8 validation is performed.
- **Input rules**:
  - `flags` must be `0U`.
  - `len > LLIR_ABI_MAX_BYTES` returns `LLIR_ABI_LIMIT`.
  - `len != 0U && data == NULL` returns `LLIR_ABI_INVALID`.
  - Caller owns `data` and keeps it valid and immutable for the duration of the call; LLIR never retains caller pointers after the call returns.
- **Output rules**:
  - Returned `LLIR_ABI_BYTES` sets `flags = LLIR_ABI_VALUE_OWNED`.
  - Caller must release returned values with `llir_abi_value_release(&val)`, never platform `free()`.
  - `llir_abi_value_release` is idempotent and zeros the `LlirAbiValue` struct.

## 4. Opaque Generation-Checked Handles (`LlirAbiHandle`)

Raw C pointers must **never** be exposed as `Int` or raw `uintptr_t` across the ABI.

- `typedef uint64_t LlirAbiHandle;` (`0ULL` is always invalid).
- Bit layout:
  - Bits `63..56`: `type_tag` (`1..255`, `0` reserved/invalid)
  - Bits `55..32`: `generation` (`1..0xFFFFFF`, incremented on every close/reclaim, skipping `0`)
  - Bits `31..0`: `slot_index` (`0..LLIR_ABI_HANDLE_CAP - 1`)
- Handle table operations:
  - `llir_abi_handle_create(uint8_t type_tag, void* payload, void (*dtor)(void*), LlirAbiHandle* out_handle, LlirAbiError* error)`
  - `llir_abi_handle_resolve(LlirAbiHandle handle, uint8_t expected_tag, void** out_payload, LlirAbiError* error)`
  - `llir_abi_handle_borrow(LlirAbiHandle handle, uint8_t expected_tag, void** out_payload, LlirAbiError* error)`
  - `llir_abi_handle_release_borrow(LlirAbiHandle handle, LlirAbiError* error)`
  - `llir_abi_handle_close(LlirAbiHandle handle, uint8_t expected_tag, LlirAbiError* error)`
  - `llir_abi_handle_active_count(void)`
- Validation semantics:
  - Null (`0`), zero `type_tag`, zero `generation`, or out-of-range `slot_index` -> `LLIR_ABI_INVALID`.
  - Closed, shutdown-reclaimed, or generation-mismatched handle -> `LLIR_ABI_STALE`.
  - Valid generation in slot but `slot.type_tag != expected_tag` -> `LLIR_ABI_TYPE`.
  - Double-close -> second call returns `LLIR_ABI_STALE` without invoking destructor twice.
- `llir_abi_handle_resolve` is a legacy raw-pointer lookup. The caller must externally serialize its use against `close` and `shutdown`.
- For concurrent use, pair `llir_abi_handle_borrow` with exactly one `llir_abi_handle_release_borrow`. A successful borrow pins the payload. `close` prevents new borrows and defers destruction until the final borrow is released.
- A slot is permanently retired when its 24-bit generation is exhausted, so a stale handle value is never reissued by wraparound.

## 5. Lifecycle, Concurrency, and Unload Policy

- The admission gate starts open for compatibility with ABI v1 callers. `llir_abi_init()` reopens it after `llir_abi_shutdown()` and is safe to call repeatedly when the host has serialized lifecycle operations.
- Exported wrappers and handle operations use a single atomic admission gate. Shutdown closes admission atomically and drains calls admitted before closure. Calls arriving after closure fail with `LLIR_ABI_RUNTIME`.
- `llir_abi_shutdown()` closes all remaining handles, waits for active borrows to be released, waits for deferred destructors, and cleans up calling-thread scratch and error state. The host must release every borrow before calling shutdown from the same thread.
- The host must stop starting foreign calls before unloading the shared library. The module can drain calls admitted before gate closure, but cannot make a concurrent operating-system `dlclose` safe while another thread is just entering the library.
- The host must serialize `llir_abi_init()` against `llir_abi_shutdown()`. A host must also join all calling threads after shutdown before unloading the module.
- `llir_abi_thread_cleanup()` releases thread-local scratch and error state for retiring host/JNI threads outside any active call.
- **Unload policy**: Explicit `dlclose` while external host threads still hold thread-local runtime state remains unsupported; host processes should keep the `.so` loaded for process lifetime or join all calling threads after `llir_abi_shutdown()`.
- **Effect/capability restrictions**: Library mode continues to reject top-level mutable state, unexported globals, and disallowed runtime effects at compile time with source locations.
