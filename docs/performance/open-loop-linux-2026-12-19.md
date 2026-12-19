# Gate 3: Linux Open-Loop Speculative-Accept-Read A/B Report (2026-12-19)

**Raw data**: [open-loop-linux-2026-12-19.json](open-loop-linux-2026-12-19.json) (vs baseline [open-loop-linux-2026-12-18.json](open-loop-linux-2026-12-18.json))  
**Harness**: [scripts/benchmark_open_loop_linux.py](../../scripts/benchmark_open_loop_linux.py) (`schema_version: 2`, `harness_version: 2026-12-19.1`)  
**Provenance**: `git_head: b2266a8d925a`, `git_dirty: true`, `source_digest_sha256: 352eebc23adf`  
**Environment**: WSL2 Linux `6.6.87.2-microsoft-standard-WSL2` (`x86_64`), server pinned to CPU `0`, load generator pinned to CPUs `2-5`, `300 req/s` (`80%` `/fast`, `20%` `/work`), 2 warm-up + 10 scored rounds (`4,500` requests/runtime).

## Change Tested

In [crates/llirc/src/rt/rt_net_sql.c](../../crates/llirc/src/rt/rt_net_sql.c) (`llir_ev_accept_all`), invoke `llir_ev_handle_read(ev, cid)` once immediately after `epoll_ctl(EPOLL_CTL_ADD)` for non-TLS sockets (matching the existing `llir_ev_handle_tls_handshake` pattern) so already-buffered loopback requests avoid an extra `epoll_wait` round trip.

## Results (All `4500 / 0 / 0` OK/Err/Drop)

| Runtime | Median p50 (ms) | Median p95 (ms) | Median p99 (ms) | CPU / OK req (ms) | Peak RSS (KiB) |
|---|---:|---:|---:|---:|---:|
| LLIR **before** (2026-12-18) | 1.739 | 2.274 | 2.787 | 0.0822 | 2,816 |
| LLIR **after** (2026-12-19) | **0.816** (-53.1%) | **2.208** (-2.9%) | 2.903 | **0.0822** | **2,816** |
| Rust (`rustc -O TcpListener`) | 0.719 | 1.143 | 1.443 | 0.0822 | 2,176 |
| Go (`net/http`) | 0.738 | 1.103 | 1.433 | 0.1311 | 11,264 |
| Node.js (`http`) | 0.917 | 1.401 | 1.849 | 0.3556 | 74,268 |
| Python (`ThreadingHTTPServer`) | 0.948 | 1.382 | 1.740 | 0.1444 | 19,456 |

## Analysis

- LLIR median **p50 dropped 53.1%** (`1.739 → 0.816 ms`), beating Node.js (`0.917 ms`) and Python (`0.948 ms`) while holding **CPU/req equal to Rust (`0.0822 ms`)** and **peak RSS flat at `2,816 KiB`**.
- The remaining `p95`/`p99` gap (`2.208 / 2.903 ms` vs Rust `1.143 / 1.443 ms`) corresponds to the `20%` `/work` route hopping to a worker thread and back through the wake pipe on a single CPU (`taskset -c 0`).
