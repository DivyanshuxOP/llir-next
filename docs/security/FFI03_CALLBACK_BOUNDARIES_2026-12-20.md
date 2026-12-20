# `FFI03` — Foreign Callback Boundary Specification (`2026-12-20`)

## Summary
LLIR's FFI runtime ([rt_ffi.c](../../crates/llirc/src/rt/rt_ffi.c)) **intentionally does not accept or invoke arbitrary foreign function-pointer callbacks**.

## Implemented FFI Surface
The complete exported runtime surface is strictly call-out, synchronous, and capability-gated behind `--cap=ffi`:
1. `llir_ffi_open(const char* path)` — Opens a native shared library; returns a `Result` wrapping an opaque handle.
2. `llir_ffi_sym(LlirVal lib, const char* name)` — Resolves a symbol from an open library handle.
3. `llir_ffi_call0(LlirVal fn_handle)` — Synchronous 0-arg call returning `Result`.
4. `llir_ffi_call1(LlirVal fn_handle, LlirVal a1)` — Synchronous 1-arg call returning `Result`.
5. `llir_ffi_call2(LlirVal fn_handle, LlirVal a1, LlirVal a2)` — Synchronous 2-arg call returning `Result`.
6. `llir_ffi_close(LlirVal lib)` — Releases the library handle synchronously.

## Safety Guarantees
- **No cross-thread re-entry**: Foreign code cannot invoke LLIR closures on arbitrary OS threads.
- **No use-after-unload callbacks**: Because no callback pointers are registered with foreign libraries, `llir_ffi_close` cannot leave dangling trampolines.
- **Explicit error propagation**: Unused `Result` values from FFI operations are compile-time errors (`ffi_tests::test_ffi_unused_result_rejected`).
- **Capability isolation**: `--cap=none` and `--cap=net` omit `rt_ffi.c` completely and reject FFI opcodes at compile time.

## Future Extension Gate
Adding foreign callbacks requires:
1. A documented dispatch thread or bounded SPSC queue.
2. Reference-counted handle lifetime preventing `llir_ffi_close` until all active callbacks drain.
3. Cancellation tests under ASan/TSan across Windows and Linux.

## Verification
- `cargo test -p llirc --test ffi_tests` (**3/3 PASS**): capability gating, native load/call/error paths, and unused-`Result` rejection.
