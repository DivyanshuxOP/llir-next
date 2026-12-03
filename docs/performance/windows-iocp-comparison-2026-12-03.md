# Windows HTTP comparison: IOCP, Rust, Go, and Node

Date: 2026-12-03
Environment: Windows on Intel Core i5-12500H (12 cores / 16 logical processors)
Purpose: compare the named native HTTP server fixtures under a fixed local CPU budget. This is not a compiler-only benchmark or a general language ranking.

## Method

- LLIR was built from the current workspace. The `LLIR_WIN_IOCP=1` case used plain-HTTP IOCP; `LLIR_WIN_IOCP=0` used the `WSAPoll` path. Both used `LLIR_EV_FAST_PATH=1`.
- The routes were `GET /bench` (two-byte `ok` body), `GET /json` (small JSON object), and `POST /echo` (4 KiB request body echoed byte-for-byte). Every response was checked for HTTP 200, matching `X-Request-Id`, and the expected response body. Fixtures closed keep-alive connections after response 64, matching the LLIR runtime behavior.
- LLIR, Go, Node, and Rust ran one at a time. Each server process was pinned to two logical CPUs (`0x3`); the Python 3.12 async client was pinned to two other logical CPUs (`0xC`). The client used 32 persistent tasks, 16 loopback source addresses (`127.0.0.2`–`127.0.0.17`), 250 ms to warm clients, and a two-second scored window.
- Five rounds were run for every server/route pair with the tracked harness in [`benchmarks/http/windows/`](../../benchmarks/http/windows/README.md), alternating the order of LLIR IOCP on/off and rotating the competitor order. Results below are per-server/per-route medians over five runs. RSS is the maximum peak working set reported by Windows for those runs; CPU is median process CPU time divided by sample wall time. The rerun also records load-generator CPU; it used about one CPU core, which limits the throughput conclusions.
- The Go 1.22.2 fixture used `net/http`; Node was v25.9.0 using `node:http`. The Rust compiler was 1.99.0; its fixture is a custom fixed 16-worker blocking server, not Tokio/Hyper. The test was Windows loopback only.
- `TIME_WAIT` was recorded before and after each sample; the maximum observed count was 14,165. All 75 included samples in the rerun had zero connect or exchange errors.

The Python client is closed-loop: each task sends a request after receiving the previous response. It measures round-trip latency and validates responses, but it does not schedule requests at an open-loop arrival rate. It can therefore limit throughput and hide queueing that an open-loop load generator would reveal. Treat these results as a bounded local comparison, not as tail-latency SLO evidence.

## Results

Numbers are median requests per second (median p99 milliseconds) over five rounds.

| Server fixture | GET `/bench` | GET `/json` | POST `/echo` 4 KiB | Median server CPU cores | Peak RSS |
|---|---:|---:|---:|---:|---:|
| LLIR, IOCP on | 10,038 (9.40 ms) | 9,230 (8.35 ms) | 10,724 (8.27 ms) | 0.73 / 0.79 / 1.04 | 6.17 MiB |
| LLIR, IOCP off (`WSAPoll`) | 5,615 (31.45 ms) | 6,238 (31.17 ms) | 5,560 (32.01 ms) | 0.39 / 0.43 / 0.33 | 5.61 MiB |
| Rust, custom 16-worker pool | 7,463 (126.23 ms) | 8,375 (115.78 ms) | 9,351 (98.59 ms) | 0.40 / 0.42 / 0.47 | 9.64 MiB |
| Go 1.22.2 (`net/http`) | 9,381 (8.67 ms) | 10,194 (6.98 ms) | 9,097 (9.56 ms) | 0.75 / 0.75 / 1.09 | 20.35 MiB |
| Node 25.9.0 (`node:http`) | 12,166 (8.92 ms) | 11,957 (9.38 ms) | 10,209 (11.32 ms) | 0.89 / 0.92 / 1.08 | 57.36 MiB |

CPU values are median process CPU cores for `/bench`, `/json`, and `/echo`, in that order. The load generator itself used median 1.08, 1.11, and 1.07 CPU cores for those routes, respectively.

## Interpretation and limits

- Under these settings, IOCP delivered 1.79× the WSAPoll `/bench` throughput, 1.48× `/json`, and 1.93× 4 KiB echo throughput.
- LLIR IOCP throughput was below Go and Node on `/bench` and `/json`; on `/echo`, LLIR exceeded Go and was close to Node. The client used around one CPU core, so these numbers do not show each server's unconstrained maximum.
- The custom Rust fixture has a fixed worker pool with 16 threads and p99 values near 99–126 ms at 32 clients. This result should not be generalized to async Rust frameworks or other Rust services.
- The table compares complete fixtures, not language implementations. Routes and payloads are matched, but request parsing, server architecture, and library choices differ.
- No TLS, database workload, internet network, open-loop offered load, long soak, or production service was measured. Use a separate mixed-traffic and open-loop benchmark before drawing deployment or SLO conclusions.
- Raw JSON output is written under ignored `target/benchmarks/windows/`; rerun the documented harness to produce machine-specific raw data. The tracked fixture sources and runner make the workload reproducible, but the exact machine-run JSON is not committed.

## Related research

- [LANCET (USENIX ATC 2019)](https://www.usenix.org/conference/atc19/presentation/kogias-lancet) discusses open-loop tail-latency measurement and client-side limits.
- [Observer Effect and Measurement Bias in Performance Analysis](https://sape.inf.usi.ch/publications/cu-cs-1042-08.html) explains how instrumentation and environment choices can bias results.
- See [public performance research notes](llir-public-research-notes-2026-12-03.md) for HTTP, event-loop, and SQLite primary references.
