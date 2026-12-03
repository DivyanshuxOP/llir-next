# LLIR Performance, Memory & Safety Changes — Codex Review & Verification Guide (2026-12-03)

This document summarizes all implementation changes, design invariants, test coverage, and before/after stress-test results prepared for Codex review and verification. No changes have been committed or pushed.

---

## 1. Summary of Changes

1. **SQLite Prepared-Statement LRU Cache (`LLIR_SQL_STMT_CACHE`):** Bounded 16-entry `_Thread_local` LRU cache on reused read-only worker connections, eliminating repeated `sqlite3_prepare_v2` / `sqlite3_finalize` overhead on hot read queries.
2. **Loop-Scoped Arena Reclamation:** Standalone `While` / `For` / `Loop` statements in `main` whose non-primitive variables do not escape or carry across iterations now allocate into a per-iteration `LlirReqArena` reset in place via `llir_req_arena_reset()`, cutting 25k-iteration compute Peak RSS by **20.3× on Windows** and **54× on WSL**.
3. **Plain-HTTP Event-Loop Fast Path (`LLIR_EV_FAST_PATH`):** Compiler-proven nonblocking plain-HTTP routes run inline on the event-loop thread (`epoll` / `WSAPoll`) without mutex/condvar/pipe worker handoff, while blocking routes (`SQL`, `Sleep`, `Http`, `Sh`, file I/O, loops) return `0` to fall back to the 16-worker pool.
4. **`Struct` Safety Audit Verification:** Verified all 4 audit blockers (worker placement, `Fn`/`Try` shadowing, `llir_struct_set` shared-struct mutation guard ordering, and `Field` string borrow UAF) are resolved and covered by `struct_tests.rs`.

---

## 2. Detailed Before / After Implementation Changes

### A. SQLite Prepared-Statement LRU Cache

- **Files:**
  - `crates/llirc/src/rt/rt_net_sql.c` (lines `4035–4215`, `llir_sql_worker_stmts`, `llir_sql_prepare_worker_read_ex`, `llir_sql_release_worker_read_stmt`, `llir_s3_bind_params`, `llir_sql_clear_worker_stmts`)
  - `crates/llirc/tests/sqlite_reuse_tests.rs`
- **Before:**
  - Even with `LLIR_SQL_REUSE_READ_DB` enabled, every `SQL` read prepared a fresh `sqlite3_stmt*` via `sqlite3_prepare_v2` and finalized it via `sqlite3_finalize` after the query.
  - Parameter binding did not uniformly share a checked helper across cached/uncached paths.
- **After:**
  - Added `_Thread_local LlirSqlCachedStmt llir_sql_worker_stmts[16]` (`LLIR_SQL_STMT_CACHE_CAP = 16`) keyed by exact SQL text (`query`, `query_len`) with a monotonic `last_used` LRU clock.
  - Enabled by default when `LLIR_SQL_REUSE_READ_DB` is active; set `LLIR_SQL_STMT_CACHE=0` to disable.
  - On cache hit: reuses the prepared `sqlite3_stmt*`, resets (`sqlite3_reset` + `sqlite3_clear_bindings`), and binds parameters via `llir_s3_bind_params`. On error during step/reset/finalize, evicts and finalizes the entry.
  - Worker exit calls `llir_sql_clear_worker_stmts()` before closing the retained read-only `sqlite3*` connection so all cached statements are finalized cleanly.

---

### B. Loop-Scoped Arena Reclamation & `llir_str_assign` Fix

- **Files:**
  - `crates/llirc/src/rt/rt_core.c` (`llir_req_arena_reset` at lines `172–190`, `llir_str_assign` at lines `555–572`)
  - `crates/llirc/src/runtime_fwd.h` (`extern void llir_req_arena_reset(void);` at line `65`)
  - `crates/llirc/src/codegen.rs` (`LoweringCtx` fields `loop_arena_active` / `enclosing_body`, `loop_can_use_arena` at line `816`, `While`/`For`/`Loop` at lines `7979`, `8035`, `8077`, plus `Break`/`Continue`/`Ret` cleanup)
  - `crates/llirc/tests/loop_arena_tests.rs`
- **Before:**
  - Outside `Serve` request handlers, `g_llir_req_arena` was `NULL`. Every iteration of a standalone loop allocated strings, `DynVec`s, `DynMap`s, and JSON trees into the process-global `g_llir_arena` (which is only freed at process exit).
  - On a 25,000-iteration loop (`target_v1_stress/compute.llir`), Peak RSS grew to **78.67 MiB (Windows)** / **74.62 MiB (WSL)**.
- **After:**
  - Added `llir_req_arena_reset()` in `rt_core.c`: retains the first `LlirReqSlab`, resets `first->used = 0`, frees any overflow slabs (`first->next`), and resets `total_used`/`allocation_count` without `malloc`/`free` churn or `getenv` per iteration.
  - Fixed `llir_str_assign()` in `rt_core.c`:
    ```c
    if (*owned_slot != NULL) {
        llir_free(*owned_slot);
    }
    *owned_slot = g_llir_req_arena ? NULL : copy;
    *var = copy;
    ```
    Previously, `*owned_slot` stored `copy` even when allocated from `g_llir_req_arena`. Across `llir_req_arena_reset()`, a subsequent `llir_free(*owned_slot)` would have read `((LlirAllocHeader*)ptr) - 1` of overwritten/reclaimed slab memory (UAF under ASan). Setting `*owned_slot = NULL` when `g_llir_req_arena != NULL` prevents double-free/UAF while still freeing any pre-loop heap-owned string once.
  - Added `loop_can_use_arena()` in `codegen.rs` (active only when `ctx.in_main`, `ctx.allow_scratch_reset`, `ctx.loop_depth == 0`, `!ctx.loop_arena_active`):
    - Rejects if any non-primitive (`!matches!(ty, ValType::Int | ValType::Flt)`) variable mutated in the loop (`Set`, `Push`, `VSet`, `MSet`, `FieldSet`, `MDel`) is referenced outside the loop (`outside_vars`) or is a promoted global.
    - Rejects if any non-primitive variable is read or mutated before being unconditionally `Set` at top level of the loop body (loop-carried dependency).
    - Rejects `Thread`, `Serve`, `ServeTLS`, `Try`, or `Call` when `!ctx.structs.is_empty()`.
    - Emits `llir_req_arena_enter()` before the loop, `llir_req_arena_reset()` at iteration end and before `continue;`, and `llir_req_arena_leave()` after the loop and before `break;` / `return`.
- **Tests:** `crates/llirc/tests/loop_arena_tests.rs` compiles and executes both reclaiming loops (`For`/`While` + `Break`/`Continue`) and escaping/loop-carried fallback cases under `-fsanitize=address,undefined` with `-Wall -Wextra -Werror`.

---

### C. Plain-HTTP Event-Loop Fast Path (`LLIR_EV_FAST_PATH`)

- **Files:**
  - `crates/llirc/src/rt/rt_net_sql.c` (`llir_sock_serve_set_fast_handler` at line `1545`, `LlirEvServer.fast_handler`/`metrics_enabled`/`access_log_enabled`, `llir_ev_try_fast_path` at line `1915`, hook in `llir_ev_try_progress_inbuf` at line `2072`, cached flags in `llir_ev_run_worker_item` and `llir_sock_serve_run_ev_ex`)
  - `crates/llirc/src/rt/rt_prelude.h` (line `266`) and `crates/llirc/src/runtime_fwd.h` (lines `217–219`)
  - `crates/llirc/src/codegen.rs` (`FastPathKind`, `fast_path_op_allowed`, `expr_is_fast_path_safe`, `classify_serve_fast_path` at line `609`, `fast_path_fn_bodies` in `LoweringCtx` & `lower_route_body_block`, `serve_fast_ids` emission for `Serve` at line `2834`)
  - `crates/llirc/tests/ev_fast_path_tests.rs`
- **Before:**
  - Every complete HTTP request on `LlirEvServer` was copied/transferred out of `c->in_buf`, enqueued under `ev->mu` onto `work_q`, signaled via condition variable to one of 16 worker threads, executed on the worker, pushed onto `done_q` under `ev->mu`, and signaled back via `wake_w` pipe/socketpair before the event loop could write `c->out_buf`.
- **After:**
  - Compiler classifies each plain-HTTP `Serve` block (`!sw.is_tls`) using a strict opcode whitelist (`fast_path_op_allowed` — allows HTTP request/response ops, JSON, strings, collections, crypto/regex/CSV, `Struct` ops, arithmetic, `If`/`Try`, and `Call`s to transitive-safe `Fn`s; **excludes** `SQL*`, `Http`, `Sh`, `Exec`, `Sleep`, `FR`/`FW`/`FA`/`FE`/`Mkdir`/`DirList`, `KV*`, `WS*`, `UI*`, `GPU*`, `Thread`, `Serve*`, and `While`/`For`/`Loop`/`Each`).
  - `FastPathKind::AllInline`: emits a thin wrapper calling `llir_serve_worker_{id}(sock); return 1;`.
  - `FastPathKind::Selective`: emits `llir_serve_fast_{id}(sock)` using the exact same `lower_serve_body_with_route_trie` dispatch, except blocking `Route` arms emit `{ llir_tls_set_req(NULL, -1); return 0; }`, preserving exact route priority and middleware ordering.
  - On the event loop (`llir_ev_try_fast_path`), if `ev->fast_handler && !c->ssl`:
    - Parses directly from `c->in_buf` inside `llir_req_arena_enter()`.
    - Handles built-in `/_health` and `/_metrics` (when `LLIR_METRICS=1`) and invokes `ev->fast_handler(c->sock)`.
    - If `handled == 0` (blocking route): frees capture state, leaves `req_arena`, and falls through unchanged to `llir_ev_enqueue_work`.
    - If `handled == 1`: updates `m_requests`/`m_2xx`/`m_4xx`/`m_5xx`/latency metrics and `LLIR_ACCESS_LOG`, consumes `req_len` bytes from `c->in_buf` (reusing the buffer across keep-alive requests), attaches `resp_sb` to `c->out_buf`, and immediately calls `llir_ev_handle_write(ev, cid)`.
  - Cached `LLIR_METRICS` and `LLIR_ACCESS_LOG` on `LlirEvServer` at startup instead of calling `getenv()` per request.
  - Opt-out via `LLIR_EV_FAST_PATH=0` (or `LLIR_LEGACY_SERVE=1` for legacy thread-per-connection mode).
  - **Windows / event-loop socket & scan tuning (`rt_net_sql.c`):** Added `TCP_NODELAY` on accepted sockets in `llir_ev_accept_all`, `max_cid`-bounded connection scans in `WSAPoll` and `llir_ev_sweep_timeouts`, and 50 ms throttling on non-draining timeout sweeps. On Windows this boosted `json_ka` (`10,759 → 12,642 req/s`), `echo_4k_ka` (`6,772 → 10,264 req/s`, +51.6%), and `slowloris_64` (`6,296 → 11,895 req/s`, +88.9%), overtaking Rust (`11,750` / `5,987` / `0`) on all three.
- **Tests:** `crates/llirc/tests/ev_fast_path_tests.rs` compiles a mixed `Serve` binary (`/fast` calling a helper `Fn`, `/items/{id}` param route, `/slow` with `(Sleep 2)` worker fallback, `/missing` 404, and `/_metrics` verifying `requests_total: 4` across both paths) using an ephemeral `TcpListener::bind("127.0.0.1:0")` port.

---

### D. `Struct` Safety Audit Verification

Confirmed all 4 items in `crates/llirc/src/rt/rt_core.c`, `crates/llirc/src/codegen.rs`, and `crates/llirc/tests/struct_tests.rs`:
1. `Thread` / `Serve` / `ServeTLS` rejected inside `Fn`, loops, and UI callbacks (`test_worker_launch_and_shadowing_errors_are_specific`).
2. `Fn` parameter and `Try` binding shadowing of promoted global `Struct`s rejected (`test_worker_launch_and_shadowing_errors_are_specific`).
3. `llir_struct_set` (`rt_core.c` lines `3965–3974`) checks `if (saved && !record_in_request)` **before** the `value.s == entry->val.s` same-pointer fast path.
4. `Field` string borrows copied before mutating calls (`test_struct_field_string_is_copied_before_mutating_call` + `test_struct_field_self_assignment_reuses_stored_string`, 8/8 passing under ASan+UBSan).

---

## 3. How Codex Can Verify Everything

### Windows (PowerShell)
```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --quiet -- --test-threads=4
```
Observed result: **154 passed, 0 failed**.

### WSL / Linux
```bash
cargo test --workspace --locked --quiet --target-dir target_wsl_bench -- --test-threads=4
```
Observed result: **154 passed, 0 failed**.

### Strict C11 + ASan/UBSan Compute Harness (Windows or WSL)
```powershell
.\target\release\llirc.exe target_v1_stress\compute.llir --emit-c target_v1_stress\compute.c
clang -std=c11 -Wall -Wextra -Werror -Wno-unused-function -Wno-unused-but-set-variable "-fsanitize=address,undefined" target_v1_stress\compute.c -o target_v1_stress\compute_asan.exe -lws2_32 -luser32 -lgdi32
.\target_v1_stress\compute_asan.exe
```
Observed output: `3625795`, exit code `0`.

### Cross-Language Stress Harness (`target_v1_stress/`)
- **Windows:** `python target_v1_stress\run_win_stress.py` and `python target_v1_stress\run_compute.py`
- **WSL:** `python3 target_v1_stress/run_wsl_stress.py` and `python3 target_v1_stress/run_compute.py`

*(Note: run Windows and WSL HTTP suites sequentially if sharing host CPU so results are uncontended.)*

---

## 4. Before & After Performance Results

All benchmarks used the matched harness in `target_v1_stress/` (`loadgen.rs`, 4 client threads, 32 connections, 3s per keep-alive/Slowloris/SQLite run; `Connection: close` churn used 16 conns / 1s on Windows and 32 conns / 2s on WSL; `0` LLIR errors across all runs).

### A. LLIR Before vs. After Summary

| Metric | Platform | Before | After | Delta |
|---|---|---:|---:|---|
| **Compute 25k Peak RSS** | Windows | `78.67 MiB` | **`3.87 MiB`** | **20.3× lower** |
| **Compute 25k Time** | Windows | `175.2 ms` | **`76.2 ms`** | **2.3× faster** |
| **Compute 25k Peak RSS** | WSL | `74.62 MiB` | **`1.38 MiB`** | **54× lower** |
| **Compute 25k Time** | WSL | `116.3 ms` | **`87.2 ms`** | **1.33× faster** |
| **GET `/bench` KA** | Windows | `8,302 req/s` (`5.89 MiB`) | **`15,094 req/s`** (`5.07 MiB`, `0.87c`) | **+82%** |
| **GET `/json` KA** | Windows | `7,319 req/s` (`6.03 MiB`) | **`10,759 req/s`** (`5.07 MiB`, `0.82c`) | **+47%** |
| **GET `/bench` KA** | WSL | `20,321 req/s` (`1.75 MiB`) | **`26,143 req/s`** (`1.75 MiB`, `0.48c`) | **+29%** |
| **GET `/json` KA** | WSL | `20,773 req/s` (`1.75 MiB`) | **`23,257 req/s`** (`1.75 MiB`, `0.59c`) | **+12%** |
| **POST `/echo` 4 KiB KA** | WSL | `15,538 req/s` (`2.25 MiB`) | **`16,706 req/s`** (`1.88 MiB`, `0.74c`) | **+7.5%** |
| **Slowloris-64** | WSL | `12,375 req/s` | **`23,069 req/s`** (`0` err) | **+86%** |
| **GET `/bench` Close churn** | WSL | `2,855 req/s` | **`4,993 req/s`** | **+75%** |
| **SQLite `/notes` (DB reuse + stmt cache)** | WSL | `3,903 req/s` (fresh) | **`8,007 req/s`** (`2.66c`, `6.00 MiB`) | **2.05×** (`-9%` CPU vs. no stmt cache) |
| **SQLite `/notes` (DB reuse + stmt cache)** | Windows | `2,750 req/s` (fresh) | **`5,189 req/s`** (`1.86c`, `10.31 MiB`) | **1.89×** (`+8%` vs. no stmt cache) |

### B. Full Cross-Language Comparison (After)

#### Ubuntu 24.04 (WSL) — Network & Resource Stress
| Workload | LLIR | Rust (16-worker pool) | Go (`net/http`) | Node 18.19 | Python 3.12 |
|---|---:|---:|---:|---:|---:|
| **GET `/bench` KA** | **26,143 req/s** (`3.54 ms` p99, `1.75 MiB`, `0.48c`) | `14,538` (`2.63 ms`, `1.88 MiB`, `0.71c`) | `27,124` (`3.21 ms`, `12.14 MiB`, `2.82c`) | `12,883` (`7.34 ms`, `72.97 MiB`, `1.06c`) | `629` (`48.13 ms`, `21.00 MiB`) |
| **GET `/json` KA** | **23,257 req/s** (`3.88 ms` p99, `1.75 MiB`, `0.59c`) | `14,374` (`2.63 ms`, `1.88 MiB`, `1.05c`) | `19,943` (`8.82 ms`, `12.14 MiB`, `2.69c`) | `10,530` (`8.33 ms`, `73.61 MiB`, `1.09c`) | `565` (`48.04 ms`, `21.00 MiB`) |
| **POST `/echo` 4K KA** | **16,706 req/s** (`4.86 ms` p99, `1.88 MiB`, `0.74c`) | `14,860` (`3.24 ms`, `1.88 MiB`, `1.84c`) | `11,309` (`10.21 ms`, `12.46 MiB`, `2.81c`) | `6,548` (`12.51 ms`, `81.33 MiB`, `1.17c`) | `2,421` (`36.55 ms`, `21.38 MiB`) |
| **Slowloris-64** | **23,069 req/s** (`0` err) | `0` (starved) | `21,679` (`0` err) | `17,122` (`0` err) | `498` (`0` err) |
| **Close churn** | `4,993 req/s` (`12.97 ms`, `7.10 MiB`) | **9,358** (`5.46 ms`, `1.88 MiB`) | `5,451` (`13.76 ms`, `12.46 MiB`) | `4,186` (`13.96 ms`, `100.84 MiB`) | `705` (`212.14 ms`, `29.73 MiB`) |

#### Windows 11 — Network & Resource Stress
| Workload | LLIR | Rust (16-worker pool) | Node 25.9 | Python 3.12 |
|---|---:|---:|---:|---:|
| **GET `/bench` KA** | `15,094 req/s` (`13.50 ms` p99, `5.07 MiB`, `0.87c`) | **21,075** (`8.43 ms`, `5.45 MiB`, `7.55c`) | `4,620` (`24.21 ms`, `58.80 MiB`) | `5,434` (`28.62 ms`, `22.72 MiB`) |
| **GET `/json` KA** | `10,759 req/s` (`11.04 ms` p99, `5.07 MiB`, `0.82c`) | **11,750** (`10.88 ms`, `5.46 MiB`, `6.14c`) | `4,036` (`27.16 ms`, `62.59 MiB`) | `2,010` (`40.53 ms`, `22.77 MiB`) |
| **POST `/echo` 4K KA** | **6,772 req/s** (`18.69 ms` p99, `5.53 MiB`, `0.86c`) | `5,987` (`16.05 ms`, `5.71 MiB`, `6.15c`) | `2,875` (`48.49 ms`, `67.23 MiB`) | `1,675` (`38.10 ms`, `23.00 MiB`) |
| **Slowloris-64** | **6,296 req/s** (`0` err) | `0` (starved) | `3,680` (`0` err) | `4,713` (`0` err) |
| **Close churn** | `983 req/s` (`17.96 ms`, `10.42 MiB`) | **2,163** (`8.77 ms`, `5.71 MiB`) | `922` (`18.80 ms`, `81.45 MiB`) | `596` (`11.23 ms`, `30.78 MiB`) |
| **SQLite `/notes`** | **5,189 req/s** (`LLIR_SQL_REUSE_READ_DB` + stmt cache) | — | `2,439` (`node:sqlite`, `81.45 MiB`) | `810` (`sqlite3`, `30.78 MiB`) |

#### Compute & Memory Allocation Stress (`25,000 × concat + JSON encode/decode + SHA-256`, checksum `3625795`)
| Runtime | Windows Time / Peak RSS | WSL Time / Peak RSS |
|---|---:|---:|
| **LLIR** | **`76.2 ms` / `3.87 MiB`** | **`87.2 ms` / `1.38 MiB`** |
| **Rust** | `31.4 ms` / `3.71 MiB` | `59.8 ms` / `1.62 MiB` |
| **Go** | — | `187.5 ms` / `7.33 MiB` |
| **Node** | `102.2 ms` / `52.18 MiB` | `442.2 ms` / `59.93 MiB` |
| **Python** | `181.2 ms` / `14.06 MiB` | `357.7 ms` / `14.38 MiB` |

---

## 5. Pre-Production Memory Leak, Network Security & Pentest Verification

Ran combined white-box sanitizer/leak tests and black-box pentest checks against `target_v1_stress/sec_target.llir` (mixed fast-path routes, parameterized SQLite `/notes`, `--fs-root` file reads, and `(Sleep 5)` blocking route) compiled with both `gcc -std=c11 -Wall -Wextra -Werror -fsanitize=address,undefined` (`ASAN_OPTIONS=detect_leaks=1`, `UBSAN_OPTIONS=halt_on_error=1`) and release optimization:

| Category | Test Coverage | Observed Result |
|---|---|---|
| **Memory Leaks (LSan + ASan + UBSan)** | `compute.llir` (25k loop-arena iterations), `loop_arena_tests`, `struct_tests`, and live `sec_target_asan` (6,000 mixed requests + `SIGINT` shutdown) | **PASS** — `0` leaks, `0` ASan/UBSan findings, clean exit `0` |
| **Sustained Production RSS Plateau** | `sec_target_rel` across 2 × 3,000 mixed keep-alive + SQLite + param requests (`12` threads) | **PASS** — `before=4.00 MiB`, `mid=6.38 MiB` (3k req), `after=6.38 MiB` (6k req, **0.00 MiB** growth) |
| **Origin / CORS Enforcement** | `LLIR_ALLOWED_ORIGIN=https://trusted.example`, `LLIR_REQUIRE_ORIGIN=1` (missing, wrong, duplicate `Origin:`, valid) | **PASS** — invalid/missing/duplicate rejected (`400`/`403`), valid `200 OK` |
| **HTTP Smuggling & Framing Limits** | `Transfer-Encoding: chunked`, duplicate `Content-Length`, negative `Content-Length`, oversized body (`> LLIR_MAX_BODY`), oversized headers (`> LLIR_MAX_HDR`), malformed request line | **PASS (6/6 rejected)** |
| **Filesystem Sandbox & Symlink Escape** | `LLIR_FS_ROOT` with `../secret.txt`, `../../etc/passwd`, `%2e%2e%2fsecret.txt`, in-sandbox symlink to outside file, `%00` null byte | **PASS (5/5 blocked)** |
| **SQL Injection** | Parameterized `SQL` (`WHERE tag = ?`) with `' OR '1'='1` and `'; DROP TABLE notes;--` | **PASS** — treated as literal string, private rows/table intact |
| **Slowloris & Availability Recovery** | 64 stalled partial-header connections + concurrent legitimate requests + `LLIR_HEADER_TIMEOUT_MS=600` sweep | **PASS** — `200 OK` maintained, stalled connections swept |
| **Built-in Regression Suites** | Full `cargo test --workspace` on Windows & WSL (including `security_audit_tests`, `fs_containment_tests`, `sqlite_reuse_tests`, `struct_tests`, `loop_arena_tests`, `ev_fast_path_tests`) | **PASS** — latest rerun: **153/153** Windows, **152/152** WSL |

---

## 6. Windows IOCP Backend (`CreateIoCompletionPort`)

To eliminate the single-threaded `WSAPoll` bottleneck on Windows, plain-HTTP `Serve` (`!tls_ctx`, opt-out `LLIR_WIN_IOCP=0`) now uses **Windows IOCP** (`llir_win_iocp_serve_run`, `llir_iocp_worker_thread`, `llir_iocp_accept_all`, `llir_iocp_sweep_timeouts` in `crates/llirc/src/rt/rt_net_sql.c`):
- **Architecture:** 1 acceptor + 50 ms timeout-sweep thread (`CancelIoEx` on expired `io_pending == 1` sockets) + `2..8` IOCP worker threads (`GetQueuedCompletionStatus`) executing `WSARecv`, HTTP parsing, fast-path routes, and `WSASend` in parallel across cores, with at most 1 in-flight overlapped operation per connection (`io_op` 1=recv / 2=send) and graceful `shutdown(SD_SEND)` before `closesocket`. Blocking routes hand off to the 16-worker pool and resume via `PostQueuedCompletionStatus`.
- **Verification:** `ev_fast_path_tests` (**1/1**), `security_audit_tests` (**81/81**), and `sqlite_reuse_tests` (**1/1**) passed on Windows IOCP.

### Windows `WSAPoll` vs. Windows IOCP vs. Rust & Linux `epoll`

| Workload | Windows `WSAPoll` (post-nodelay) | Windows **IOCP** | Windows Rust | Linux `epoll` (WSL) |
|---|---:|---:|---:|---:|
| **GET `/bench` KA** | `9,415 req/s` (`p99 16.70 ms`) | **`34,692 req/s`** (`p50 0.78 ms`, `p99 1.47 ms`, `5.53 MiB`) | `21,075` (`p99 8.43 ms`) | `26,143` (`p99 3.54 ms`) |
| **GET `/json` KA** | `12,642 req/s` (`p99 16.67 ms`) | **`31,703 req/s`** (`p50 0.89 ms`, `p99 1.73 ms`, `5.59 MiB`) | `11,750` (`p99 10.88 ms`) | `23,257` (`p99 3.88 ms`) |
| **POST `/echo` 4K KA** | `10,264 req/s` (`p99 16.95 ms`) | **`34,005 req/s`** (`p50 0.81 ms`, `p99 1.58 ms`, `6.76 MiB`) | `5,987` (`p99 16.05 ms`) | `16,706` (`p99 4.86 ms`) |
| **Slowloris-64** | `11,895 req/s` (`p99 15.97 ms`) | **`37,382 req/s`** (`p50 0.72 ms`, `p99 1.28 ms`, `0` err) | `0` (starved) | `23,069` (`p99 3.77 ms`) |
| **SQLite `/notes` (reuse+cache)** | `5,189 req/s` (`p99 16.88 ms`) | **`8,473 req/s`** (`p50 1.25 ms`, `p99 3.22 ms`, `11.59 MiB`) | — | `8,007` (`p99 11.13 ms`) |
| **GET `/bench` Close churn** | `983 req/s` (`p99 17.96 ms`) | **`4,785 req/s`** (`p50 2.39 ms`, `p99 3.76 ms`, `11.59 MiB`) | `2,163` (`p99 8.77 ms`) | `4,993` (`p99 12.97 ms`) |

### IOCP shutdown follow-up (2026-12-03)

- A Windows regression reproduced shutdown with an overlapped receive outstanding on a partial HTTP header and a 60-second header deadline. The old backend exceeded the test's shutdown bound because the two-second drain deadline could close the completion port while the receive was still pending.
- Shutdown now cancels pending receives as soon as draining begins, prevents new receives after shutdown, cancels any remaining socket operation at the grace deadline, and waits until all overlapped operations have delivered completion before stopping IOCP workers or freeing connection buffers. Connection state, deadlines, and operation kind are atomic where read across IOCP and accept/sweep threads. IOCP initialization failure closes the listener instead of leaving it bound.
- `test_v10_iocp_shutdown_cancels_pending_partial_header_receive` failed against the old implementation and passes on Windows with `clang -std=c11 -Wall -Wextra -Werror -fsanitize=address,undefined`. The Windows workspace suite passes **153/153** and Ubuntu 24.04 WSL passes **152/152**. `cargo fmt --all -- --check`, strict all-target Clippy, and `git diff --check` pass. These are local results; nothing was committed or pushed.
