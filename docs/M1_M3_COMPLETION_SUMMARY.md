# LLIR M1–M3 Completion Summary

**Documented date:** 2026-12-10  
**Target version:** LLIR `1.0.0` (C11-emitting native compiler & runtime)  
**Platforms verified:** Windows x86_64 (`clang` + `lld`) and Ubuntu WSL x86_64 (`gcc` + `gold`)

This document summarizes everything implemented, modularized, and verified across **M1 (Compiler & Tooling Foundation)**, **M2 (General-Purpose CLI & Memory/Error Model)**, and **M3 (Native Systems & Application Runtime)**.

---

## M1: Compiler & Developer Tooling Foundation

- **C11 Backend & Runtime Modes**:
  - Thin native build (`crates/llirc/src/runtime_fwd.h` + cached `libllir_rt_<hash>.a` from `crates/llirc/src/rt/*.c`).
  - Standalone C emission (`-c`, embedding `crates/llirc/src/rt/rt_prelude.h` and `rt/*.c`).
  - Static analysis passes extracted into `crates/llirc/src/codegen/analysis.rs` (`FastPathKind`, `classify_serve_fast_path`, `stmts_are_fast_path_safe`, `loop_can_use_arena`).
- **Module & Import Contract** ([`M1_MODULE_CONTRACT.md`](M1_MODULE_CONTRACT.md)):
  - Path-confined `Import` resolution, deduplication, cumulative source-byte (16 MiB) and token-count budgets, and embedded `std/*.llir` resolution in `crates/llir-syntax/src/parser.rs`.
- **AI-First CLI & Editor Tooling**:
  - `llirc check [input.llir] [--cap=...] [--fs-root=...] [--timings=json] [--diagnostics=json]`
  - `llirc fmt <input.llir> [--check] [--stdout]` (`crates/llir-syntax/src/formatter.rs`)
  - `llirc test [path] [--filter=...] [--cap=...] [--json]`
  - `llirc lsp` stdio JSON-RPC server (`crates/llirc/src/lsp.rs`) with diagnostics, formatting, document symbols, hover, definition, and completions for all opcodes and `std/*.llir` modules.
  - Strict unknown-option rejection (`Error: unknown argument '<arg>'`).

---

## M2: General-Purpose CLI Language, Memory Model & Packages

- **M2.1 Error Handling (`Result`, `Try`, `UnwrapOr`)**:
  - Typed `Result` (`Ok`, `Fail`, `Result`, `IsOk`, `ResultValue`, `ResultError`), early-return `(Try expr)` inside `-> Result` functions, `(UnwrapOr expr fallback)`, and compile-time rejection of unused `Result` statements.
  - Covered in `crates/llirc/tests/result_tests.rs` and `crates/llirc/tests/cli_e2e_tests.rs`.
- **M2.2 Hybrid Memory & Ownership Model** ([`M2_MEMORY_MODEL.md`](M2_MEMORY_MODEL.md)):
  - Scoped request/loop scratch arenas (`llir_req_arena_*`, `llir_scratch_reset`), automatic promotion on escape (`llir_val_promote_global`), and explicit `Shared`, `Share`, `Weak`, `Upgrade`, `SharedGet`, `Drop` reference-counted handles with deterministic cleanup.
  - Covered in `crates/llirc/tests/memory_rc_tests.rs`, `crates/llirc/tests/loop_arena_tests.rs`, and `crates/llirc/tests/struct_tests.rs`.
- **M2.3 CLI Standard Library Modules**:
  - `std/cli.llir`, `std/fs.llir`, `std/json.llir`, `std/path.llir`, `std/strings.llir`, `std/env.llir`, `std/result.llir`, `std/test.llir`.
  - Covered in `crates/llirc/tests/cli_e2e_tests.rs` and `crates/llirc/tests/m1_m3_coverage_tests.rs`.
- **M2.4 Project Manifest & Lockfile**:
  - `llir.toml` + `llir.lock` generation/verification and `llirc build` (`crates/llirc/src/manifest.rs`), preserving `--cap` and `--fs-root` settings.

---

## M3: Native Systems & Application Runtime

- **M3.1 Concurrency & Synchronization**:
  - `std/sync.llir` (`MutexNew`, `MutexLock`, `MutexUnlock`, `MutexDrop`).
  - `std/channel.llir` (`ChanNew`, `ChanSend`, `ChanRecv`, `ChanClose`, `ChanDrop`).
  - `std/task.llir` (`WaitTasks`, `T` thread spawning).
  - Covered in `crates/llirc/tests/concurrency_sync_tests.rs` and `crates/llirc/tests/runtime_thread_concurrency_tests.rs`.
- **M3.2 Networking, HTTP, SQLite, Crypto & Logging**:
  - `std/net.llir` (TCP/UDP sockets, gated by `--cap=net`).
  - `std/http.llir` (`http_method`, `http_path`, `http_body`, `http_query`, `http_header`, `http_req_id`, `http_resp`, `http_json_ok`, `http_json_val`, `http_json_err`, `http_text_ok`, `http_bad_request`, `http_unauthorized`, `http_not_found`, `http_internal_err`, `http_body_json`).
  - `std/http_client.llir` (`http_get_body`, `http_post_json`, `http_last_ok`, SSRF private-network blocking).
  - `std/sqlite.llir`, `std/log.llir`, `std/crypto.llir`.
  - Covered in `crates/llirc/tests/cli_e2e_tests.rs`, `crates/llirc/tests/m3_http_concurrency_tests.rs`, `crates/llirc/tests/m1_m3_coverage_tests.rs`, and `crates/llirc/tests/security_audit_tests.rs`.
- **M3.3 Native C FFI (`--cap=ffi`)**:
  - `FFIOpen`, `FFISym`, `FFICall0`, `FFICall1`, `FFICall2`, `FFIClose` with `LLIR_VAL_FFI_LIB`/`LLIR_VAL_FFI_FN` runtime handles, Windows `LOAD_LIBRARY_SEARCH_SYSTEM32` for bare system DLLs, POSIX `dlopen`/`dlsym`/`dlclose`, unused-`Result` enforcement on `FFIOpen`/`FFISym`/`FFICall0..2`, and `std/ffi.llir`.
  - Lowering consolidated in `Compiler::lower_ffi_op` (`crates/llirc/src/codegen.rs`) and runtime helpers `llir_ffi_handle_ok` / `llir_ffi_fn_ptr` (`crates/llirc/src/rt/rt_core.c`).
  - Covered in `crates/llirc/tests/ffi_tests.rs` and `crates/llirc/tests/m3_http_concurrency_tests.rs` (including standalone C11 `-Wall -Wextra -Werror -fsanitize=address,undefined` on Windows and WSL).

---

## Next Milestone

- **M4: Native Desktop & Graphics Foundation** — bounded prototype evaluation comparing SDL3 + GPU rendering against native UI widgets on startup, RSS, frame time, and LLIR ergonomics.
