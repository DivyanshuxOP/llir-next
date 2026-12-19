# Linux Open-Loop `llir_sock_accept_nb` (`accept4`) Report (2026-12-19)

**Raw data**: [open-loop-linux-accept4.json](open-loop-linux-accept4.json)  
**Harness**: [scripts/benchmark_open_loop_linux.py](../../scripts/benchmark_open_loop_linux.py) (`schema_version: 2`, `harness_version: 2026-12-20.1`)  
**Provenance**: `git_head: b2266a8d925a`, `git_dirty: true`, `source_digest_sha256: fec8166df93c`

## Root Cause Fixed

`llir_ev_accept_all` in [crates/llirc/src/rt/rt_net_sql.c](../../crates/llirc/src/rt/rt_net_sql.c) previously called `llir_sock_accept`, which calls **`llir_sleep(1)`** whenever `accept()` returns `< 0` — meaning every normal `EAGAIN` while draining the non-blocking accept queue stalled the single event-loop thread for 1 ms.

Replaced it with `llir_sock_accept_nb` (`accept4(..., SOCK_NONBLOCK | SOCK_CLOEXEC)` on Linux, zero sleep and zero error-buffer churn on `EAGAIN`).

## Results (All `4500 / 0 / 0` OK/Err/Drop, 1 CPU Server, 300 req/s)

| Runtime | Median p50 (ms) | Median p95 (ms) | Median p99 (ms) | CPU / OK req (ms) | Peak RSS (KiB) |
|---|---:|---:|---:|---:|---:|
| LLIR **baseline** (2026-12-18) | 1.739 | 2.274 | 2.787 | 0.0822 | 2,816 |
| LLIR **speculative read** (2026-12-19) | 0.816 | 2.208 | 2.903 | 0.0822 | 2,816 |
| LLIR **`accept4` no-sleep** (this run) | **0.883** | **1.398** | **1.772** | **0.0778** | **2,816** |
| Rust (`rustc -O TcpListener`, this run) | 1.248 | 2.045 | 2.420 | 0.0822 | 2,176 |
| Go (`net/http`, this run) | 1.236 | 1.768 | 2.113 | 0.2222 | 11,392 |
| Node.js (`http`, this run) | 1.139 | 1.538 | 2.066 | 0.4178 | 73,872 |
| Python (`ThreadingHTTPServer`, this run) | 0.899 | 1.257 | 1.510 | 0.1378 | 19,584 |

*Note: WSL2 host scheduling introduces run-to-run latency variance across processes (compare Rust `0.719 ms` vs `1.248 ms` between runs), so cross-language latency rankings should be read alongside the LLIR before/after delta (`p95: 2.208 → 1.398 ms`, `p99: 2.903 → 1.772 ms`, `CPU/req: 0.0822 → 0.0778 ms`, flat `2,816 KiB` RSS).*
