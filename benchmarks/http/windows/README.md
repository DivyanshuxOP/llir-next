# Windows HTTP fixture comparison

This harness compares five concrete server configurations on one Windows machine:

- LLIR plain HTTP with IOCP enabled
- LLIR plain HTTP with IOCP disabled (`WSAPoll`)
- The checked-in Rust fixed worker-pool server
- Go `net/http`
- Node `node:http`

It is a reproducible comparison of these fixtures, not a ranking of languages or frameworks. The Rust fixture is not Tokio/Hyper. The client is a closed-loop Python workload, so the results do not establish open-loop capacity or production tail-latency guarantees.

## Build

Requirements: Windows, Rust/Cargo, Python 3.10+, Node.js, and either Go on Windows `PATH` or WSL with Go installed. The LLIR compiler's normal native C toolchain requirements also apply. The build script uses WSL to cross-build the Go fixture for Windows when native Go is absent.

From the repository root in PowerShell:

```powershell
.\benchmarks\http\windows\build.ps1
```

The generated executables and a placeholder SQLite path go under `target\benchmarks\windows\`, which is build output and should not be committed.

## Run

```powershell
python .\benchmarks\http\windows\run.py --rounds 5 --seconds 2 --clients 32 --source-count 16
```

By default the harness pins the server to logical CPUs in mask `0x3` and itself to `0xC`; those masks must be nonzero, disjoint, and available on the machine. Override them for another CPU layout, for example:

```powershell
python .\benchmarks\http\windows\run.py --server-mask 0x3 --client-mask 0xC --output target/benchmarks/windows/custom.json
```

The runner refuses to overwrite an existing result file. Raw samples and a per-fixture median summary are written as JSON under `target\benchmarks\windows\`. It records tool versions, machine details, CPU masks, request errors, latency percentiles, server and client CPU use, peak server working set, and Windows `TIME_WAIT` counts. A sample with client errors is retried; only a zero-error sample is included, and earlier failed-attempt counts are retained in the raw record.

## Mixed open-loop traffic

Use the separate open-loop runner to offer a fixed arrival rate independent of response completion. It mixes 80% `GET /bench` with 20% `GET /slow`; the slow handler waits 20 ms. A Go load generator sends requests at the scheduled arrival times, uses persistent HTTP connections, and bounds in-flight requests. Each response must match its request ID and body. The report separates schedule-to-response latency from client dispatch delay and request service time. In-flight-limit drops, timeouts, incomplete work, generator scheduling lag, CPU, and RSS are recorded.

```powershell
python .\benchmarks\http\windows\run_mixed_open.py --rates 1000,3000,6000 --rounds 3 --seconds 5 --max-inflight 512
```

For a worker-count A/B, pass `--llir-workers 32` (valid range `1..64`). The selected value is stored in the result metadata; the default remains 16.

The default workload is bounded to three five-second samples per rate and fixture. It pins each server to CPUs `0x3` and the load generator to `0xFC` (six separate logical CPUs on the documented 16-thread test machine); adjust both masks for a different machine. Results are machine-specific; inspect `scheduler_lag_ms_p95`, `client_cpu_cores`, in-flight-limit drops, timeouts, response validation errors, and incomplete requests before interpreting server capacity. If the generator misses its arrival schedule or saturates its CPU budget, the run cannot establish server capacity.

## Workload and checks

The benchmark covers:

| Case | Request | Expected response |
| --- | --- | --- |
| `bench_ka` | `GET /bench` | `ok` |
| `json_ka` | `GET /json` | Fixed JSON object |
| `echo_4k_ka` | `POST /echo`, 4 KiB | Exact byte-for-byte echo |

Each response must have status 200, echo the request's `X-Request-Id`, and match its expected body. The client uses persistent connections and one in-flight request per task. The server fixtures close a connection after a bounded number of responses. LLIR IOCP on/off order alternates, and competitor order is rotated by deterministic shuffle.

## Published run

The initial five-round run and its limitations are documented in [the comparison report](../../../docs/performance/windows-iocp-comparison-2026-12-03.md). That report predates this packaged harness; rerun the commands above to create a fresh result set from the tracked fixtures.

The bounded mixed open-loop results are in [the mixed-traffic report](../../../docs/performance/windows-mixed-open-comparison-2026-12-03.md).
