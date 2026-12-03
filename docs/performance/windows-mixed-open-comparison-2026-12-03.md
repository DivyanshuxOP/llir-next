# Windows open-loop mixed HTTP comparison

Date: 2026-12-03
Environment: Windows 11, Intel Core i5-12500H, 16 logical processors.
Purpose: observe fast-route latency while a persistent slow route shares the same service. This is a comparison of the checked-in server fixtures, not a language ranking.

## Method

- The tracked [Windows benchmark package](../../benchmarks/http/windows/README.md) was used. Its Go load generator schedules requests independently of response completion, holds persistent HTTP connections, and bounds in-flight requests at 512.
- Each five-second sample offered 80% `GET /bench` and 20% `GET /slow`. `/bench` returns `ok`; `/slow` waits 20 ms and returns `slow`. Each response was checked for status 200, the exact per-request `X-Request-Id`, and the expected body.
- Offered rates were 1,000, 3,000, and 6,000 requests/second, with three rounds per server and rate (45 samples total). A server sample ran at a time. Server processes used CPU mask `0x3` (two logical CPUs); the Go load generator used disjoint mask `0xFC` (six logical CPUs). Six client CPUs were assigned to keep request generation from becoming the two-CPU server's bottleneck.
- The fixtures were LLIR IOCP on, LLIR IOCP off (`WSAPoll`), a custom 16-thread Rust blocking server, Go `net/http`, and Node `node:http`. Go was 1.22.2, Rust compiler 1.99.0, Node 25.9.0, and LLIR 1.0.0.
- Scheduler p95 lag stayed at or below 1.53 ms for every rate/server group; actual generated rates remained close to their targets. The bounded generator dropped arrivals when 512 requests were already in flight. Each result records generator drops separately from server timeouts, I/O errors, and non-200 responses. The first LLIR non-200 response observed during overload was HTTP 503.
- Latency is measured from the request's scheduled arrival through response completion. The tables show the median of three per-sample p95 values. Completed request rates are medians per route class. Raw samples and machine details remain under ignored `target/benchmarks/windows/`.

## Results

### 1,000 offered requests/second

| Fixture | Fast completed/s | Fast p95 | Slow completed/s | Slow p95 | Queue drops / errors |
| --- | ---: | ---: | ---: | ---: | --- |
| LLIR, IOCP on | 800 | 1.43 ms | 200 | 36.11 ms | 0 / 0 |
| LLIR, IOCP off | 800 | 2.33 ms | 200 | 37.37 ms | 0 / 0 |
| Rust, custom 16-thread pool | 800 | 1.37 ms | 200 | 21.93 ms | 0 / 0 |
| Go `net/http` | 800 | 1.41 ms | 200 | 22.54 ms | 0 / 0 |
| Node `node:http` | 800 | 1.41 ms | 200 | 22.06 ms | 0 / 0 |

### 3,000 offered requests/second

| Fixture | Fast completed/s | Fast p95 | Slow completed/s | Slow p95 | Drops / notable errors across 3 rounds |
| --- | ---: | ---: | ---: | ---: | --- |
| LLIR, IOCP on | 2,400 | 1.53 ms | 558 | 528.86 ms | 0 drops / 604 HTTP 503 |
| LLIR, IOCP off | 2,400 | 19.86 ms | 560 | 531.33 ms | 0 drops / 608 HTTP 503 |
| Rust, custom 16-thread pool | 2,376 | 1.48 ms | 594 | 22.08 ms | 1,574 drops / 1,511 timeouts, 170 I/O errors |
| Go `net/http` | 2,400 | 0.91 ms | 600 | 21.76 ms | 0 drops / 0 errors |
| Node `node:http` | 2,400 | 2.00 ms | 600 | 23.57 ms | 0 drops / 0 errors |

### 6,000 offered requests/second

| Fixture | Fast completed/s | Fast p95 | Slow completed/s | Slow p95 | Drops (median) / errors summed over 3 rounds |
| --- | ---: | ---: | ---: | ---: | --- |
| LLIR, IOCP on | 4,665 | 13.58 ms | 561 | 541.52 ms | 622 drops / 9,201 HTTP 503, 240 I/O errors |
| LLIR, IOCP off | 4,598 | 46.43 ms | 544 | 561.30 ms | 777 drops / 8,245 HTTP 503, 5,018 I/O errors |
| Rust, custom 16-thread pool | 2,339 | 1.93 ms | 591 | 24.23 ms | 13,998 drops / 3,960 timeouts, 80 I/O errors |
| Go `net/http` | 4,664 | 51.66 ms | 1,168 | 82.65 ms | 824 drops / 309 I/O errors |
| Node `node:http` | 4,615 | 38.69 ms | 1,154 | 71.39 ms | 496 drops / 3,350 I/O errors |

The raw summary also records p99, server and load-generator CPU cores, peak server RSS, scheduler lag, and uncompleted work. At 6,000 req/s, LLIR IOCP median server CPU was 0.62 cores and peak RSS 8.66 MiB; the generator used 2.56 cores median. The matching `WSAPoll` values were 0.46 server cores and 7.92 MiB peak RSS.

## Interpretation and next optimization target

- At 3,000 req/s, LLIR IOCP kept the fast route near 1.5 ms p95 while its slow route accumulated roughly half a second of p95 latency and began returning 503 responses. This points to saturation in the blocking worker lane while the fast path continues to serve short requests.
- At 6,000 req/s, IOCP's fast-route p95 was about 3.4 times lower than `WSAPoll` (13.58 vs 46.43 ms), while both modes handled only about 550 slow requests/second and produced many 503 responses. The fast route remained more responsive, but it did not eliminate slow-worker saturation.
- Go and Node completed about 1,150–1,170 slow requests/second at 6,000 offered req/s in this fixture. Their fast-route p95 also rose to 39–52 ms; Node had more I/O errors in this run. The Rust fixture's fixed worker pool and persistent connection model caused substantial drops/timeouts at higher rates. None of these figures generalizes to other implementations of those languages.
- The clearest next performance task is to inspect LLIR's blocking worker capacity and overload/backpressure behavior under `Sleep`-like handlers, while preserving the inline fast-route path. Repeat this bounded mixed test after a change; treat the 6,000 req/s row as overload behavior, not sustainable capacity.

The Windows sleep and worker-count follow-up is documented in [the follow-up report](windows-sleep-workers-followup-2026-12-03.md). It confirms the sleep-timing fix and records the remaining 6,000 req/s tuning limits.

## Limits

This was a local Windows loopback test with one synthetic 20 ms slow route, no TLS, database work, WAN latency, or long soak. The six-CPU Go generator intentionally had more CPU than each two-CPU server. The work queue limit can drop arrivals at high offered rates, and the report shows those separately. This run is useful for queueing behavior and route isolation, not a production SLO or general performance ranking.
