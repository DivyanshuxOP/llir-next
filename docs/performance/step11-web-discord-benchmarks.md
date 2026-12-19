# Step 11 — Web & Discord 5-Round Benchmark Report (Matched Workloads)

**Harness:** `scripts/benchmark_step11.py`  
**Raw evidence (local `target/benchmarks/`):** `step11-windows.json`, `step11-wsl.json`  
**Method:** 5 interleaved rounds on `127.0.0.1`, warmup before measurement, zero-error verification (`total_errors = 0` across all runs), reporting medians and tail percentiles (`p50`/`p95`/`p99`) plus peak RSS.

> **Methodology notes:**
> - Section 1 (`GET /json`) compares **matched static JSON responses** (`{"ok":1,"msg":"hello"}`, 22 bytes, no DB) across LLIR (`--cap=net`), Rust (`rustc -O`, `std::net::TcpListener`), Node (`node:http`), and Python (`http.server`). Go is omitted because `go` is not installed in this environment.
> - Section 1 uses an 8-worker Python `http.client` driver, which caps peak client-side throughput around ~3.6k req/s on Windows; treat the Windows `/json` numbers as client-paced parity rather than server saturation.
> - Section 2 (`GET /api/readyz`) measures LLIR executing a live SQLite `SELECT 1 AS ok` per request separately.

## 1. Matched Pure-JSON HTTP Endpoint (`GET /json`, 8 clients, 800 req/round x 5)

| Platform | Target | Median req/s | p50 (ms) | p95 (ms) | p99 (ms) | Errors | Peak RSS (MiB) |
|---|---|---:|---:|---:|---:|---:|---:|
| Windows 11 (16 CPU) | LLIR (`llir_json`) | 3,627.4 | 1.684 | 5.242 | 8.122 | 0 | 6.76 |
| Windows 11 (16 CPU) | Rust (`rustc -O`, `std::net`) | 3,538.3 | 1.391 | 5.875 | 8.186 | 0 | 9.62 |
| Windows 11 (16 CPU) | Node `node:http` | 3,164.3 | 1.521 | 6.013 | 11.394 | 0 | 58.19 |
| Windows 11 (16 CPU) | Python `http.server` | 3,621.3 | 1.152 | 5.036 | 10.874 | 0 | 5.68 |
| WSL2 Ubuntu (16 CPU) | LLIR (`llir_json`) | 3,171.6 | 1.909 | 5.742 | 8.025 | 0 | 2.25 |
| WSL2 Ubuntu (16 CPU) | Rust (`rustc -O`, `std::net`) | 3,275.7 | 1.884 | 5.635 | 7.518 | 0 | 2.12 |
| WSL2 Ubuntu (16 CPU) | Node `node:http` | 2,189.9 | 2.845 | 7.156 | 11.039 | 0 | 56.84 |
| WSL2 Ubuntu (16 CPU) | Python `http.server` | 180.6 | 44.085 | 46.556 | 48.461 | 0 | 19.12 |

## 2. LLIR SQLite Readiness Endpoint (`GET /api/readyz`, live `SELECT 1`, 8 clients x 5)

| Platform | Median req/s | p50 (ms) | p95 (ms) | p99 (ms) | Errors | Peak RSS (MiB) |
|---|---:|---:|---:|---:|---:|---:|
| Windows 11 | 2,723.4 | 2.876 | 4.645 | 5.770 | 0 | 9.39 |
| WSL2 Ubuntu | 1,729.5 | 3.792 | 8.927 | 13.285 | 0 | 5.50 |

## 3. Static Assets (`RespFile` + MIME + `Cache-Control`, 4 clients x 5 rounds)

| Platform | Asset | Median req/s | p50 (ms) | p95 (ms) | Errors | Peak RSS (MiB) |
|---|---|---:|---:|---:|---:|---:|
| Windows 11 | 4 KiB CSS (`/static/assets/app-4k.css`) | 1,364.6 | 2.446 | 4.553 | 0 | 9.39 |
| Windows 11 | 1 MiB Binary (`/static/assets/blob-1m.bin`) | 341.3 | 10.985 | 18.846 | 0 | 13.23 |
| WSL2 Ubuntu | 4 KiB CSS (`/static/assets/app-4k.css`) | 2,276.9 | 1.458 | 3.161 | 0 | 5.50 |
| WSL2 Ubuntu | 1 MiB Binary (`/static/assets/blob-1m.bin`) | 618.3 | 6.087 | 9.383 | 0 | 24.68 |

## 4. Form Decode Scaling (`UrlDec` + `web_form_parse`, 20 parses/run x 5 rounds)

| Input Size | Windows Median (ms) | Windows p95 (ms) | WSL2 Median (ms) | WSL2 p95 (ms) |
|---|---:|---:|---:|---:|
| 1,024 B | 12.49 | 87.898 | 1.58 | 2.044 |
| 16,384 B | 24.74 | 25.446 | 11.73 | 16.286 |
| 65,536 B | 168.97 | 196.403 | 153.44 | 233.318 |

## 5. Discord Gateway Event Dispatch (`discord_gateway_step`, 10,000 frames/run x 5 rounds)

| Platform | Frames / Run | Median (ms) | Throughput (events/sec) |
|---|---:|---:|---:|
| Windows 11 | 10,000 | 40.36 | 247,765.2 |
| WSL2 Ubuntu | 10,000 | 41.00 | 243,887.2 |
