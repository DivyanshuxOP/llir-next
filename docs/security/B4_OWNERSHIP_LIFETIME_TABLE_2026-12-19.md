# B4 Ownership & Lifetime Audit Table (2026-12-19)

Scope: `crates/llirc/src/rt/` (`runtime_fwd.h`, `rt_core.c`, `rt_ffi.c`, `rt_net_sql.c`, `rt_ws.c`, `rt_http_client.c`, `rt_process.c`, `rt_sqlite.c`) and `crates/llirc/src/codegen/android_abi.rs`.

| Resource / Handle | Owner & Storage | Lifetime & Reset Boundary | Invalid / Stale / Double-Release Guard | Regression Evidence |
|---|---|---|---|---|
| `LlirVal` (`16 B` compact union) | Stack / global / arena-promoted | Value-copied scalar; strings/containers hold pointers into owned heap or arena | `_Static_assert(sizeof(LlirVal) == 16U)` in `runtime_fwd.h` | Windows + WSL full workspace suites (`task-7862`, `task-7866`) |
| Scratch / request arena | Thread-local or per-request slab | Reset after each request / explicit scope end; escaping values promoted before reset | Bounded slab cap; OOM returns error instead of aborting server | `security_audit_tests.rs` (`test_v10_request_array_oom_returns_error_without_crashing_server`) |
| `StrBuf` (`SBNew` / `SBPush` / `SBStr` / `SBLen` / `SBFree`) | Thread-local 64-slot table | Heap buffer owned by slot until `SBFree` (doubling growth, `16 MiB` cap) | Generation-checked handle encoding; stale handle / double-free safely rejected | `cli_e2e_tests.rs` (`test_cli_strbuf_growth_and_stale_handle_safety`) |
| FFI library handle (`rt_ffi.c`) | Global slot table (`LLIR_FFI_SLOT_CAP = 128`) | Open until `FFIUnload` or process exit | `(lib_slot, lib_gen)` generation-checked handles; rejects raw pointer forgery, stale use, and double-unload | `ffi_tests.rs` |
| Android ABI v2 `LlirAbiHandle` | Module handle table | Active from creation until `llir_abi_value_release` or module drain | Generation-checked handle, null-payload check, table-exhaustion error, `llir_abi_thread_cleanup()`, barrier drain/re-init | `android_abi_tests.rs` (11/11 on Windows & Linux ASan+UBSan) |
| Android ABI v2 `Bytes` | Caller-borrowed input / module-allocated output | Bounded to `4 MiB`; embedded NULs preserved | Length-checked before copy; explicit release function for module-allocated buffers | `android_abi_tests.rs` |
| TLS `SSL_CTX` (`rt_ws.c`) | Connection / context owner | Enforced `TLS1_2_VERSION` (`0x0303`) minimum via `SSL_CTX_ctrl` | Fails closed if TLS provider lacks `SSL_CTX_ctrl` | `test_tls_minimum_version_fails_closed_when_provider_lacks_ctx_ctrl` |
| Worker threads / channels | Runtime scheduler | Joined on shutdown; `llir_serve_default_workers()` clamped `[2, 16]` | Worker self-wait guard and concurrent lifecycle tests | `runtime_thread_concurrency_tests.rs`, `concurrency_sync_tests.rs` |

## Open B5 Follow-Ups (Next Batch)

- Add deterministic fault-injection hooks for disk-full and short-write paths repeated 100× per platform with watchdogs.
- Add explicit `allocator` counter toggles (**P1**) before running the 24-hour soak and 64 MiB streaming reduction (**P2** / **P4**).
