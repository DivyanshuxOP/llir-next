# Independent Security & Lifetime Review (Gate 1 & Gate 3)

**Date**: 2026-12-18  
**Reviewer**: Independent `research` subagent (`0abfa6bf-4c3a-47d8-bf4e-6fa3412a0944`)

## Gate 1: Android Module ABI v2 Contract
**Files reviewed:** [docs/ANDROID_MODULE_ABI_V2.md](../ANDROID_MODULE_ABI_V2.md), [crates/llirc/src/codegen/android_abi.rs](../../crates/llirc/src/codegen/android_abi.rs)  
**Sign-off status:** **APPROVED** (no P1 or P2 defects; 2 minor P3 notes)

### Verified Invariants
- **ABI version & layout compatibility:** `LLIR_MODULE_ABI_VERSION == 2U`, `LLIR_ABI_MIN_COMPAT_VERSION == 1U`, `llir_abi_version()` returns `2U`. Both C (`_Static_assert`) and C++ (`static_assert`) enforce `sizeof(int) == 4U`, `offsetof(LlirAbiValue, as) == 8U`, `sizeof(LlirAbiValue) == 16U/24U` (32/64-bit), `offsetof(LlirAbiError, message_len) == sizeof(void*)`, and `sizeof(LlirAbiError) == 2 * sizeof(void*)`.
- **`Bytes` bounds, NULs & ownership:** `llir_abi_bytes_copy` enforces `len <= LLIR_ABI_MAX_BYTES` (4 MiB -> `LLIR_ABI_LIMIT`), rejects `len != 0 && !data` (`LLIR_ABI_INVALID`), permits embedded NULs, and sets `LLIR_ABI_VALUE_OWNED`. `llir_abi_value_release` validates pool-range and 256-byte alignment before clearing the atomic bitmask in `g_llir_abi_pool_used` (or calling `free()`), and zeroes `*value` for idempotency.
- **`LlirAbiHandle` validation & lifetime:** Null/invalid tags/slots return `LLIR_ABI_INVALID`; stale/closed/mismatched generations return `LLIR_ABI_STALE`; wrong tags return `LLIR_ABI_TYPE`; `llir_abi_handle_close` defers destruction when `borrows > 0` until the final `llir_abi_handle_release_borrow`; 24-bit generation wraparound permanently retires the slot (`retired = 1U`); `llir_abi_shutdown()` closes admission (`g_llir_abi_gate`), drains active calls, closes remaining handles, waits for `borrows == 0 && g_llir_abi_retiring == 0`, and cleans up thread-local scratch/error state.

### Minor P3 Notes
- `llir_abi_handles_lock` and `llir_abi_shutdown` spin without a CPU pause/yield hint.
- Legacy `"ABI v1 export..."` error strings remain in `validate_abi_signature`/`validate_abi_body`.

---

## Gate 3: Threat Model Review
**Files reviewed:** `crates/llir-syntax/src/parser.rs`, `crates/llirc/src/codegen.rs`, `crates/llirc/src/codegen/caps.rs`, `crates/llirc/src/main.rs`, `crates/llirc/src/manifest.rs`, `crates/llirc/src/rt/rt_ffi.c`, `rt_process.c`, `rt_fs.c`, `rt_http_client.c`, `rt_net_sql.c`, `rt_ws.c`.  
**Sign-off status:** **GATED — Production web/security claims MUST remain gated.**

### Verified Boundaries
- Bounded imports (`MAX_IMPORT_DEPTH = 16`, `MAX_TOTAL_SOURCE_BYTES = 16 MiB`, canonicalized root confinement, cycle rejection).
- Compile-time `--cap` AST walk and module omission (`select_runtime_modules`).
- Strong `LLIR_FS_ROOT` / `--fs-root` containment (`openat2` / `O_NOFOLLOW` on Linux; reparse-point-aware `NtCreateFile` on Windows).
- Direct `execvp` / `CreateProcessA` without shell interpolation (`rt_process.c`), HTTP smuggling/header checks (`rt_net_sql.c`), SSRF IP pinning when `LLIR_BLOCK_PRIVATE_NET=1` (`rt_http_client.c`), and fail-closed `wss://` verification (`rt_ws.c`).

### Findings Status (Updated after Gate 3 Remediation)
- **Fixed — P1 Unvalidated raw-pointer FFI handles (`rt_ffi.c`):** Replaced raw `intptr_t` handles with a generation-checked handle table (`LLIR_FFI_SLOT_CAP`, `lib_slot` + `lib_gen` validation). `FFIClose` invalidates both the library handle and all child function handles; double-close, post-close `FFISym`, and post-close `FFICall*` are rejected in `ffi_tests.rs`.
- **Fixed — P2 Manifest/lockfile integrity (`manifest.rs`):** Replaced FNV-1a with `Sha256` (`sha256:<64-hex>`) covering `llir.toml`, `*.llir`, and `*.llh`; rejected absolute/`..` `dep.path` traversal; enforced 40/64-char hex commit SHAs for `git` `rev` (`cli_e2e_tests.rs`).
- **Fixed — P2 Un-gated `Opcode::Env` (`codegen/caps.rs`, `codegen.rs`):** Added `env` capability (`false` in `Capabilities::none()` and Android), rejecting `Env` under `--cap=none` (`E_CAPABILITY`).
- **Fixed — P2 Dynamic `libssl` TLS protocol minimum (`rt_ws.c`):** TLS client initialization now requires `SSL_CTX_ctrl` and a successful `TLS1_2_VERSION` (`0x0303`) minimum setting before marking the client context usable. TLS server setup also fails closed when the symbol is missing or the minimum cannot be applied. The regression check is `test_tls_minimum_version_fails_closed_when_provider_lacks_ctx_ctrl`; live TLS handshake coverage remains in `test_v03_regex_csv_and_serve_tls_e2e`.
- **Remaining / Operational:** `LLIR_BLOCK_PRIVATE_NET` remains opt-in for local/dev compatibility; `caps.fs_root` applies to executables (`main()`); live TLS reverse-proxy staging (`W1–W5`) remains an operational Gate 3 check.
