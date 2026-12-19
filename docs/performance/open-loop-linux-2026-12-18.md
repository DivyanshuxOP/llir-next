# Gate 2: Linux Open-Loop Mixed Fast/Work HTTP Benchmark (2026-12-18)

**Raw data**: [open-loop-linux-2026-12-18.json](open-loop-linux-2026-12-18.json)  
**Harness**: [scripts/benchmark_open_loop_linux.py](../../scripts/benchmark_open_loop_linux.py)  
**Environment**: WSL2 Linux `6.6.87.2-microsoft-standard-WSL2` (`x86_64`), server pinned to CPU `0` (`taskset -c 0`), load generator pinned to CPUs `2-5`, `300 req/s` offered rate (`80%` `/fast`, `20%` `/work`), 2 warm-up rounds + 10 scored rounds (`4,500` total requests per runtime).

| Runtime | OK / Err / Drop | Median Throughput (req/s) | Median p50 (ms) | Median p95 (ms) | Median p99 (ms) | CPU / OK req (ms) | Peak RSS (KiB) |
|---|---:|---:|---:|---:|---:|---:|---:|
| LLIR (`--fast` `Serve`) | 4500 / 0 / 0 | 300.09 | 1.739 | 2.274 | 2.787 | 0.0822 | 2,816 |
| Rust (`rustc -O TcpListener`) | 4500 / 0 / 0 | 300.35 | 0.601 | 0.988 | 1.262 | 0.0622 | 2,176 |
| Go (`net/http`) | 4500 / 0 / 0 | 300.35 | 0.673 | 0.946 | 1.130 | 0.1022 | 11,392 |
| Node.js (`http`) | 4500 / 0 / 0 | 300.28 | 0.837 | 1.269 | 1.757 | 0.2911 | 73,132 |
| Python (`ThreadingHTTPServer`) | 4500 / 0 / 0 | 300.30 | 0.879 | 1.285 | 1.679 | 0.1156 | 19,456 |

## Observations

- **Memory & CPU/req**: LLIR used `2,816 KiB` peak RSS (`4.0×` less than Go, `6.9×` less than Python, `26.0×` less than Node.js, and `+640 KiB` vs bare Rust `TcpListener`) and `0.0822 ms` CPU per successful request (`19.6%` less CPU/req than Go `net/http`).
- **Tail latency**: LLIR's p50/p95/p99 (`1.739 / 2.274 / 2.787 ms`) was higher than Rust (`0.601 / 0.988 / 1.262 ms`) and Go (`0.673 / 0.946 / 1.130 ms`) under `Connection: close` open-loop arrivals, making accept/socket-teardown latency a concrete profiling target.
