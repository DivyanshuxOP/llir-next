# LLIR HTTP Operating Envelope (`NET08`, 2026-12-20)

This document consolidates the **measured** operating envelope for LLIR's built-in HTTP server (`Serve` / `Route`) across supported serving modes. It records only directly observed measurements and enforced runtime limits.

## 1. Enforced Protocol & Resource Defaults

| Limit / Knob | Behavior |
|---|---|
| `LLIR_SERVE_WORKERS` | Configurable and bounded worker count (`test_v10_serve_worker_count_is_configurable_and_bounded`). Default depends on platform. |
| Max connections / body | Configurable via runtime limits (`test_v07_configurable_limits_max_conns_and_body`, `test_v10_iocp_max_body_exact_boundary_split_send`). |
| Slow-header / Slow-body | Enforced absolute deadlines (`test_v06_slowloris_header_deadline`, `test_v06_s3_slow_body_absolute_deadline`). |
| Queue saturation | Backpressure + clean recovery (`test_v06_s2_queue_saturation_and_recovery`). |
| Keep-alive / pipelining | Keep-alive expiry with generation-checked slot reuse (`test_v06_s7_keepalive_expiry_and_gen_reuse`). |
| Buffer budgets | Ingress & response growth budgets reject unbounded growth and recover (`test_v10_ingress_buffer_budget_rejects_growth_and_recovers`, `test_v10_resp_budget_counts_old_and_new_buffers_during_growth`). |
| Mid-write disconnect | No crash; connection resources reclaimed (`test_v06_s4_mid_write_disconnect_no_crash`). |
| Graceful shutdown | Closes listener, cancels pending IOCP receives, waits for workers (`test_v10_event_shutdown_closes_listener_and_waits_for_workers`, `test_v10_iocp_shutdown_cancels_pending_partial_header_receive`). |
| Request ID & JSON logs | Structured access logging with request IDs (`test_v07_request_id_and_json_access_log`). |
| Health & metrics | Built-in `/api/healthz` & `/metrics`; counters stay idle when disabled (`test_v07_metrics_and_health_endpoints`, `test_v10_metrics_counters_stay_idle_when_disabled`). |

## 2. Measured Serving Modes

### A. Windows IOCP Event Loop (`LLIR_SERVE_WORKERS` comparison, `MEM08`)
- Workload: `scripts/stress_http_churn.py`, 5 s, `concurrency=4`, loopback.
- `LLIR_SERVE_WORKERS=1`: **`745.9 req/s`**, `p50=1.880 ms`, `p99=25.490 ms`, `9.0%` 1-core CPU, **`5.77 MiB`** peak RSS.
- `LLIR_SERVE_WORKERS=2`: **`822.0 req/s` (+10.2%)**, `p50=1.709 ms`, `p99=23.621 ms`, `14.2%` 1-core CPU, **`5.28 MiB`** peak RSS.
- Source: [MEASUREMENT_LEDGER_2026-12-20.md](MEASUREMENT_LEDGER_2026-12-20.md).

### B. Linux `epoll` Loop — Live 24-Hour Soak (Oracle `dzai`, `2 vCPU`, Ubuntu `22.04.5 LTS`)
- Binary: `soak_srv` (`232 KiB`), bound strictly to `127.0.0.1:18945`, `LLIR_SERVE_WORKERS=2`.
- Snapshot at **`16:59:07` elapsed** (`2026-12-20 12:05 +05:30`):
  - Flushed requests logged: **`35,977,750`** (sustained ~`1,061 req/s` when logging).
  - Server RSS: **`2,428 KiB` (`2.37 MiB`)** — **`+0 KiB` growth** over 17 hours.
  - Open FDs: **`7`–`8`** — no FD leak.
  - CPU: **`30.6%`** of one core.
- Full 24-hour completion target: `2026-12-20 ~19:06 +05:30` (tracked under `W5` / `OPS01`).

### C. Linux Open-Loop & Response-Header Trials
- See [open-loop-linux-2026-12-19.md](open-loop-linux-2026-12-19.md), [open-loop-linux-2026-12-19-resp-header.md](open-loop-linux-2026-12-19-resp-header.md), [open-loop-linux-accept4-2026-12-19.md](open-loop-linux-accept4-2026-12-19.md), and [open-loop-linux-rss-2026-12-19.md](open-loop-linux-rss-2026-12-19.md).

## 3. A3 Staging Pilot Budgets (Reference)
- Steady / burst rate: `100 / 150 req/s`
- Latency ceilings: `p50 <= 5 ms`, `p95 <= 20 ms`, `p99 <= 50 ms`
- Memory ceiling: `RSS <= 32 MiB`
- CPU ceiling: `<= 0.5 ms/req`
- RPO / RTO: `<= 15 min` / `<= 10 min`

## 4. Explicit Gaps & Out-of-Scope Items
- Public TLS termination, certificate rotation, and forwarded-header staging require an isolated proxy host (`NET06` / `OPS04`).
- Production traffic requires independent review and completed 24-hour soak sign-off (`SEC07` / `OPS07`).
