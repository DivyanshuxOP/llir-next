# `PERF07` — HTTP Serving Mode & Rust Comparison (`2026-12-20`)

Measured with [benchmark_http_a4.py](../../scripts/benchmark_http_a4.py) (fixed `--cap=net` → `--cap=net,env`) on Windows 11 x64 (`target/release/llirc.exe`).

| Config | `req/s` | `p50` (ms) | `p95` (ms) | `p99` (ms) | Mcycles | Peak MiB | Errors |
|---|---:|---:|---:|---:|---:|---:|---:|
| `rust (-O)` | `7,039` | `0.73` | `1.92` | `2.89` | `96.33` | `5.10` | `0` |
| **`LLIR default`** | **`8,704`** | **`0.70`** | **`1.84`** | **`3.25`** | `145.42` | `6.05` | **`0`** |
| `workers=1` | `5,970` | `1.05` | `2.75` | `4.44` | `161.56` | `5.26` | `0` |
| `workers=2` | `4,809` | `1.28` | `3.45` | `5.36` | `213.86` | `5.21` | `0` |
| `workers=4` | `5,292` | `0.95` | `3.09` | `4.81` | `179.94` | `5.25` | `0` |
| `max_conns=32` | `5,004` | `1.25` | `3.32` | `4.35` | `210.18` | `5.69` | `0` |
| `keepalive=2000ms` | `4,473` | `0.73` | `6.22` | `11.93` | `183.25` | `5.80` | `0` |
| `fast_path=0` | `4,598` | `1.04` | `4.64` | `8.78` | `231.98` | `5.95` | `0` |
| `fast_path=1` | `4,137` | `0.31` | `9.36` | `20.50` | **`160.26`** | `5.57` | `0` |

## Findings
- **`LLIR default`** achieves **`8,704 req/s`** (`+23.7%` vs `rust (-O)` at `7,039 req/s`), `p50=0.70 ms`, `p95=1.84 ms`, `p99=3.25 ms`, **`0` errors**.
- **`fast_path=1`** cuts total CPU cycles by **`30.9%`** vs `fast_path=0` (`231.98` → `160.26` Mcycles) and lowers `p50` to `0.31 ms` and peak RSS to `5.57 MiB` (tradeoff: higher `p99`).
- All configs stay well inside the A3 `p99 ≤ 50 ms` and `RSS ≤ 32 MiB` ceilings.
