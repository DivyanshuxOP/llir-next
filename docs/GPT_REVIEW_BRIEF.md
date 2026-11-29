# LLIR v0.3.0 — Comprehensive Architecture, Security Audit & Improvement Brief (For External GPT Review)

> **Purpose of this document:** Self-contained technical brief summarizing LLIR's architecture, capabilities, memory model, recent pentest/security/leak audit findings and fixes (commit `3699441`), verification coverage, known remaining gaps, and concrete design questions for external review and recommendations.

---

## 1. GitHub Desktop Quick Publish Note

Commit `3699441` (security hardening) and `1a22cd9` (`v0.3.0` release) are already committed on local branch `master` in `d:\Projects\APP DEV\llir`, with no remote configured yet.

To push using **GitHub Desktop**:
1. Open **GitHub Desktop** -> **File** -> **Add local repository...** -> select `d:\Projects\APP DEV\llir`.
2. Click **Publish repository** in the top bar (choose repo name and Public/Private, then **Publish Repository**).
3. All commits (`1a22cd9`, `3699441`, and this brief) will upload to GitHub with no command-line Git setup needed.

---

## 2. Project Overview & Goals

**LLIR (Low-Level Intermediate Representation)** is a compact, statically type-checked, S-expression systems language and compiler (`llirc`) written in Rust that compiles directly to standalone C11 and native machine executables via `clang` (Windows) or `gcc` (Linux), with zero VM/runtime dependencies (no Python, Node, or Electron).

### Why LLIR Exists
- **AI / LLM-native density:** Minimal syntactic ambiguity (prefix S-expressions `(Op arg1 arg2 ...)`), explicit line/column compiler diagnostics, and fast feedback via `--watch`.
- **Single-binary deployment:** Produces tiny native executables (**~10–48 KB** Linux ELF, **~56 KB** Windows PE), replacing mixed Python + Flask/FastAPI + SQLite + Electron/cron stacks on small VPS/edge hosts.
- **In-process native system integrations (`dlopen` / `LoadLibraryA`):** Avoids spawning shell/CLI helper processes at runtime unless `curl`/`sqlite3` CLI fallback is explicitly needed.

### Codebase Metrics (Current `master`)
| Component | Path | Lines | Responsibility |
| --- | --- | ---: | --- |
| Parser / Lexer / AST | `crates/llir-syntax/src/parser.rs` | 438 | Tokenizer, recursive S-expression parser, `(Import ...)` resolution, cycle & traversal checks |
| Compiler / Typechecker / C11 Codegen | `crates/llirc/src/codegen.rs` | 5,736 | Fixed-point type inference, safety validation, C11 AST lowering, `clang`/`gcc` invocation, `--watch` mode |
| Embedded C11 Runtime Library | `crates/llirc/src/runtime_stdlib.h` | 6,294 | Arena + TLS bump scratch allocators, HTTP/TLS server, HTTP/WS client, SQLite, OpenCL GPU, Regex, CSV, SHA-256/HMAC, Win32/ncurses UI |
| Runtime Forward Decls | `crates/llirc/src/runtime_fwd.h` | 244 | Shared ABI/type declarations for modular builds |
| Security & Pentest Suite | `crates/llirc/tests/security_audit_tests.rs` | 617 | 29 compile-time, runtime, network smuggling, SSRF, SQLi, checksum, and ASan/UBSan stress tests |
| Feature E2E Suite | `crates/llirc/tests/v02_features_tests.rs` | 819 | 13 end-to-end feature tests (concurrent HTTP, `ServeTLS`, WebSockets, OpenCL GPU, SQLite, Regex/CSV, ASan/UBSan) |

---

## 3. Language & Runtime Capabilities (v0.3.0)

- **Core Language:** `Set`, `Fn`, `Call`, `Ret`, `If`, `While`, `For`, `Break`, `Continue`, `Arr`/`Put`/`Get` (bounds-checked), fixed/dynamic vectors (`V`, `VPush`, `VGet`, `VSet`, `VLen`), string/generic hash maps (`M`, `MSet`, `MGet`, `MHas`, `MDel`, `MKeys`), `Each`, typed `Int`/`Flt`/`Str`/`Dyn` lowering, `Fmt` / format strings, multi-file `(Import "sub/mod.llir")`.
- **Web & Networking:**
  - **Concurrent Server (`Serve` / `ServeTLS`):** Multi-threaded TCP/TLS accept loop (`poll`/`select`, capped at 32 concurrent workers with inline backpressure and `SIGINT`/`SIGTERM` drain), isolated per-route scopes, `(Route method "/users/{id}" ...)`, `ReqMethod`/`ReqPath`/`ReqBody`/`ReqQuery`/`ReqHeader`/`ReqParam`, `Resp` / `RespHdr`.
  - **HTTP/HTTPS Client (`Http` / `HttpSt`):** In-process `libcurl.so.4` (`dlopen`) on Linux and `winhttp.dll` on Windows, with subprocess `curl`/`curl.exe` fallback via `execvp`/`CreateProcessA` (never `system()`).
  - **WebSockets (`WSConnect`/`WSSend`/`WSRecv`/`WSClose`):** RFC 6455 client over plain TCP (`ws://`) and OpenSSL (`wss://` via `libssl`).
- **Data, Crypto & Persistence:**
  - **SQLite (`SQL`/`SQLExec`/`SQLChanges`/`SQLId`):** `?`-parameterized queries via in-process `libsqlite3.so.0` / `winsqlite3.dll`.
  - **JSON (`JDec`/`JEnc`/`JGet`/`JPath`):** Recursive depth-limited parser/serializer (`LLIR_JSON_MAX_DEPTH`).
  - **CSV (`CSVDec`/`CSVEnc`):** RFC-4180 parser & encoder.
  - **Regex (`RxMatch`/`RxFind`/`RxRep`):** Self-contained backtracking engine with recursion depth (`96`) and step-count (`100,000`) ReDoS limits.
  - **Crypto / Checksums:** Pure-C SHA-256 and HMAC-SHA256 (`SHA256`, `HMAC`), plus file/dir primitives (`FR`, `FW`, `FA`, `FE`, `Mkdir`, `Dir`, `KVSet`, `KVGet`).
- **Compute & Native UI:**
  - **GPU Compute:** `GPUAvailable`, `GPUInfo`, `GPUAdd`, `GPUMul`, `GPUDot`, `GPUMatMul`, `GPUKernel` via dynamic `OpenCL.dll` / `libOpenCL.so.1` with automatic C11 CPU fallback + Vulkan device probing.
  - **UI:** Native Win32 controls (`--gui`) on Windows; `dlopen` `ncursesw` interactive TUI on Linux.

---

## 4. Memory Management & Safety Model

1. **Compiler-Side Validation (`codegen.rs` + `parser.rs`):**
   - Strict identifier allowlist (`^[A-Za-z_][A-Za-z0-9_]*$`, rejecting `_`/`llir_` prefixes and C keywords).
   - Safe string escaping + `printf("%s", ...)` for all prints (no format-string bugs).
   - Compile-time IP validation on server bind addresses and arity/type checks preventing integer-to-`char*` casts.
   - `div`/`mod` zero-divisor & `INT32_MIN / -1` guards; `INT32_MIN` emitted as `(-2147483647 - 1)`.
   - Bounded parser/codegen recursion depths (`MAX_PARSE_DEPTH`, `MAX_CODEGEN_DEPTH`, `MAX_IMPORT_DEPTH`).
2. **Runtime Memory Model (`runtime_stdlib.h`):**
   - **`g_llir_arena` (`LlirArena`):** Mutex/spinlock-protected doubly-linked allocation tracker (`llir_alloc`/`llir_realloc`/`llir_free`) freed automatically via `atexit(llir_cleanup)` (or explicit `llir_cleanup()`).
   - **`g_llir_scratch` (`_Thread_local LlirScratch`):** Fast 32 KiB per-thread bump arena (with overflow arena `g_llir_scratch_overflow`) used for transient string returns, URL decode, CSV/Regex substrings, and HTTP request buffers; reset at every `While`/`For` loop tail (`llir_scratch_reset()`) and at the end of every HTTP worker (`llir_scratch_thread_cleanup()` on thread exit).

---

## 5. Security, Pentest & Leak Audit Findings + Remediations (Commits `v0.3.0` + `3699441`)

### Phase A: Baseline Hardening (Pre-v0.3, documented in `docs/security-and-memory-audit.md`)
Eliminated critical C code injection in identifiers/IPs, OS shell injection (`system()` replaced by `execvp`/`CreateProcessA`), fixed-stack buffer overflows on `Arr`, type-confusion pointer dereferences on socket/file ops, KV path traversal, and predictable temp-file `.c` clobbering.

### Phase B: Deep Defensive Audit & Pentest Fixes (Commit `3699441`)
1. **CRITICAL Build/Runtime Defect — Triplicated Regex & CSV Engine (`runtime_stdlib.h`):**
   - *Finding:* Three identical copies of `LlirRxMatchState`, `llir_rx_*`, `llir_csv_decode`, and `llir_csv_encode` existed inside `runtime_stdlib.h`, causing any program using `Rx*` or `CSV*` to fail C compilation with 16 redefinition errors (`test_v03_regex_csv_and_serve_tls_e2e`).
   - *Fix:* Deduplicated into one single clean section (`+291/-1049` lines across `runtime_stdlib.h`).
2. **SSRF & Arbitrary URL Scheme Execution (`llir_http_inproc` / `llir_http_exec_ex`):**
   - *Finding:* On Linux (`libcurl`) and CLI fallback (`curl`), `Http` allowed non-HTTP schemes (`file:///etc/passwd`, `gopher://`, `dict://`) and permitted `302` redirects (`FOLLOWLOCATION = 1L`) into dangerous protocols. Response growth also lacked an explicit ceiling.
   - *Fix:* Enforced case-insensitive `http://` / `https://` URL scheme validation upfront; configured libcurl `CURLOPT_PROTOCOLS = 3L`, `CURLOPT_REDIR_PROTOCOLS = 3L`, `CURLOPT_MAXREDIRS = 10L`; added `--proto =http,https --proto-redir =http,https --max-redirs 10` to `curl` fallback; guarded `size * nmemb` overflow and capped response bodies at 16 MiB in `llir_curl_write_cb`.
3. **Missing TLS Certificate & WebSocket Handshake Validation (`llir_ssl_ensure` / `llir_ws_connect` / `llir_ws_send` / `llir_ws_recv`):**
   - *Finding:* `llir_ssl_ensure()` loaded default CA paths without calling `SSL_CTX_set_verify(..., SSL_VERIFY_PEER, NULL)` and never checked certificate hostname/IP SANs, allowing trivial MitM on `wss://`. `llir_ws_connect` lacked `SO_RCVTIMEO`/`SO_SNDTIMEO` and only checked `strstr(hbuf, " 101 ")`, ignoring `Sec-WebSocket-Accept`. `llir_ws_send`/`llir_ws_recv` accessed `g_llir_ws[handle]` unlocked.
   - *Fix:* Enabled `SSL_VERIFY_PEER`, added `SSL_set1_host` (DNS names) + `SSL_get0_param`/`X509_VERIFY_PARAM_set1_ip_asc` (IPv4/IPv6 literals), added 30s send/recv timeouts, validated HTTP `101` status-line prefix + RFC 6455 `Sec-WebSocket-Accept` header, and guarded handle lookups under `g_llir_ws_lock`.
4. **HTTP Response Splitting (`llir_sock_resp`):**
   - *Finding:* User/dynamic `ctype` passed directly into `"Content-Type: %s\r\n"`, allowing `\r\n` header injection and potential buffer truncation when `strlen(ct) > ~180`.
   - *Fix:* Sanitized `\r`/`\n` characters (falling back to `"text/plain"`) and sized the response buffer dynamically using `blen + ctlen + 256` with overflow checks.
5. **HTTP Server Request Smuggling & Split-Packet Failure (`llir_sock_read_req` / `llir_http_parse`):**
   - *Finding:* `llir_sock_read_req` read headers with a single `recv()` call (failing when headers spanned TCP packets), checked only the first `Content-Length`, silently clamped oversized bodies to `262144` instead of rejecting, and ignored `Transfer-Encoding` — creating `CL.CL` and `CL.TE` request smuggling vectors.
   - *Fix:* Looped header `recv()` up to 16 KiB until `\r\n\r\n` or `\n\n` arrives, read complete `Content-Length` bodies (<= 256 KiB, failing cleanly on short read), and rejected duplicate `Content-Length`, any `Transfer-Encoding`, negative/non-numeric `Content-Length`, bare `\r` inside headers, or headers missing `:` with `400 Bad Request`.
6. **Multi-File `(Import ...)` Path Traversal (`crates/llir-syntax/src/parser.rs`):**
   - *Finding:* `dir.join(rel)` followed by `fs::canonicalize` allowed `(Import "../../secret.llir")` or `(Import "/etc/passwd")` to escape the project root directory.
   - *Fix:* Rejected NUL bytes, `Path::is_absolute` / `Prefix` / `RootDir` components, and enforced canonical path containment (`canon.starts_with(root_dir)`) across recursive imports.
7. **Regex Out-of-Bounds Slice Scan, SQL Comments, JSON Non-Finite Floats & GPU Overflows:**
   - *Finding:* Unclosed `[` inside groups like `"([a)"` scanned past `inner_end`/`pat_end` in `llir_rx_next_atom` and `llir_rx_find_close_paren`; SQLite CLI `?`-formatter replaced `?` inside `--` or `/* */` comments; JSON serialized IEEE `inf`/`nan` as invalid JSON literals; `llir_gpu_exec_f32` could leak `cl_program` on `err != 0`; `llir_gpu_matmul` didn't guard `m*k`/`k*n`/`m*n` overflow; `llir_exec_argv_status` / `llir_rx_rep` lacked max buffer caps.
   - *Fix:* Propagated `pat_end` across all regex class/group scanners; added SQL `--` and `/* */` state skipping + `SQLITE_TRANSIENT` text bindings; mapped `!isfinite()` to JSON `null`; fixed `rel_prog` cleanup and `SIZE_MAX` multiplication guards; capped captured process output and regex replacement growth at 16 MiB.

---

## 6. Verification Matrix (Post-Fix, Current `master`)

| Environment | Suite / Check | Outcome | Notes |
| --- | --- | --- | --- |
| **Windows 11 (`clang` 22.1.7)** | `cargo test --workspace` | **61 / 61 passed** | Includes 29 `security_audit_tests`, 13 `v02_features_tests`, CLI E2E, Codegen, Syntax tests |
| **Windows 11 (`clang`)** | `-std=c11 -Wall -Wextra -Wno-unused-function -Werror -fsanitize=address,undefined` | **Passed** | Zero sanitizer hits, `g_llir_arena.alloc_count == 0` after `llir_cleanup()` |
| **Ubuntu `dzai` (`gcc` 11.4.0)** | `cargo test --workspace` | **61 / 61 passed** | Exercises `libcurl`, `libssl` TLS, `ServeTLS` HTTPS E2E, `libsqlite3`, POSIX `poll` HTTP router |
| **Ubuntu `dzai` (`gcc`)** | `-std=c11 -Wall -Wextra -Wno-unused-function -Werror -fsanitize=address,undefined` (with LSan) | **Passed** | Zero ASan/UBSan/LeakSanitizer findings under ReDoS, CSV, JSON, DynVec/DynMap stress |
| **Release Install** | `install.ps1` (Win) & `./install.sh` (Linux) | **Installed** | `llirc 0.3.0` on both Windows & Ubuntu |
| **Valgrind (`dzai`)** | `valgrind --leak-check=full` | **Not Run** | `valgrind` package not installed on `dzai` (covered by GCC ASan+LSan+UBSan) |

---

## 7. Known Remaining Gaps & Tradeoffs (Candidates for v0.4 Hardening)

Please analyze these specifically when giving recommendations:

1. **Arena Retention Inside Long-Running Daemons (`Serve` / `ServeTLS`):**
   - `llir_scratch_reset()` clears per-request transient strings at the end of every HTTP request, which keeps transient memory flat.
   - **Gap:** Heap objects allocated via `llir_alloc()` (`JDec` AST maps/vectors, `CSVDec` tables, `M`/`V`) inside a route handler stay in global `g_llir_arena` until process shutdown unless explicitly freed. Long-running servers parsing JSON (`JDec`) on every request will grow `g_llir_arena` monotonically over millions of requests!
   - **Needed design:** Per-request sub-arena / scoped `LlirArena*` active during worker execution (or arena mark/rewind per request), while keeping global/long-lived structures separate.
2. **SSRF Against Internal/Private IPs & Cloud Metadata (`169.254.169.254`, RFC 1918, `127.0.0.0/8`):**
   - Protocol-level SSRF (`file://`, `gopher://`) is now blocked, while IP-level loopback/private access remains enabled so local microservice calls (`http://127.0.0.1:...`) work by default.
   - **Question:** Should LLIR provide an opt-in `--block-private-net` compile/runtime flag or DNS-pinning hook against DNS-rebinding & cloud metadata SSRF?
3. **WebSocket Client Dynamic Nonce (`llir_ws_connect`):**
   - Currently sends a static RFC 6455 sample `Sec-WebSocket-Key` (`"dGhlIHNhbXBsZSBub25jZQ=="`) and checks `"s3pPLMBiTxaQ9kYGzzhZRbK+xOo="`. Real servers work fine, though randomizing a 16-byte CSPRNG nonce (`BCryptGenRandom` / `getrandom`) + tiny built-in SHA-1 + Base64 verify would harden RFC 6455 compliance. Also live `wss://` positive/negative (bad CN / untrusted CA) tests should be added.
4. **Concurrency & Scaling in `Serve` (`llir_sock_serve_run`):**
   - Spawns a detached OS thread per connection up to 32 active workers, with inline fallback under backpressure and HTTP `Connection: close` only.
   - Missing: HTTP keep-alive connection reuse, configurable thread pool / `epoll`+`kqueue`+IOCP event loop, and mutex/concurrent safety when a `LlirWsConn` handle is shared across two threads simultaneously while one calls `WSClose`.
5. **Untrusted LLIR Sandboxing vs Scripting Power (`Sh`, `FW`, `FR`, `Mkdir`, `GPUKernel`):**
   - `Sh` intentionally executes external processes (safely without `/bin/sh` via `execvp`/`CreateProcessA`), and file/GPU opcodes allow general host filesystem & OpenCL driver access. If LLIR compiles LLM-generated code from untrusted prompts, a capability profile (e.g., `--cap=net,sqlite` / read-only FS / disabled `Sh` & `GPUKernel`) would prevent misuse.
6. **Compile Speed Pipeline (`clang` / `gcc` Subprocess vs Direct Backend):**
   - Emitting C11 + invoking `gcc`/`clang` gives full C optimization (`-O2`) and sanitizer access, at the cost of ~150–600ms external compiler startup latency per build (`cargo test`/CLI `run`). Evaluating TCC (`libtcc`), QBE, or precompiled `libruntime.a` linking (`RUNTIME_STDLIB_H` split from user C) could push `llirc run` / `--watch` incremental builds under ~20–50ms.

---

## 8. Suggested Questions to Ask GPT ("Prompt Seed")

Copy/paste this alongside the document when asking GPT for recommendations:

> *Here is the complete architecture and security/leak audit brief for LLIR v0.3.0. Based on Sections 4–7:*
> 1. *What is the cleanest C11 design for fixing the per-request `llir_alloc()` accumulation inside `Serve`/`ServeTLS` (Goal: zero per-request memory growth with zero GC pause bugs or dangling pointers into global state)?*
> 2. *Which network, concurrency, or parser edge cases remain exploitable in HTTP/1.1 (`Serve`), WebSockets (`WS*`), or SQLite fallback (`SQL`), and how should we test them automatically?*
> 3. *How would you split `runtime_stdlib.h` into a precompiled static library (`libllir_rt.a`) vs user code to cut `llirc` compile times below 50ms while preserving tiny binary sizes (~30–50 KB) and ASan/UBSan compatibility?*
> 4. *What prioritized roadmap (P0 -> P1 -> P2) makes LLIR v0.4.0 production-hardened for public VPS server workloads and LLM-generated micro-apps?*
