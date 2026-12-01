# LLIR Engineering Handoff for Codex

**Repository:** `d:\Projects\APP DEV\llir` (GitHub: `https://github.com/DivyanshuxOP/llir-next.git`)  
**Current Branch:** `master` at `00c80dc` (clean working tree)  
**Local Release Tags:**
- `v0.4.0` (`43a1586`) — single-source `rt/*.c` runtime refactor
- `v0.5.0` (`18fb915`) — runtime safety hardening (slab request arena, ownership promotion, `--fs-root` + `openat2`, WS TLS lock, thread slot reuse, HTTP client body cap)
- `v0.6.0` (`654366c`) — event-driven HTTP server (`epoll` on Linux, `WSAPoll` on Windows, monotonic deadlines, bounded queue, stress report)
- `v0.7.0` (`00c80dc`) — observability (`X-Request-Id`, `LLIR_ACCESS_LOG=1`, `LLIR_METRICS=1`), configurable limits, and event-driven `ServeTLS`

---

## 1. Repository Map & Key Files

### Crates & Compiler
- `crates/llir-syntax/src/ast.rs`, `crates/llir-syntax/src/parser.rs`: S-expression lexer/parser and `Opcode` definitions.
- `crates/llirc/src/main.rs`: CLI entry point (`llirc`, `llirc run`, `llirc watch`, `-c`, `-o`, `--cap=...`, `--fs-root=...`).
- `crates/llirc/src/codegen.rs`: C11 code generator (`Capabilities`, `emit_c_internal_with_caps`, `compile_to_binary_with_caps`, `llir_serve_worker_{id}`, route lowering).
  - **Important compilation detail:** `compile_to_binary_with_caps` emits "thin C" (including `runtime_fwd.h`) and links against cached `libllir_rt_<hash>.a` built from `rt/*.c` in `<temp>/llir_rt_cache/`. Standalone `-c` mode embeds `rt_prelude.h` + `rt/*.c` directly. Any new runtime function called by generated code must be declared in **both** `crates/llirc/src/runtime_fwd.h` and `crates/llirc/src/rt/rt_prelude.h`.

### Single-Source C11 Runtime (`crates/llirc/src/rt/`)
- `crates/llirc/src/rt/rt_prelude.h`: Shared headers, platform `#ifdef`s, `LLIR_FN`/`LLIR_GLOBAL` linkage macros, forward declarations for standalone `-c` mode.
- `crates/llirc/src/runtime_fwd.h`: Forward declarations & public types (`LlirVal`, `LlirDynVec`, `LlirDynMap`, `LlirHttpRequest`, `LlirHttpRequestExt`) for thin-mode builds.
- `crates/llirc/src/rt/rt_core.c`:
  - **Memory domains:** Global arena (`g_llir_arena` protected by OS mutex `CRITICAL_SECTION`/`pthread_mutex_t`), request slab arena (`LlirReqSlab`/`LlirReqArena`, 16 KiB init / 64 KiB growth / 32 KiB large threshold / 2 MiB default `LLIR_REQ_MEMORY_LIMIT`, `LLIR_SLAB_MAGIC`), and thread-local scratch arena (`g_llir_scratch`).
  - **Ownership promotion:** `llir_val_promote_global` automatically deep-copies request/scratch strings, vectors, and maps on `llir_map_set`, `llir_dynvec_push`, `llir_dynvec_set`, `llir_dynmap_set`.
  - **Filesystem sandbox:** `llir_fs_set_root`, `llir_fs_resolve_safe`, `llir_fs_fopen_safe` (Linux `SYS_openat2` with `RESOLVE_BENEATH | RESOLVE_NO_SYMLINKS | RESOLVE_NO_MAGICLINKS` + `openat` fallback; Windows `_fullpath` + `FILE_ATTRIBUTE_REPARSE_POINT` rejection).
  - **Thread pool:** `g_llir_threads[256]` (`LlirThreadSlot` with `llir_thread_reap_finished`).
- `crates/llirc/src/rt/rt_net_sql.c`:
  - **Event-driven HTTP/TLS server (`LlirEvServer`):**
    - `LlirConnState`: `FREE`, `TLS_HANDSHAKE`, `READING_HEADERS`, `READING_BODY`, `QUEUED`, `WRITING`, `KEEPALIVE`.
    - `llir_sock_serve_run` / `llir_sock_serve_run_tls` -> `llir_sock_serve_run_ev_ex` (Linux level-triggered `epoll` + `pipe` wakeup; Windows `WSAPoll` + loopback wakeup socketpair). Legacy blocking fallback via `LLIR_LEGACY_SERVE=1`.
    - Shared header validator `llir_http_validate_headers` (rejects `Transfer-Encoding`, duplicate `Content-Length`, duplicate `Origin:`, enforces `LLIR_ALLOWED_ORIGIN` and `LLIR_REQUIRE_ORIGIN=1`).
    - Thread-local response capture (`g_llir_tls_resp_capture`) and request context (`g_llir_tls_ev_req`, `g_llir_tls_req_id`).
    - Built-in observability: `X-Request-Id`, `LLIR_ACCESS_LOG=1` (JSON Lines to `stderr`), `LLIR_METRICS=1` (`/_health`, `/_metrics`).
  - **HTTP client (`llir_http_exec_ex`):** SSRF private-net blocking, `libcurl` (`dlopen`) on Linux, `WinHTTP` (`LoadLibraryA`) on Windows, `llir_http_max_body()` (`LLIR_HTTP_MAX_BODY`, default 16 MiB).
  - **WebSocket client (`LlirWsConn`):** `LLIR_MAX_WS=128`, per-connection `io_lock`, `closing`/`busy` refcount, `llir_ws_poll(handle, timeout_ms)`.
  - **SQLite:** Dynamic `sqlite3` loader + parameterized queries.
- `crates/llirc/src/rt/rt_regex_csv.c`, `crates/llirc/src/rt/rt_gpu.c`, `crates/llirc/src/rt/rt_ui.c`: Regex/CSV, OpenCL GPU, and Win32/GTK UI modules.

### Tests & Documentation
- `crates/llirc/tests/security_audit_tests.rs`: 56 security, ASan+UBSan C-harness, v0.5.0 safety, v0.6.0 stress/edge-case, and v0.7.0 observability tests.
- `crates/llirc/tests/v02_features_tests.rs`: 13 end-to-end feature tests (router, TLS, WebSocket, SQLite, OpenCL, examples).
- `crates/llirc/tests/codegen_tests.rs` (9), `cli_e2e_tests.rs` (5), `parser_tests.rs` (4), `ast_tests.rs` (1).
- `docs/GPT_V05_REVIEW_BRIEF.md`: Detailed v0.4.0 -> v0.5.0 architecture brief.
- `docs/V06_STRESS_TEST_PLAN.md`: v0.6.0 stress test matrix and release gates.
- `docs/releases/v0.6.0-stress-report.md`: Verified Windows & Ubuntu test/sanitizer baseline.
- `docs/llir-v0.2-spec.md`: Language specification.

---

## 2. Environment, Build & Test Commands

### Windows (Windows 11, `llvm-mingw` `clang` + `lld`)
```powershell
cd "d:\Projects\APP DEV\llir"
cargo test --workspace
powershell -ExecutionPolicy Bypass -File .\install.ps1
```

### Ubuntu VPS (`dzai`, `gcc`, repo at `~/llir`)
```bash
ssh dzai "cd ~/llir && cargo test --workspace"
ssh dzai "cd ~/llir && bash ./install.sh"
```

**Latest Verified Results (at commit `00c80dc`):**
- Windows: **88/88 passed**
- Ubuntu `dzai`: **88/88 passed**
- Installed binaries: `C:\Users\drpat\.local\bin\llirc.exe` and `/home/ubuntu/.local/bin/llirc`.

---

## 3. Runtime Environment Variables Reference

| Variable | Default | Purpose |
|---|---|---|
| `LLIR_REQ_MEMORY_LIMIT` | `2097152` (2 MiB) | Per-request slab arena cap |
| `LLIR_FS_ROOT` | unset | Runtime filesystem sandbox root (also settable via `--fs-root`) |
| `LLIR_ALLOWED_ORIGIN` | unset | Exact `Origin` allowlist for HTTP server |
| `LLIR_REQUIRE_ORIGIN` | `0` | Set `1` to reject requests missing `Origin` |
| `LLIR_LEGACY_SERVE` | `0` | Set `1` to force legacy blocking thread-per-connection server |
| `LLIR_MAX_CONNS` | `1024` | Max concurrent connections (`1..1024`) |
| `LLIR_QUEUE_CAP` | `256` | Max queued complete requests (`1..256`) |
| `LLIR_MAX_HDR` | `16384` | Max HTTP header bytes (`1024..65536`) |
| `LLIR_MAX_BODY` | `262144` | Max HTTP server request body (`1024..16777216`) |
| `LLIR_HTTP_MAX_BODY` | `16777216` (16 MiB) | Max HTTP client response body (`1024..268435456`) |
| `LLIR_TLS_HANDSHAKE_TIMEOUT_MS` | `5000` | Absolute TLS handshake deadline |
| `LLIR_HEADER_TIMEOUT_MS` | `5000` | Absolute header completion deadline |
| `LLIR_BODY_TIMEOUT_MS` | `15000` | Absolute body completion deadline |
| `LLIR_KEEPALIVE_TIMEOUT_MS` | `10000` | Keep-alive idle timeout |
| `LLIR_WRITE_TIMEOUT_MS` | `15000` | Response write deadline |
| `LLIR_ACCESS_LOG` | `0` | Set `1` for JSON Lines request logs to `stderr` |
| `LLIR_METRICS` | `0` | Set `1` to enable built-in `/_health` and `/_metrics` |

---

## 4. Next Roadmap (`v0.8.0` -> `v1.0.0`)

1. **Language & Stdlib (`v0.7.x` / `v0.8.0`):**
   - `Try` / `Result` structured error handling
   - `ArgCount` / `ArgGet` CLI argument accessors
   - `HttpHeader` request header lookup, `ReqId` opcode, `WSEof` / `WSPoll` exposure in syntax
   - `Struct` / typed records, `B64Enc` / `B64Dec`, `UUID`, `RespFile` (binary-safe length-aware `llir_sock_resp_n`)
2. **Production Runtime & Performance:**
   - Binary-safe response buffer (`llir_sock_resp_n` taking explicit `size_t len` instead of `strlen`)
   - `libcurl` easy-handle reuse per worker thread
   - Precompiled route table / trie instead of linear `if/else` chain
   - Graceful `SO_REUSEPORT` / supervisor handoff + 24–72h soak & RSS benchmarks vs Go/Rust/Node
   - GitHub Actions CI for Windows (`llvm-mingw`) and Linux (`gcc` + ASan/UBSan)

---

## 5. Copy-Paste Prompt for Codex

```text
You are taking over development of LLIR in `d:\Projects\APP DEV\llir`.

First, read `docs/CODEX_HANDOFF.md`, `docs/V06_STRESS_TEST_PLAN.md`, and `docs/releases/v0.6.0-stress-report.md` to understand the architecture, conventions, and verified baseline (master at 00c80dc, 88/88 tests passing on Windows and Ubuntu).

Key rules for this codebase:
1. `crates/llirc/src/rt/*.c` + `rt_prelude.h` are the single source of truth for the C11 runtime. Thin-mode binaries link against cached `libllir_rt.a` using `crates/llirc/src/runtime_fwd.h`; standalone `-c` embeds `rt_prelude.h` + `rt/*.c`. Keep both header files in sync.
2. Never use `strlen` on arbitrary request/scratch pointers inside arena promotion; use `llir_req_arena_owns` / `llir_scratch_owns`.
3. Every C change must compile cleanly with `-std=c11 -Wall -Wextra -Werror` under ASan+UBSan (`clang` on Windows, `gcc` on Linux).
4. Always run `cargo test --workspace` on Windows (and `ssh dzai "cd ~/llir && cargo test --workspace"` for Linux `epoll`/`openat2` parity) after changes.
5. Never commit personal VPS scripts or secrets to `DivyanshuxOP/llir-next`.

Next task: [INSERT YOUR TASK HERE — e.g., "Implement binary-safe llir_sock_resp_n + RespFile + ArgCount/ArgGet + Try/Result for v0.8.0" or "Run 24h soak & benchmark suite against Go/Node on dzai"].
```
