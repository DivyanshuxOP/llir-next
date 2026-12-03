# Mixed fast and slow HTTP requests on two CPUs

## Setup

Linux under local WSL. Every server had the same two CPU affinity slots, with the client on two different slots. The loopback client maintained 12 fast clients and 12 slow clients concurrently. Both routes returned two bytes with HTTP 200 and the same request ID header. The slow route waited 20 ms before replying. The keep-alive fixtures closed after 64 requests. The fresh-connection client requested close on each call. The Rust fixture uses a custom HTTP/1 parser and one thread per connection, Go uses net/http, Node uses node:http, and Python uses stdlib ThreadingHTTPServer. This compares these fixtures under these settings.

Each scoring window lasted four seconds after a half-second warmup, with three rotated runs per server and mode. The client checked every successful status, response body and request ID. It counted timeouts at one second and tested slow/fast/slow ordering in one pipelined connection before every run. Reported p95 and p99 are per-class medians of run percentiles; they describe completed requests. Error and timeout totals include all three scored runs. The client is closed-loop, so slow route throughput is constrained by the injected wait and client count. These samples do not establish saturation capacity at a fixed offered rate.

Python's stdlib default listener backlog produced 171 fresh-connection and 19 keep-alive timeouts across the initial runs. The table uses a rerun with backlog 128 and TCP_NODELAY because the server normally writes the headers and body separately. The setting and run batch are part of that fixture. Raw JSON, harness, and fixture sources are in the local ignored directory target_mixed_http.

## Keep-alive results

| Server | Fast req/s | Fast p95 / p99 ms | Slow req/s | Slow p95 / p99 ms | Peak RSS MiB | CPU cores | Errors / timeouts |
|---|---:|---:|---:|---:|---:|---:|---:|
| llir | 14,451 | 1.99 / 2.87 | 565 | 22.42 / 23.84 | 2.75 | 0.61 | 0 / 0 |
| go | 17,673 | 1.15 / 1.63 | 574 | 21.53 / 22.24 | 11.50 | 1.10 | 0 / 0 |
| rust | 18,630 | 1.07 / 1.62 | 574 | 21.40 / 22.38 | 2.38 | 0.52 | 0 / 0 |
| node | 12,227 | 1.98 / 2.91 | 568 | 22.41 / 23.30 | 73.04 | 0.89 | 0 / 0 |
| python | 5,143 | 5.64 / 8.62 | 497 | 28.36 / 35.87 | 19.88 | 1.16 | 0 / 0 |

## Fresh-connection results

| Server | Fast req/s | Fast p95 / p99 ms | Slow req/s | Slow p95 / p99 ms | Peak RSS MiB | CPU cores | Errors / timeouts |
|---|---:|---:|---:|---:|---:|---:|---:|
| llir | 2,903 | 5.71 / 6.58 | 480 | 26.80 / 27.90 | 2.75 | 0.16 | 0 / 0 |
| go | 3,473 | 5.17 / 6.31 | 492 | 26.31 / 27.33 | 11.45 | 0.90 | 0 / 0 |
| rust | 3,437 | 5.58 / 7.37 | 490 | 27.43 / 29.33 | 2.38 | 0.61 | 0 / 0 |
| node | 3,614 | 4.93 / 6.42 | 504 | 25.97 / 27.81 | 90.28 | 0.88 | 0 / 0 |
| python | 1,510 | 10.74 / 11.73 | 404 | 32.29 / 33.38 | 19.71 | 0.96 | 0 / 0 |

Every server passed the ordering probe before all six scored runs. The tuned Python keep-alive result was 5,143 fast req/s, versus 280 with backlog 128 but TCP_NODELAY disabled. All reported fixtures had zero errors or timeouts.

## LLIR per-request work

Scored cross-server throughput came from the uninstrumented binaries. A separate standalone LLIR build measured the costs below with the same workload. Each measurement was one three-second run. Counters were read after graceful drain and include three requests from the ordering probe.

| Metric | Keep-alive | Fresh connection |
|---|---:|---:|
| Worker requests / completions | 30,256 / 30,256 | 8,075 / 8,075 |
| Queue transitions per request | 2 | 2 |
| Mean enqueue to worker start | 69.5 µs | 64.9 µs |
| Mean completion publish to event-loop dequeue | 70.8 µs | 204.7 µs |
| Header terminator scan positions visited per request | 169.9 | 159.6 |
| Request parser explicit copy bytes per request | 75.95 | 70.83 |
| Response capture explicit copy bytes per request | 113.92 | 109.00 |
| Ingress queue copy and pipeline compaction bytes per request | 0.014 | 0.053 |

Scan positions count candidate delimiter offsets, rather than the number of byte comparisons or the total effort of all parsers. Copy counters cover the named memcpy/memmove sites. They exclude allocator moves, helper and metadata copies outside those sites, and kernel copies. Timing covers queue residence and wakeup/scheduling effects. It excludes handler execution time. Both profiled runs had zero timed-out or failed requests.

The mostly non-pipelined load rarely copied ingress buffers at the worker handoff. For keep-alive, the two queue waits add about 140 µs on average, so validate any worker bypass with a controlled fast-route experiment rather than assuming it closes the full throughput gap. For fresh connections the completion waited approximately three times as long as in keep-alive. Measure the distribution of wake-to-dequeue time and accept batch lengths before making scheduling changes. This is separate from the previous unsuccessful experiment that removed the accept sleep.
