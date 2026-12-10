# LLIR CLI and HTTP Benchmark Report (2026-12-08)

**Harness:** `scripts/benchmark_cli_http.py`  
**Fixtures:** `benchmarks/cli_http/cli_sum.{llir,rs,js,py}` and `benchmarks/cli_http/http_api.{llir,rs,js,py}`

## 1. WSL2 Ubuntu (`Linux-6.6.87.2-microsoft-standard-WSL2-x86_64-with-glibc2.39`)

### CLI (`cli_sum`, 10-run median cold start, output `149995000`)

| Runtime | Source bytes | Binary bytes | Median (ms) |
|---|---:|---:|---:|
| LLIR | 97 | 14,736 | 0.97 |
| Rust (`rustc -O`) | 141 | 4,492,928 | 1.35 |
| Python | 63 | — | 60.67 |
| Node.js | 87 | — | 164.18 |

### Sequential 1-Connection HTTP (`http_api`, 2,000 keep-alive requests)

| Runtime | Source bytes | Binary bytes | Req/s | p50 (µs) | p95 (µs) |
|---|---:|---:|---:|---:|---:|
| LLIR (`epoll` + fast-path) | 212 | 51,688 | 1,609.0 | 561.8 | 878.5 |
| Rust (`rustc -O`) | 1,229 | 4,547,712 | 1,654.2 | 546.6 | 1,026.0 |
| Node.js | 387 | — | 1,158.2 | 845.9 | 1,092.9 |
| Python | 707 | — | 22.7 | 43,995.3 | 44,509.6 |

### Concurrent 16-Thread HTTP (`http_api`, 8,000 requests via Python client)

| Runtime | Req/s | p50 (µs) | p95 (µs) |
|---|---:|---:|---:|
| LLIR | 2,797.2 | 4,302.7 | 12,620.0 |
| Rust | 2,766.5 | 4,356.1 | 13,305.0 |
| Node.js | 3,016.9 | 4,020.4 | 11,698.0 |
| Python | 346.1 | 44,000.6 | 44,789.4 |

## 2. Windows 11 (`Windows-11-10.0.26300-SP0`) — IOCP Inline `send()` + `recv()` A/B

Seven alternating cycles (`2,000` sequential keep-alive requests per cycle) comparing `http_api.llir` (`90,624 B` binary) against `http_api.rs` (`4,535,296 B` binary):

- **Before inline `recv()` (`send()` fast-path only, 7-cycle median):** LLIR `1,408.4 req/s` (`p50 = 468.3 µs`) vs Rust `2,693.1 req/s` (`p50 = 346.9 µs`).
- **After inline `send()` + `recv()` fast-path (7-cycle median):** LLIR **`2,197.3 req/s` (`p50 = 212.7 µs`)** vs Rust `5,404.3 req/s` (`p50 = 123.2 µs`).
- **Safety:** `cargo test -p llirc --test security_audit_tests -- --test-threads=4` passed **84/84** after the final IOCP edit.
