# LLIR v0.6.0 Stress-Test Plan & Release Checklist

**Baseline Commit:** `47cc0f2` (`master`)  
**Scope:** Event-driven HTTP server (`LlirEvServer`: Linux `epoll` / Windows `WSAPoll`, `LLIR_EV_MAX_CONNS=1024`, `LLIR_SERVE_QUEUE_CAP=256`, 16 worker threads, absolute monotonic deadlines, graceful draining).

---

## 1. Historical Pre-Stress Build Checks

This checklist records the original v0.6.0 stress process. Its Git push commands and host-specific deployment details have been removed; use the current repository CI and release workflow for releases.

## 2. Stress-Test Matrix (`S1`–`S7`) & Pass/Fail Criteria

| # | Workload | Configuration / Env | Target & Load | Pass Criteria |
|---|---|---|---|---|
| **S1a** | **Concurrent Connections (Within Cap)** | `LLIR_KEEPALIVE_TIMEOUT_MS=10000` | Hold **500** (Windows) / **1,000** (Linux) concurrent keep-alive sockets (`< LLIR_EV_MAX_CONNS=1024`), then send 50 sequential requests | All held connections succeed (`200 OK`); record accepted count, peak RSS, and p99 latency of the 50 sequential requests under load |
| **S1b** | **Concurrent Overflow (> 1,024)** | `LLIR_KEEPALIVE_TIMEOUT_MS=10000` | Hold 1,024 connections, then attempt **200** additional connections | Overflow sockets are cleanly refused/closed without crash; server remains responsive after batch closes; record accepted/rejected counts and recovery time |
| **S2** | **Queue Saturation & Recovery** | Slow handler (`(Sleep 100)`) | Burst **400** concurrent requests (`> LLIR_SERVE_QUEUE_CAP=256 + 16 workers`), wait 1s, then send 50 normal requests | Bounded queue depth; every request gets a valid `200 OK` or `503 Service Unavailable` with zero hangs; all 50 post-burst requests return `200 OK` |
| **S3** | **Slow Body & Absolute Deadline** | `LLIR_BODY_TIMEOUT_MS=300` | Send headers with `Content-Length: 1024`, trickle 64 bytes every 100 ms (never completing before 300 ms) | Verify `deadline_ms` is **absolute** (not reset per byte); server closes connection around `300–500 ms`; healthy concurrent requests are unaffected |
| **S4** | **Mid-Write Disconnect & SIGPIPE** | Route returning 128 KiB body | Client sends `GET /big`, reads first response chunk (confirming write started), then immediately `RST`/closes socket | Server handles `EPIPE`/`ECONNRESET`/`WSAECONNRESET` without `SIGPIPE` termination; `out_buf` is freed; fd/handle count returns to baseline |
| **S5** | **Connect/Disconnect Churn** | `LLIR_REQ_MEMORY_LIMIT=2097152` | 5,000–10,000 short-lived connections (`Connection: close`) in batches | **No linear RSS growth** after warmup; stable fd/handle count; zero leaks under ASan/LSan |
| **S6** | **Graceful Shutdown Under Load** | Route with `(Sleep 200)` + 20 idle keep-alive sockets | Send 16 in-flight requests + 20 idle keep-alive sockets, then send `SIGINT` / `SIGTERM` | Idle keep-alive sockets close immediately; active requests complete within the 2,000 ms drain window; clean process exit (`0`) |
| **S7** | **Keep-Alive Expiry & Slot Generation Reuse** | `LLIR_KEEPALIVE_TIMEOUT_MS=250` | (a) Hold 32 keep-alive sockets idle 450 ms, then open 32 new sockets on reused slots; (b) deterministic delayed-worker completion after slot close/reuse | Expired sockets receive EOF; stale worker completion (`c->gen != d.gen`) is discarded without corrupting the new occupant; new requests return `200 OK` |

---

## 3. Additional Protocol, Resilience & Platform Checks

### 3.1 HTTP Protocol Edge Cases
- Headers + body delivered in a single packet (`send` once).
- Headers fragmented byte-by-byte / across multiple `recv` calls.
- Multiple pipelined/sequential requests on one keep-alive socket.
- Client sends incomplete request and disconnects mid-header.
- Invalid, negative, duplicate, or oversized `Content-Length`.
- Client half-closes write side (`shutdown(SHUT_WR)` / `SD_SEND`) while still reading the server's response.

### 3.2 Event-Loop Resilience
- Repeated `EINTR` during `epoll_wait` (Linux) / `WSAEINTR` (Windows).
- Wakeup pipe saturation / `EAGAIN` handling under bursty completions.
- Rapid socket close and descriptor reuse across 500+ simultaneous disconnects.
- Server responsiveness after repeated queue-saturation bursts.

### 3.3 Windows & Sanitizer Verification
- Run the **500+ concurrent socket** test independently on Windows (`WSAPoll`), inspecting `POLLHUP`, `POLLERR`, `WSAEWOULDBLOCK`, and socket closure during polling.
- Note: `cargo test --workspace` alone runs Rust integration tests; **ASan + UBSan** are exercised in the dedicated C-harness tests (`test_security_asan_ubsan_leaks_redos_malformed_inputs`, `test_v04_fuzz_corpus_http_json_regex_csv_asan`, `test_v05_req_slab_and_global_map_promotion`, `test_v05_thread_slot_reclamation`, `test_v05_slab_realloc_overflow_and_budget_limit`) — verify those pass explicitly on both `clang` (Windows) and `gcc` (Ubuntu).

---

## 4. v0.6.0 Release Gates

- [ ] `S1`–`S7` pass on Linux (`epoll`) and Windows (`WSAPoll`)
- [ ] HTTP protocol edge cases & event-loop resilience checks pass
- [ ] No unbounded queue, memory, or descriptor growth
- [ ] Absolute header and body deadlines verified
- [ ] Legacy `Serve` compatibility (`LLIR_LEGACY_SERVE=1`) and `ServeTLS` verified
- [ ] Sanitizer runs completed and results recorded
- [ ] Stress results saved in `docs/releases/v0.6.0-stress-report.md`
- [ ] GitHub `master` and `v0.5.0` pushed; final clean build & test run before tagging `v0.6.0`

## 5. v1.0 Shutdown and Rolling-Handoff Addendum

The current event server closes its listener as soon as drain begins, closes idle connections, and waits for every worker to exit before destroying shared event state. The two-second event-loop drain window does not forcibly cancel native handler code; a slow or stuck handler can therefore make process shutdown last longer than two seconds. A service manager may enforce an outer grace deadline and terminate the process after that deadline.

Windows `LLIR_LEGACY_SERVE=1` also waits for every pool worker before destroying its stack-owned pool and synchronization state. It does not forcibly cancel a slow or stuck handler. `test_v10_windows_legacy_serve_waits_for_workers` covers this lifetime rule with a slow route and passed both in the latest Windows workspace suite and as a focused test (`cargo test --target-dir target_legacy_focus -p llirc --test security_audit_tests test_v10_windows_legacy_serve_waits_for_workers -- --nocapture`, 1 passed).

On Linux, `LLIR_REUSEPORT=1` enables `SO_REUSEPORT` before bind. A rolling handoff is externally supervised: start the replacement with the option enabled, wait for its readiness endpoint, then signal the old process to drain. `SO_REUSEADDR` on Windows is not equivalent; this opt-in is rejected on non-Linux platforms.

### 5.1 Typed Struct Memory and Concurrency Checks

- Repeatedly construct request-local Structs and replace Str fields in a loop; verify RSS returns to its warm baseline after request teardown under ASan/LSan.
- Promote a request Struct into a global dynamic container, end the request, then read and update the promoted copy outside request workers; verify its Str fields remain valid and repeated replacement does not leak.
- Confirm requests cannot mutate a shared promoted-global Struct, including through a typed function parameter; request-local Struct mutation remains allowed.
- Start `Thread` workers that call a typed function with a promoted global Struct; verify the global is frozen before worker creation, reads remain valid, and mutation fails without a race.
- Encode a dynamic Vec/Map containing a Struct and verify the encoder returns an empty string with `Err`, never valid JSON that silently drops the Struct.

### 5.2 Aggregate Event-Server Ingress Memory

- `LLIR_INGRESS_BUFFER_MAX` defaults to 64 MiB and is configurable from 4 KiB to 1 GiB. It accounts capacities for active connection input buffers and queued raw request copies. During growth, the full replacement capacity is reserved while the old buffer remains charged, so the cap includes a possible moving-`realloc` peak; growth that cannot reserve the peak receives `503 Service Unavailable`. Allocator metadata remains outside this requested-capacity budget.
- Complete request-buffer ownership transfers carry the existing charge without double-counting. Pipelined copies reserve their own capacity. Connection close, worker completion, queue rejection, and shutdown release the corresponding charge.
- `test_v10_ingress_buffer_budget_rejects_growth_and_recovers` holds a partial request at a 4 KiB aggregate limit, confirms a competing connection gets 503, then closes the first connection and confirms a fresh request receives 200. `runtime_queue_tests` covers transferred and copied request-buffer charge accounting under strict C11 warnings and ASan+UBSan.
- Final v1.0.0 full workspace verification after ingress and response realloc-peak accounting (2026-12-02): Windows 146 passed / 0 failed (`cargo test --workspace --locked --target-dir target_v1_final -- --test-threads=4`); Ubuntu 24.04 WSL 146 passed / 0 failed (`cargo test --workspace --locked --target-dir target_v1_final_linux -- --test-threads=4`). These are local tests, not hosted CI results.

### 5.3 Linux `SO_REUSEPORT` Supervisor Handoff

- On 2026-12-02, two current LLIR listener processes bound the same loopback port with `LLIR_REUSEPORT=1`. The test sent 100 requests while both listeners were active, sent `SIGTERM` to the old process, confirmed it exited, then sent 100 more requests through the replacement-only listener. All 200 requests returned the expected status and body.
- This is a short local WSL handoff smoke test, not a substitute for hosted CI or deployment-manager validation.
