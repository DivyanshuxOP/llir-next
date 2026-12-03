# Windows sleep and blocking-worker follow-up

Date: 2026-12-03. This follow-up measures the fix for the blocking-route saturation reported in [the mixed open-loop comparison](windows-mixed-open-comparison-2026-12-03.md).

## Change

- Windows `llir_sleep` now waits on a high-resolution waitable timer when the OS supports it. It closes the timer handle on every path and falls back to `Sleep` if timer creation or arming is unavailable.
- `LLIR_SERVE_WORKERS` can set the event and legacy blocking pools to `1..64` workers. The default remains 16; out-of-range or malformed values use the default.
- The mixed-load runner accepts `--llir-workers` and `--llir-only`, and writes the chosen worker count to its metadata.

## Timing and 3,000 requests/second

A Windows `QueryPerformanceCounter` probe measured 120 calls to the previous `Sleep(20)` implementation at **31.33 ms average**, **31.20 ms median**, and **32.15 ms p95**. The new strict-C ASan/UBSan regression test measured a **20.46 ms median** over nine calls with a high-resolution timer available.

Three isolated five-second samples per IOCP mode offered 3,000 requests/second (2,400 fast and 600 sleeping). With 16 workers, both modes completed all requests in every sample, with no HTTP errors or client drops. Median per-sample p95 was:

| Mode | Fast p95 | Slow p95 | Slow completed/s | Peak RSS |
| --- | ---: | ---: | ---: | ---: |
| IOCP on | 1.45 ms | 22.57 ms | 600 | 7.55 MiB |
| IOCP off | 1.72 ms | 27.49 ms | 600 | 6.13 MiB |

This removes the previous 16-worker saturation at 3,000 offered requests/second, where slow-route p95 was about 529 ms with HTTP 503 responses.

## 6,000 requests/second and worker tuning

At 6,000 offered requests/second, the default 16-worker pool remains below the offered 1,200 slow requests/second. In three samples, IOCP-on slow throughput had a **702 requests/second median**, slow p95 had a **487 ms median**, and HTTP 503 responses occurred in all samples.

With `LLIR_SERVE_WORKERS=32`, the three IOCP-on samples had a **1,196 requests/second median** for the slow route and a **95.5 ms median** slow p95. None returned HTTP 503; one sample had a client timeout. The individual slow p95 values varied widely (**22.7, 95.5, and 288.9 ms**), and the bounded load generator dropped arrivals in one sample after reaching its 512-request in-flight cap. Treat 32 workers as a workload-specific tuning option, not a universal default or a 6,000 requests/second SLO.

Results are from local Windows loopback with two server CPUs and a separate six-CPU Go generator. Raw JSON is retained in ignored `target/benchmarks/windows/mixed-workers*-20261203*.json` files. The broader 48-worker run showed generator scheduling lag and was excluded from capacity conclusions.

## Verification

- Windows: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace --quiet -- --test-threads=4` passed.
- Local WSL Ubuntu: `cargo test --workspace --locked --quiet --target-dir target_wsl_verify -- --test-threads=4` passed.
- Both new C regression harnesses compile with strict C11 warnings-as-errors and ASan+UBSan.
