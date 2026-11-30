# LLIR v0.6.0 Stress-Test Plan & Release Checklist

**Baseline Commit:** `47cc0f2` (`master`)  
**Scope:** Event-driven HTTP server (`LlirEvServer`: Linux `epoll` / Windows `WSAPoll`, `LLIR_EV_MAX_CONNS=1024`, `LLIR_SERVE_QUEUE_CAP=256`, 16 worker threads, absolute monotonic deadlines, graceful draining).

---

## 1. Pre-Stress Git & Build Verification

Run from an interactive terminal with GitHub credentials:

```powershell
git status --short
git log --oneline -n 4
git push origin master
git push origin v0.5.0
```

Verify both binaries match `47cc0f2`+:
- **Windows:** `powershell -ExecutionPolicy Bypass -File .\install.ps1`
- **Ubuntu (`dzai`):** `ssh dzai "cd ~/llir && bash ./install.sh"`

---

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
