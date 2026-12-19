# Open-Loop Linux Mixed-Route Benchmark with Response Headers (2026-12-19)

**Raw data**: [open-loop-linux-2026-12-19-resp-header.json](open-loop-linux-2026-12-19-resp-header.json)  
**Harness**: [benchmark_open_loop_linux.py](../../scripts/benchmark_open_loop_linux.py), schema 2, harness `2026-12-20.1`  
**Source provenance**: commit `b2266a8d925a0ed00f81189557edfb4e33a6199c`, dirty worktree, source SHA-256 `3acb4d77d5c33f8f5ef88525f0966f42f0ce0e024232f94021d9d236fee525b7`  
**Compiler**: `llirc 1.0.0`, binary SHA-256 `063c5236d6570bc036539d2e0881e7e86bf3e69e5759389eff950700741158d9`  
**Tool versions**: Rust `1.100.1`, Go `1.22.2`, Node `18.19.1`, Python `3.12.3`  
**Environment**: WSL2 Linux `6.6.87.2-microsoft-standard-WSL2` (`x86_64`), LLIR server pinned to CPU 0, load generator pinned to CPUs 2–5. Offered load was 300 requests/second with 80% `/fast` and 20% `/work`, using two warm-up and ten scored rounds of 1.5 seconds each. Each runtime received 4,500 scored requests. RSS uses `/proc/<pid>/status` `VmHWM`, the process high-water mark.

## What was measured

The LLIR fast route echoes `X-Req-Id` via `RespHeader` and responds with `fast:ok`. The `/work` route performs 200 iterations of identical bounded integer arithmetic and responds with the resulting value. The harness verifies HTTP status, exact echoed request ID, and exact response body for every request. The arithmetic operands were chosen to stay within signed 32-bit range so the fixture has matching results across runtimes.

The runtime change under test adds `RespHeader` to the compiler-proven event-loop fast-path allowlist. The mixed-route regression test confirms the generated inline handler contains the response-header operation and exercises both the fast route and worker-backed route. Blocking work and loops remain on the worker path. The same executable was also tested with `LLIR_EV_FAST_PATH=0` to measure the inline path's effect.

## Results

All six implementation/configuration rows completed 4,500/4,500 requests with zero validation errors and zero drops.

| Runtime | Median throughput (req/s) | p50 (ms) | p95 (ms) | p99 (ms) | CPU per successful request (ms) | Peak RSS (KiB) |
|---|---:|---:|---:|---:|---:|---:|
| LLIR (`--fast ServeEv`) | 300.37 | 0.706 | 1.925 | 2.143 | 0.0644 | 2,816 |
| LLIR (event fast path disabled) | 300.11 | 1.740 | 2.115 | 2.506 | 0.0844 | 2,816 |
| Rust (`rustc -O`, `TcpListener`) | 300.35 | 0.702 | 1.062 | 1.379 | 0.0822 | 2,176 |
| Go (`net/http`) | 300.32 | 0.692 | 0.999 | 1.254 | 0.1133 | 11,392 |
| Node.js (`http`) | 300.27 | 0.884 | 1.401 | 2.069 | 0.3289 | 73,704 |
| Python (`ThreadingHTTPServer`) | 300.31 | 0.857 | 1.194 | 1.624 | 0.1178 | 19,712 |

## Interpretation and limits

- Enabling the event fast path reduced LLIR p50 from 1.740 ms to 0.706 ms (59.4%), p95 from 2.115 ms to 1.925 ms (9.0%), and p99 from 2.506 ms to 2.143 ms (14.5%). CPU/request fell from 0.0844 ms to 0.0644 ms (23.7%), while VmHWM stayed at 2,816 KiB.
- In the cross-runtime run, LLIR p50 was within 0.004 ms of Rust, and measured CPU/request was lower for LLIR by 0.0178 ms. LLIR p95/p99 exceeded Rust by 0.863/0.764 ms, and LLIR VmHWM was 640 KiB higher. This is a mixed result, not an overall win over Rust.
- At this offered load, all implementations sustained approximately 300 requests/second. This is a latency/resource comparison at a fixed rate, not a maximum-throughput or saturation test.
- The result is limited to these small HTTP fixtures, this WSL2 host, one server CPU, connection-close requests, and the stated traffic mix. It does not establish an overall language or framework ranking, nor that LLIR is generally faster than Rust.
- The preceding 2026-12-19 report's numbers are not directly comparable because this run uses strict response validation, correct HTTP request framing in the Rust fixture, process VmHWM instead of periodic RSS samples, and integer arithmetic chosen to avoid cross-language overflow differences.
- The initial run with the strict validator found a fixture mismatch and was discarded. Only the final zero-error run is reported here.

## Next performance work

Profile tail latency with queue-wait, worker-handoff, request-buffer-copy, and rejection counters, then measure keep-alive and saturation traffic. Separately test bounded per-worker arena retention against the current per-request cleanup, with strict RSS ceilings and ASan/LSan coverage. For compile-time CPU/RAM, instrument function-type inference pass counts and benchmark generated programs with increasing function counts before changing signature-map storage. Keep the inline fast path restricted to operations that codegen can prove bounded and nonblocking. Run repeated measurements on native Linux before making release-wide claims.
