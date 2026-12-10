# LLIR Engineering Handoff for Codex

**Repository:** LLIR source repository
**Snapshot note:** This handoff records v1.0 development as of 2026-12-03. Branch, commit, worktree, and release state may have changed; inspect Git and hosted CI before relying on them.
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
  - **Memory domains:** Global arena (`g_llir_arena` protected by OS mutex `CRITICAL_SECTION`/`pthread_mutex_t`), request slab arena (`LlirReqSlab`/`LlirReqArena`, 16 KiB init / 64 KiB growth / 32 KiB large threshold / 2 MiB default `LLIR_REQ_MEMORY_LIMIT`, `LLIR_SLAB_MAGIC`), and thread-local scratch arena (`g_llir_scratch`). Safe standalone `While`/`For`/`Loop` statements in `main` whose non-primitive variables do not escape or carry across iterations use loop-scoped slab reclamation (`llir_req_arena_enter` / `llir_req_arena_reset` / `llir_req_arena_leave`).
  - **Ownership promotion:** `llir_val_promote_global` automatically deep-copies request/scratch strings, vectors, and maps on `llir_map_set`, `llir_dynvec_push`, `llir_dynvec_set`, `llir_dynmap_set`.
  - **Filesystem sandbox:** rooted `FR`/`FW`/`FA`, `FE`, `Mkdir`, and `Dir` use Windows verified handle walks or POSIX root-relative `openat2`/`openat` operations. Rooted metadata and file operations reject symlink/reparse-point components. This intentionally changes Linux metadata behavior: in-root symlinks that older `FE`/`Mkdir`/`Dir` followed are now rejected; unrooted operations retain host behavior.
  - **POSIX filesystem limit:** directory FDs anchor operations to the opened directory object and stop symlink/path substitution, but do not prevent an actor with write permission from renaming that directory or the configured root outside the root while an operation is in flight. Treat the root and its ancestors as trusted against concurrent rename; the operation is otherwise relative to the opened root inode.
  - **Windows filesystem containment:** verified root and descendant directory handles are held without `FILE_SHARE_DELETE` through each operation. Sandboxed file leaves are opened relative to the verified parent handle with `NtCreateFile` and `FILE_OPEN_REPARSE_POINT`, then checked before read/truncate/use; if the native relative-open entry point is unavailable, the open fails closed. `Dir` enumerates through its verified directory handle. Junction-swap regressions cover file and metadata operations. The configured root's ancestors are outside this handle walk and must be trusted against concurrent rename/replacement.
  - **Thread pool:** `g_llir_threads[256]` (`LlirThreadSlot` with `llir_thread_reap_finished`).
- `crates/llirc/src/rt/rt_net_sql.c`:
  - **Event-driven HTTP/TLS server (`LlirEvServer`):**
    - `LlirConnState`: `FREE`, `TLS_HANDSHAKE`, `READING_HEADERS`, `READING_BODY`, `QUEUED`, `WRITING`, `KEEPALIVE`.
    - `llir_sock_serve_run` / `llir_sock_serve_run_tls` -> `llir_sock_serve_run_ev_ex` (Linux level-triggered `epoll` + `pipe` wakeup; Windows multi-threaded **IOCP** `CreateIoCompletionPort` for plain HTTP with `LLIR_WIN_IOCP=0` fallback to `WSAPoll`, and `WSAPoll` for TLS). Plain-HTTP `Serve` registers a compiler-generated `LlirServeFastHandler` (`llir_sock_serve_set_fast_handler`) that runs compiler-proven nonblocking routes inline on the event loop / IOCP worker (`LLIR_EV_FAST_PATH=0` disables) and returns `0` to fall back to the bounded blocking-worker queue for routes using `SQL`, `Http`, `Sh`, `Sleep`, file I/O, or loops. `LLIR_SERVE_WORKERS` selects 1..64 workers (default 16). On Windows, `llir_sleep` uses a high-resolution waitable timer when supported, with `Sleep` fallback. IOCP shutdown cancels pending receives, cancels remaining I/O at its grace deadline, and waits for overlapped completions before releasing connection buffers. Legacy blocking fallback via `LLIR_LEGACY_SERVE=1`.
    - Shared header validator `llir_http_validate_headers` (rejects `Transfer-Encoding`, duplicate `Content-Length`, duplicate `Origin:`, enforces `LLIR_ALLOWED_ORIGIN` and `LLIR_REQUIRE_ORIGIN=1`).
    - Thread-local response capture (`g_llir_tls_resp_capture`) and request context (`g_llir_tls_ev_req`, `g_llir_tls_req_id`).
    - Built-in observability: `X-Request-Id`, `LLIR_ACCESS_LOG=1` (JSON Lines to `stderr`), `LLIR_METRICS=1` (`/_health`, `/_metrics`).
  - **HTTP client (`llir_http_exec_ex`):** SSRF private-net blocking, `libcurl` (`dlopen`) on Linux, `WinHTTP` (`LoadLibraryA`) on Windows, `llir_http_max_body()` (`LLIR_HTTP_MAX_BODY`, default 16 MiB).
  - **WebSocket client (`LlirWsConn`):** `LLIR_MAX_WS=128`, per-connection `io_lock`, `closing`/`busy` refcount. Language opcodes `(WSPoll ws timeout_ms)` return `1` for readable, `0` for timeout, `-1` for terminal/error; `(WSEof ws)` reports an observed peer close/disconnect.
  - **SQLite:** Dynamic `sqlite3` loader + parameterized queries.
- `crates/llirc/src/rt/rt_regex_csv.c`, `crates/llirc/src/rt/rt_gpu.c`, `crates/llirc/src/rt/rt_ui.c`: Regex/CSV, OpenCL GPU, and Win32/GTK UI modules.

### Tests & Documentation
- `crates/llirc/tests/security_audit_tests.rs`: security, ASan+UBSan C-harness, sandbox, stress/edge-case, observability, and v1.0 regression tests.
- `crates/llirc/tests/v02_features_tests.rs`: end-to-end feature tests for router, TLS, WebSocket, SQLite, OpenCL, and examples.
- Dedicated v1.0 suites: `route_dispatch_tests.rs` (3), `uuid_tests.rs` (3), `base64_tests.rs` (4), `result_tests.rs` (3), and `struct_tests.rs` (8).
- `crates/llirc/tests/codegen_tests.rs` (9), `cli_e2e_tests.rs` (5), `parser_tests.rs` (4), `ast_tests.rs` (1).
- `docs/V06_STRESS_TEST_PLAN.md`: v0.6.0 stress test matrix and release gates.
- `docs/releases/v0.6.0-stress-report.md`: Verified Windows & Ubuntu test/sanitizer baseline.
- `docs/llir-v0.2-spec.md`: Language specification.

---

## 2. Environment, Build & Test Commands

### Windows (Windows 11, `llvm-mingw` `clang` + `lld`)
```powershell
cd <repository-directory>
cargo test --workspace
powershell -ExecutionPolicy Bypass -File .\install.ps1
```

### Linux (Ubuntu, GCC)
```bash
cd ~/llir && cargo test --workspace
cd ~/llir && bash ./install.sh
```

**Latest Verified Results (at commit `00c80dc`):**
- Windows: **88/88 passed**
- Ubuntu: **88/88 passed**
- Install scripts place binaries under the user-local bin directory by default.

**Prior v1.0 verification snapshot (2026-12-01; based on `9442d40`, before the follow-ups below):**
- Windows `cargo test --workspace -- --test-threads=4`: **111/111 passed**.
- Ubuntu 24.04 in local WSL, `cargo test --workspace --locked -- --test-threads=4`: **111/111 passed**.
- Uncapped test parallelism hung five Windows socket-server tests and caused five Linux tests to miss server startup; four-thread runs pass on both platforms. Both CI jobs now use the verified four-thread cap.
- `cargo fmt --all -- --check` and `git diff --check`: passed.
- The `FE`/`Mkdir`/`Dir` filesystem metadata operations now use rooted handle/FD-based helpers. Swap tests passed on Windows and Linux; Linux covers both `openat2` and the forced `openat` fallback. A Windows root-ancestor swap probe also confirms the rename is denied while the root handle is held and creates no outside objects.
- These results apply only to that snapshot; no commit, push, or release was made.

**Current v1.0 worktree verification snapshot (2026-12-02; uncommitted, no push/release):**
- The pre-ingress-growth-hardening workspace snapshot after the TLS readiness-dispatch change passed Windows **144/144** and Ubuntu 24.04 WSL **144/144**. The Linux-only `test_v10_tls_nonblocking_write_retries_on_reported_direction` forces both OpenSSL `WANT_READ` and `WANT_WRITE`, observes the matching `epoll` readiness, and verifies the write resumes; its C harness uses `-std=c11 -Wall -Wextra -Werror -fsanitize=address,undefined`. Windows compiles and tests the `WSAPoll` path through the full suite; the forced readiness harness is Linux-only.
- Both workspace runs include the security, parsing, networking, Struct, Result, UUID, Base64, route-dispatch, and runtime-queue regressions; C harnesses compiled with strict warnings and ASan+UBSan where the suites specify them.
- `cargo fmt --all -- --check` and `git diff --check`: passed. Git reports only line-ending conversion advisories; no whitespace errors.
- These are local verification results for the current worktree, not hosted CI results. No commit, push, or release was made.
- Final v1.0.0 workspace verification after ingress/response realloc-peak accounting and package version bump passed Windows **146/146** with `cargo test --workspace --locked --target-dir target_v1_final -- --test-threads=4` and Ubuntu 24.04 WSL **146/146** with `cargo test --workspace --locked --target-dir target_v1_final_linux -- --test-threads=4`; `cargo fmt --all -- --check` passed. The experimental timeout-scan code and its test-only counter remain absent from the runtime and tests. No commit, push, or release was made.
- Follow-up security verification added cumulative imported-source-byte coverage, charged static HTTP error responses to the aggregate response budget, and made rooted `Mkdir` reject existing regular files while remaining idempotent for directories. Windows passed **149/149** with `cargo test --workspace --locked --target-dir target_v1_round2 -- --test-threads=4`; Ubuntu 24.04 WSL passed **149/149** with `cargo test --workspace --locked --target-dir target_v1_round2_linux -- --test-threads=4`. The dedicated response-budget C harness passed with `-std=c11 -Wall -Wextra -Werror -fsanitize=address,undefined` on both platforms; the rooted filesystem C harnesses also passed under the same strict sanitizer settings. `cargo fmt --all -- --check`, strict all-target Clippy, and `git diff --check` passed. No commit, push, or release was made.
- Both ingress and response buffer growth reserve the full replacement capacity while the old buffer remains charged, covering a possible moving-`realloc` peak. The new ingress and response peak tests passed on Windows and Linux; the response test verifies the server closes without emitting a partial 200 when the peak exceeds `LLIR_RESP_BUFFER_MAX`.
- Both workspace crates now declare version `1.0.0`, and `test_cli_version_flag` checks the version output. Optimized release builds passed on Windows and Ubuntu 24.04 WSL using `cargo build --release --locked -p llirc`; both report `llirc 1.0.0`. Each release binary compiled and ran a native smoke program that printed `release-smoke-ok`. Artifacts are isolated under ignored `target_v1_release_win` and `target_v1_release_linux` directories.
- `cargo audit` v0.23.0 loaded 1,596 RustSec advisories and reported no vulnerable packages. `Cargo.lock` contains only the two LLIR workspace crates, with no third-party crate packages (2026-12-02). The audit tool was installed in the user's Cargo toolchain; no project dependency was added.
- The HTTP worker path now skips metrics atomics and latency timing when both metrics and access logging are disabled. For plain HTTP, it attempts the first response write before registering `EPOLLOUT`, then registers on would-block. TLS event writes now record whether OpenSSL requested read or write readiness; the `epoll` and poll/WSAPoll dispatchers retry on that direction. A Linux ASan+UBSan harness covers both retry directions. A Linux `strace` sample fell from 4,203 to 3,153 `epoll_ctl` calls for about 1,050 requests. A single untraced 10-second `wrk` run at 4 threads / 32 connections measured LLIR at 7,281 req/s before and 7,365 req/s after; that difference is too small to claim a throughput gain.
- Exploratory local WSL `wrk 4.1.0` comparison used the same fixed `200 OK`/`text/plain`/`ok` route, 4 threads, 32 connections, `Connection: close`, and one 10-second run per server. Results: LLIR 7,365 req/s, Go 1.22.2 13,357, Node 18.19.1 9,384, Rust 1.100.1 10,029. This is a short local microbenchmark, not a release-grade matched benchmark; the Go/Rust/Node RSS comparison and repeated runs remain outstanding.
- A follow-up built LLIR from the current source and ran three more 10-second WSL cycles with the same route and `wrk` settings. Per-cycle req/s (LLIR / Go / Node / Rust): 5,876 / 8,951 / 5,302 / 6,609; 5,585 / 10,431 / 6,904 / 5,980; 6,110 / 10,702 / 5,814 / 6,810. Medians were 5,876 / 10,431 / 5,814 / 6,609 req/s. Results had large outliers: several nominal 10-second runs reported 11.19 seconds and p99 latency spikes near or above one second. Treat this as noisy exploratory evidence, not a reliable ranking or release benchmark; RSS was not captured.
- A read-only hot-path review identified LLIR's per-request `malloc` + `memcpy` in `llir_ev_enqueue_work` and queue synchronization as likely contributors to close-connection overhead. Buffer ownership transfer for complete requests is now implemented and regression-tested; its throughput effect remains unproven by the noisy samples above. The fixed 16-worker pool may also oversubscribe small hosts and remains an unmeasured optimization candidate.
- `llir_ev_enqueue_work` now transfers `c->in_buf` directly into the queue item when the request consumes the complete buffer; requests with a pipelined remainder retain the prior allocate/copy/memmove behavior. It extracts request IDs before acquiring the queue mutex and copies the short ID while locked. `runtime_queue_tests.rs` forces the extra allocation to fail and confirms the complete-request path queues the same buffer without allocation, preserves the supplied request ID, keeps the pipeline-copy behavior, and frees a transferred buffer when the queue is full. The strict C11 ASan+UBSan harness and both full workspace suites pass. Three post-change WSL benchmark cycles measured LLIR at 4,886 / 4,789 / 4,104 req/s (median 4,789), Go at 6,965 / 8,528 / 8,645 (median 8,528), Node at 4,330 / 4,773 / 5,020 (median 4,773), and Rust at 5,319 / 6,309 / 6,219 (median 6,219). All servers scored lower than in the prior three-cycle run, with repeated p99 spikes around 0.9 seconds and several 11-second actual durations. The benchmark therefore does **not** demonstrate a throughput gain; the allocation reduction and shorter queue critical section are code-level improvements, but their throughput effect is unmeasured. No RSS samples were collected.
- The event server now accounts request-input capacities across active connections and queued worker buffers with an atomic aggregate budget. `LLIR_INGRESS_BUFFER_MAX` defaults to 64 MiB and accepts 4 KiB–1 GiB; an allocation that would exceed it receives 503, and capacity is released on connection close, worker completion, queue rejection, or shutdown. Complete-buffer transfers keep the existing charge; pipelined request copies reserve a separate charge. Buffer growth reserves the full replacement capacity while the old buffer is still charged, covering a moving `realloc` peak; growth can receive 503 when that temporary peak exceeds the budget even if the final buffer alone would fit. `test_v10_ingress_buffer_budget_rejects_growth_and_recovers` covers cross-connection rejection/recovery, and `test_v10_ingress_budget_counts_old_and_new_buffers_during_growth` covers realloc-peak accounting. This bounds requested buffer capacities, not allocator metadata.
- A more controlled paired A/B rebuilt the baseline variant from the current sources with only the request-buffer transfer reverted, copied both binaries to WSL's local filesystem, pinned server CPUs 0–3 and `wrk` CPUs 4–7, then alternated five 10-second runs per variant (`wrk 4.1.0`, 4 threads, 32 connections, `Connection: close`). Baseline throughput runs were 7,491 / 6,447 / 6,422 / 6,359 / 5,729 req/s (median 6,422); optimized runs were 7,075 / 6,507 / 5,913 / 6,719 / 6,585 (median 6,585). Median paired change was +0.9%, too small to distinguish from observed run-to-run variance. Two runs still had ~0.8–1.0 second p99 stalls and ran longer than 10 seconds. The allocation-count regression proves the copy is removed, but these measurements do not prove a throughput improvement; RSS was not captured.
- A corrected 2026-12-02 WSL comparison against Go 1.22.2, Node 18.19.1, and Rust 1.100.1 matched `X-Request-Id`, response body, and the 64-request keep-alive lifetime. Socket-level checks verified all 64 responses for each implementation. Three 10-second rounds per mode used four `wrk` threads / 32 connections, with server/load/sampler CPU sets separated. Keep-alive median throughput (LLIR / Go / Node / Rust): 20,583 / 29,214 / 21,743 / 34,947 req/s; median peak RSS: 2.50 / 12.23 / 90.62 / 2.50 MiB. Connection-close median throughput: 5,138 / 8,067 / 4,823 / 6,356 req/s. LLIR uses little memory, but these samples do not establish a throughput advantage. One-second p99 stalls moved between implementations, leaving tail-latency comparison inconclusive. Full results and the event-arena A/B are recorded at [`docs/performance/v1.0-matched-http-benchmark-2026-12-02.md`](performance/v1.0-matched-http-benchmark-2026-12-02.md); the arena A/B itself was inconsistent and shows no established throughput gain. The first cross-server run used mismatched headers/lifetimes and is superseded at [`docs/performance/v1.0-short-http-benchmark-2026-12-02.md`](performance/v1.0-short-http-benchmark-2026-12-02.md). A hot-path review also flagged response-buffer allocation plus per-response environment parsing and completion-queue locks as profiling candidates.
- The owner stopped the short local soak after about 9 minutes and explicitly requested no further soak. The last checkpoint showed 2.12 MiB RSS and 8 FDs; the run ended without a final summary and **does not count as a soak pass**. The historical 24–72 hour soak gate is unverified and explicitly excluded from the current work per the owner's instruction.
- Connection-churn probe [`scripts/stress_http_churn.py`](../scripts/stress_http_churn.py) ran on 2026-12-01 against a fixed `200 OK` route. It supports bounded concurrency and samples process resources every 50 ms. Serial run (500 warmup + 5,000 fresh connections): Windows post-warmup 5.89 MiB working set / 126 handles, final 5.92 MiB / 126 handles, p99 17.171 ms; Ubuntu 24.04 WSL post-warmup and final 2.12 MiB RSS / 8 FDs, p99 2.152 ms. Concurrent run (500 warmup + 5,000 fresh connections at concurrency 128): Windows post-warmup 5.48 MiB / 120 handles, peak 6.02 MiB / 248 handles, final 5.88 MiB / 120 handles, 2,816 requests/s and p99 59.693 ms; Ubuntu 24.04 WSL post-warmup and final 2.00 MiB / 8 FDs, peak 2.00 MiB / 41 FDs, 2,251 requests/s and p99 39.621 ms. Both concurrent runs passed the probe's 16 MiB end-growth and 16-handle/FD end-growth thresholds. These are short local `Connection: close` resource probes; the owner explicitly excluded long-duration soak testing from the current work.
- The follow-up changes include `Try`/`Result`, lazy empty-vector storage, cached BCrypt initialization, Linux `getrandom`, checked request-to-global value promotion, safe event-server worker shutdown, opt-in Linux `LLIR_REUSEPORT=1`, shared standalone/thin Win32 UI lifecycle and thread manager, defined wrapping behavior for 32-bit integer arithmetic, raw socket errors, SIGPIPE-safe POSIX sends, accept backoff, an arena mutex fast path, and explicit thread-creation errors. Struct hardening rejects unsafe worker launches and promoted-global shadowing, prevents typed Struct pointers from escaping through `Dyn`, freezes promoted globals safely, checks shared ownership before same-pointer assignment, and copies borrowed Struct string fields. The event server now transfers complete request buffers to workers without an extra allocation/copy when no pipelined bytes remain; pipelined requests retain the copy path. Input hardening adds fixed-width control-character escapes, URL-target limits, cumulative parser source/token budgets, bounded file reads, and a no-span parse path. Network filtering adds IPv4/IPv6 special-range checks and synthesized-IPv6 DNS protection. The curl fallback now passes bodies with `--data-raw` so leading `@` cannot read a local file, and WinHTTP/WinSQLite load from System32 only. Windows WinHTTP now enforces a monotonic total request deadline during send, response, and body reads. Lazy WinHTTP, SQLite, OpenSSL, OpenCL, and Vulkan initialization now uses `InitOnceExecuteOnce` on Windows or `pthread_once` on POSIX; a 32-thread ASan+UBSan regression verifies initialization executes once. The local-server regression tests use synchronized ephemeral-port selection, verify server readiness, and check for early child-process exit. These changes are covered by the current cross-platform workspace runs above.
- A Linux `SO_REUSEPORT` handoff smoke check passed on 2026-12-02: two LLIR listeners bound the same port concurrently, 100 requests succeeded during overlap, the old process exited after `SIGTERM`, and 100 more requests succeeded on the replacement-only listener. A bounded 30-second event-server profile captured 726 CPU-clock samples with zero loss; it remains directional because stacks are partly unresolved and tail latency was noisy. Queue batching and per-request observability-flag caching both failed to demonstrate repeatable performance gains and were reverted. No maximum-throughput claim is supported; details are in the matched benchmark report.
- A temporary completion-queue batch-pop candidate reduced mutex acquisitions but did not produce a repeatable performance gain in paired WSL A/B runs and was reverted. In the 10-second pass, keep-alive medians were 19,344 vs. 19,501 req/s and connection-close medians were identical at 6,058 req/s; 0.9-second p99 spikes moved between variants. See the completion-queue section of the matched benchmark report. Do not treat the earlier 5-second connection-close improvement as a win.
- A bounded epoll event-mask cache experiment compiled a matched baseline and candidate from the same current v1.0 worktree snapshot, differing only in the cache delta. The strict C11 `-Wall -Wextra -Werror` ASan+UBSan harness passed same-mask skip, changed-mask update, failed-MOD retry, DEL reset, and slot-reuse cases. Three 10-second WSL pairs per mode showed **zero skipped `EPOLL_CTL_MOD` calls** on candidate traffic. Keep-alive median throughput was 23,635 vs. 24,512 req/s (baseline/candidate), while median CPU rose from 0.93 to 1.04 cores; connection-close median throughput was 6,993 vs. 6,828 req/s and CPU rose from 0.36 to 0.38 cores. Ranges overlapped and no same-mask update was observed, so the candidate was reverted. Raw outputs remain in ignored `target_v1_bench/results_epoll_cache_ab`; this is evidence against keeping this optimization for the sampled workload, not a general performance verdict.
- Web framework research is recorded in [`docs/llir-web-framework-background.md`](llir-web-framework-background.md). The recommendation is to keep transport, routing, limits, and filesystem safety in the core and develop templates/forms/sessions/middleware as an optional LLIR source library; this is future work and is not a v1.0 rollout gate.
- Local quality-gate results recorded on 2026-12-02: Windows and Ubuntu 24.04 WSL workspace suites each passed **149/149** (`--locked --test-threads=4`), strict all-target Clippy passed, and `cargo fmt --all -- --check` passed. These are historical local results, not hosted CI results.
- IOCP shutdown follow-up (2026-12-03): `test_v10_iocp_shutdown_cancels_pending_partial_header_receive` failed before the fix and passed with a Windows strict C11 ASan+UBSan harness. The post-change local rerun passed Windows **153/153** and Ubuntu 24.04 WSL **152/152**; formatting, strict all-target Clippy, and `git diff --check` passed. These are historical local results.
- Release-gate status at the 2026-12-03 snapshot: the first hosted GitHub Actions green run was pending; operational acceptance of the documented POSIX root/ancestor concurrent-rename limitation and the performance target decision were also pending. Check current Actions and deployment requirements before treating these as open or closed. No further performance change had shown a repeatable gain. The owner explicitly declined a soak; do not run one or count it as a pending task.

---

## 3. Runtime Environment Variables Reference

`LLIR_SQL_REUSE_READ_DB` optionally names one stable, absolute SQLite database path. An event HTTP worker can retain one read-only connection for `SQL` queries that only read the main database, and caches up to 16 prepared statements per worker thread via a bounded LRU (`LLIR_SQL_STMT_CACHE=0` disables statement caching). Unmatched paths, other SQL operations, and `SQLExec` use fresh connections. Restart workers if the database file is replaced. Worker shutdown closes the retained connection and finalizes cached statements.

| Variable | Default | Purpose |
|---|---|---|
| `LLIR_SQL_REUSE_READ_DB` | unset | Path to SQLite DB for per-worker read-only connection reuse |
| `LLIR_SQL_STMT_CACHE` | `1` | Set `0` to disable 16-entry per-worker SQLite prepared-statement LRU cache |
| `LLIR_EV_FAST_PATH` | `1` | Set `0` to disable inline event-loop execution for nonblocking plain-HTTP routes |
| `LLIR_WIN_IOCP` | `1` | Windows only; set `0` to fall back from IOCP to `WSAPoll` for plain-HTTP `Serve` |
| `LLIR_SERVE_WORKERS` | `16` | Blocking handler worker count for event and legacy servers (`1..64`) |
| `LLIR_REQ_MEMORY_LIMIT` | `2097152` (2 MiB) | Per-request slab arena cap |
| `LLIR_FS_ROOT` | unset | Runtime filesystem sandbox root (also settable via `--fs-root`) |
| `LLIR_ALLOWED_ORIGIN` | unset | Exact `Origin` allowlist for HTTP server |
| `LLIR_REQUIRE_ORIGIN` | `0` | Set `1` to reject requests missing `Origin` |
| `LLIR_LEGACY_SERVE` | `0` | Set `1` to force legacy blocking thread-per-connection server |
| `LLIR_REUSEPORT` | `0` | Linux only; set exactly `1` to enable `SO_REUSEPORT` before server bind for rolling listener handoff |
| `LLIR_MAX_CONNS` | `1024` | Max concurrent connections (`1..1024`) |
| `LLIR_QUEUE_CAP` | `256` | Max queued complete requests (`1..256`) |
| `LLIR_MAX_HDR` | `16384` | Max HTTP header bytes (`1024..65536`) |
| `LLIR_MAX_BODY` | `262144` | Max HTTP server request body (`1024..16777216`) |
| `LLIR_INGRESS_BUFFER_MAX` | `67108864` (64 MiB) | Aggregate cap for active event-server input-buffer capacities and queued raw request buffers (`4096..1073741824`); allocations beyond the cap receive HTTP 503 |
| `LLIR_RESP_FILE_MAX` | `16777216` (16 MiB) | Max binary file size returned by `(RespFile path)` (`1024..268435456`) |
| `LLIR_RESP_BUFFER_MAX` | `67108864` (64 MiB) | Process-wide memory cap for live response capture and `(RespFile ...)` buffers in event and legacy serve modes (`1024..1073741824`); capture realloc growth counts the full old-plus-new peak |
| `LLIR_HTTP_MAX_BODY` | `16777216` (16 MiB) | Max HTTP client response body (`1024..268435456`) |
| `LLIR_TLS_HANDSHAKE_TIMEOUT_MS` | `5000` | Absolute TLS handshake deadline |
| `LLIR_HEADER_TIMEOUT_MS` | `5000` | Absolute header completion deadline |
| `LLIR_BODY_TIMEOUT_MS` | `15000` | Absolute body completion deadline |
| `LLIR_KEEPALIVE_TIMEOUT_MS` | `10000` | Keep-alive idle timeout |
| `LLIR_WRITE_TIMEOUT_MS` | `15000` | Response write deadline |
| `LLIR_ACCESS_LOG` | `0` | Set `1` for JSON Lines request logs to `stderr` |
| `LLIR_METRICS` | `0` | Set `1` to enable built-in `/_health` and `/_metrics` |
| `LLIR_GPU_MATMUL` | `auto` | Set `cpu` to force the native tiled CPU path for matrix-multiplication A/B benchmarks |
| `LLIR_GPU_MATMUL_MIN_OPS` | `1073741824` | Minimum `m*k*n` operations before attempting OpenCL; set per workload/device to tune the crossover |
| `LLIR_GPU_BENCH` | `0` | Set `1` to print the actual matrix execution backend and fallback reason |
| `LLIR_SDL3_BENCH` | `0` | Set `1` to print SDL driver/renderer identity and measured frame-loop statistics |

---

## 4. Direct-to-v1.0.0 Roadmap (skip the v0.9.0 milestone)

1. **Language & Stdlib (direct to `v1.0.0`):**
   - [x] `Try` / `Result` structured error handling (Windows and Ubuntu workspace suites pass)
   - [x] `ArgCount` / `ArgGet` CLI argument accessors
   - [x] `HttpHeader` request header lookup, `ReqId` opcode, `WSEof` / `WSPoll` exposure in syntax
   - [x] `Struct` / typed records (Windows and Ubuntu workspace suites pass): primitive `Int`/`Flt`/`Str` fields, typed `New`/`Field`/`FieldSet`, typed function parameters and returns, 256-field cap, request-safe field ownership. Request-owned strings are reused, and same-pointer Str assignment avoids allocation. Statically known nested Struct values and direct Struct-to-`Dyn` boxing are rejected so request-owned records cannot escape through dynamic assignments, function arguments, or returns; JSON encoding of dynamic values containing Structs fails with `Err` and an empty string. Request-lifetime Structs cannot be assigned to promoted globals; request workers cannot mutate shared Structs, and promoted typed globals freeze before `Thread`/`Serve` concurrency starts.
   - [x] `B64Enc` / `B64Dec` strict RFC 4648 text conversion; rejects noncanonical, NUL, and invalid UTF-8 payloads
   - [x] `UUID` v4 from the OS CSPRNG with fail-closed errors; Windows loads BCrypt from System32
   - [x] `RespFile` using binary-safe length-aware `llir_sock_resp_n`
   - [x] `EqSCT` constant-time content comparison for fixed-length digest/MAC strings
2. **Production Runtime & Performance:**
   - [x] Binary-safe response buffer (`llir_sock_resp_n` taking explicit `size_t len` instead of `strlen`)
   - [x] `libcurl` easy-handle reuse per worker thread
   - [x] Bound aggregate live event-server response memory with `LLIR_RESP_BUFFER_MAX`
   - [x] Precompiled route trie for contiguous static route runs; correctness tests pass. The existing timing harness compares route matching alone with a full generated worker invocation, so its reported 2.24x–2.51x is not a valid performance comparison and must not be used as a speedup claim.
   - [x] Lazy empty dynamic-vector storage and lower-overhead OS CSPRNG calls; regression tests pass, comparative performance measurements pending
   - [x] Incremental runtime cache hashing avoids full-module temporary key strings while preserving cache keys
   - [x] Event-server drain closes its listener immediately and waits for all workers before freeing shared state
   - [x] Opt-in Linux `SO_REUSEPORT` listener binding for externally supervised rolling handoff
   - [x] WSS trust and hostname verification fail closed; WebSocket nonce/mask generation uses the OS CSPRNG and fails closed
   - [x] Windows `LLIR_BLOCK_PRIVATE_NET` curl fallback pins DNS, disables curl config/proxies, and does not follow redirects
   - [x] Rooted `FR`/`FW`/`FA`, `FE`, `Mkdir`, and `Dir` use handle/FD-based containment; Windows junction and Linux symlink swap tests cover `FE`/`Mkdir`/`Dir`
   - [x] Rooted filesystem symlinks are rejected; Linux in-root metadata symlink following is intentionally no longer supported
   - [ ] POSIX deployments must protect the configured root and its ancestors from hostile concurrent renames; file descriptors cannot prevent an opened directory inode from being moved outside the root
   - [x] Validate graceful Linux `SO_REUSEPORT` overlap and supervisor handoff with 200 successful requests across old-process drain and replacement-only phases
   - [x] Profile the event-server CPU/queue path: bounded 15-second and 30-second WSL profiles captured 339 and 726 samples with zero loss; findings are directional and do not support a throughput claim. Queue-batching and observability-flag caching candidates did not show a repeatable win and were reverted. Long-duration soak testing is excluded per owner instruction
   - [x] GitHub Actions CI workflow for Windows (`llvm-mingw`) and Linux (`gcc` + ASan/UBSan); the first hosted green run was pending at the 2026-12-03 snapshot (check current Actions status)

---

### Post-v1.0 direction: LLIR-written compiler

After the v1.0 runtime/language gates and verification are complete, begin self-hosting as a separate milestone. Start with a bootstrapped LLIR-written compiler subset and parity checks while keeping the Rust `llirc` compiler as the reference implementation. Full replacement requires matching parser/diagnostics, source spans, import containment, type inference, capability checks, C generation, cache/temp handling, and CLI error behavior.

## 5. Copy-Paste Prompt for Codex

```text
You are taking over development of LLIR in this repository.

First, read `docs/CODEX_HANDOFF.md`, `docs/V06_STRESS_TEST_PLAN.md`, and `docs/releases/v0.6.0-stress-report.md`. Distinguish the frozen v0.6.0 stress baseline (`47cc0f2`, 85/85 tests) from v0.7.0 (`00c80dc`, 88/88 tests); `9442d40` added this handoff. The working tree may contain uncommitted v1.0 work.

Key rules for this codebase:
1. `crates/llirc/src/rt/*.c` + `rt_prelude.h` are the single source of truth for the C11 runtime. Thin-mode binaries link against cached `libllir_rt.a` using `crates/llirc/src/runtime_fwd.h`; standalone `-c` embeds `rt_prelude.h` + `rt/*.c`. Keep both header files in sync.
2. Never use `strlen` on arbitrary request/scratch pointers inside arena promotion; use `llir_req_arena_owns` / `llir_scratch_owns`.
3. Every C change must compile cleanly with `-std=c11 -Wall -Wextra -Werror` under ASan+UBSan (`clang` on Windows, `gcc` on Linux).
4. Always run `cargo test --workspace` on Windows (and `cd ~/llir && cargo test --workspace` for Linux `epoll`/`openat2` parity) after changes.
5. Never commit personal VPS scripts or secrets to `DivyanshuxOP/llir-next`.

Next task: resolve the two owner-only release decisions in the outstanding-gates section. Do not push, publish, or run a soak unless the owner explicitly changes those instructions.
```
