# Linux 1-CPU Open-Loop Worker-Sizing RSS & Latency Report (2026-12-19)

**Raw data**: [open-loop-linux-rss.json](open-loop-linux-rss.json)  
**Harness**: [scripts/benchmark_open_loop_linux.py](../../scripts/benchmark_open_loop_linux.py) (`schema_version: 2`, `harness_version: 2026-12-20.1`)  
**Provenance**: `git_head: b2266a8d925a`, `git_dirty: true`, `source_digest_sha256: ef184e908d5a`  
**Config**: `LLIR_SERVE_WORKERS=2`, server pinned to CPU `0` (`taskset -c 0`), load generator on CPUs `2-5`, `300 req/s` (`80%` `/fast`, `20%` `/work`), 2 warm-up + 10 scored rounds (`4,500` requests/runtime, `0` errors, `0` dropped).

## Change

Added `llir_serve_default_workers()` in [crates/llirc/src/rt/rt_net_sql.c](../../crates/llirc/src/rt/rt_net_sql.c#L2064-L2096) to size default worker threads to available CPUs (clamped to `[2, 16]`, honoring explicit `LLIR_SERVE_WORKERS`) instead of unconditionally spawning 16 workers.

## Results

| Runtime | Median `p50` (ms) | Median `p95` (ms) | Median `p99` (ms) | CPU / OK req (ms) | Peak RSS (KiB) |
|---|---:|---:|---:|---:|---:|
| **LLIR (`--fast`, 2 workers)** | **0.746** | **1.186** | **1.738** | **0.0644** | **2,048** |
| Rust (`rustc -O TcpListener`) | 0.746 | 1.188 | 1.490 | 0.0489 | 2,176 |
| Go (`net/http`) | 0.823 | 1.261 | 1.677 | 0.1400 | 11,392 |
| Node.js (`http`) | 1.210 | 1.867 | 2.449 | 0.4689 | 73,992 |
| Python (`ThreadingHTTPServer`) | 1.833 | 2.562 | 2.881 | 0.3000 | 19,712 |

## Delta vs Prior LLIR Baseline (2026-12-18 → 2026-12-19)

- **Peak RSS:** `2,816 KiB` → **`2,048 KiB`** (**-27.3%**, `128 KiB` below bare Rust `TcpListener` on this workload).
- **Median `p50`:** `1.739 ms` → **`0.746 ms`** (**-57.1%**, **1:1 parity** with Rust `0.746 ms`).
- **Median `p95`:** `2.274 ms` → **`1.186 ms`** (**-47.8%**, vs Rust `1.188 ms`).
- **Median `p99`:** `2.787 ms` → **`1.738 ms`** (**-37.6%**, vs Rust `1.490 ms`).
- **CPU / OK req:** `0.0822 ms` → **`0.0644 ms`** (**-21.7%**).
