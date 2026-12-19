# LLIR runtime efficiency plan

**Status: Proposed targets.** Establish a baseline before changing defaults. Compare successful work under the same inputs, C/Rust settings, CPU budget, and connection limits on Windows and Linux.

## Goals

| Area | First measurable goal |
|---|---|
| Text CLI | Reduce incremental peak memory for the word-count fixture by at least 50% against its current build. Define incremental memory as fixture peak working set minus matching empty-program peak. Keep the fixture's exact answer |
| Allocation | Record allocations, allocated bytes, arena slab high-water marks, retained capacity, and peak RSS for CLI, JSON, and HTTP. Lower the measured hotspot's transient allocations by at least 25% |
| HTTP efficiency | Reduce CPU per successful request by at least 15% on one named HTTP workload. Keep p95 and p99 within 5% of baseline and retain successful throughput |
| Memory under load | Lower peak RSS by at least 20% on the mixed-route fixture under a fixed CPU and connection budget. Preserve response order and bound all queues and retained buffers |
| Regression gate | Use repeat trials and reject a reproducible slowdown above 5% in a critical fixture unless the trade-off is explicitly approved |

The Windows app comparison previously measured 12.63 MiB peak working set for LLIR word count and 5.47 MiB for Rust because LLIR materialized a vector of words. Adding `empty_control` and specializing `(VLen (Words expr))` to a streaming `llir_str_word_count` scan cut `word_count` on Windows (15 alternating runs) from `12.04 MiB` (`7.14 MiB` incremental) to `4.96 MiB` (`0.06 MiB` incremental vs Rust's `0.05 MiB`), `41.67` → `13.33 Mcycles`, and `16.38` → `6.94 ms`. [Comparison fixtures](../benchmarks/app_compare/README.md)

## Work order

1. **Measure.** Extend the paired harness to report process wall time, peak RSS, CPU time or cycles, bytes allocated, and bytes copied. Separate startup from steady-state work. Measure an empty runtime control. Save raw samples and record the build revision and host limits.
2. **Avoid temporary collections.** Prototype a word-count scan that follows the existing `Words` rules. Only specialize `VLen (Words ...)` if allocation and failure semantics remain valid. Compare it with an explicit count primitive if specialization would change behavior. Apply the same measurement approach to split-and-sum and JSON.
3. **Reduce retained memory.** Profile slab use, large allocations, and promotion across request and task boundaries. Keep small buffers lazy, and experiment with trimming large buffers only after they are idle. Measure low traffic, sustained traffic, and recovery after bursts.
4. **Tune networking under fixed budgets.** Use a matrix of one-core and two-core quotas, idle connections, fresh requests, keep-alive, mixed fast and blocking routes, and slow clients. Compare Windows IOCP and its fallback and Linux epoll. Tune each threshold independently before testing their interaction.
5. **Publish and decide.** Record medians, latency tails, errors, timeouts, CPU cost, peak memory, binary size, and the conditions where the candidate loses. Run workspace and strict C11 sanitizer checks on both platforms before adopting defaults.

## Network thresholds and checks

| Control | Trial plan | Required evidence |
|---|---|---|
| Worker pool, `LLIR_SERVE_WORKERS` | Compare 1, 2, 4, and the existing default under fixed CPU quotas | CPU per request, queue wait, and fast-route latency while slow handlers run |
| Event queue, `LLIR_QUEUE_CAP` | Compare the default with smaller bounded queues at the same offered load. The legacy queue uses the compile-time `LLIR_SERVE_QUEUE_CAP` | Predictable overload behavior, recovery time, and no unbounded latency growth |
| Connection and keep-alive limits, `LLIR_MAX_CONNS` and `LLIR_KEEPALIVE_TIMEOUT_MS` | Measure idle socket cost, burst reuse, and reconnect cost. Sweep around the existing defaults | Lower idle RSS without sacrificing successful requests or increasing tail latency beyond the gate |
| Request limits, `LLIR_MAX_HDR`, `LLIR_MAX_BODY`, and phase timeouts | Test below, at, and above current limits. Compare timeout candidates against slow clients and valid large bodies | Consistent rejection, safe cleanup, and no truncation of valid bodies |
| Fast path, `LLIR_EV_FAST_PATH` | Compare enabled and disabled with the same middleware and blocking route mix | Identical outputs, order, and bounds alongside measured handoff and copy savings |

Before tuning, estimate peak memory as baseline runtime memory plus active connection buffers, active worker arenas, queued request storage, retained caches, and pending response bytes. Validate the estimate with measurements at saturation. Keep hard limits explicit and preserve request containment, TLS checks, and HTTP response ordering throughout.

## Measured Phase A2–A4 findings (Windows, 2026-12-14)
- **A3 (`LLIR_ALLOC_STATS=1` + slab trimming):** `word_count` dropped to `1` arena alloc (`4,096` bytes), while `sales_total` still makes `20,543` arena allocs (`1,501,826` bytes) due to `(Split ...)` inside `Each`. `llir_req_arena_reset()` in `rt_core.c` now frees oversized request slabs (`> LLIR_REQ_INIT_BLOCK`, 16 KiB) instead of retaining `ra->head` when the last slab was large.
- **A4 (`scripts/benchmark_http_a4.py`, 800 keep-alive reqs, 8 clients on `http_api.llir`):**
  - `default`: `9,080 req/s`, `p50=0.62 ms`, `p95=1.52 ms`, `p99=2.77 ms`, `117.83 Mcycles`, `6.54 MiB`, `0` errors.
  - `LLIR_SERVE_WORKERS=1`: `11,256 req/s` (+24%), `p50=0.57 ms`, `p95=1.50 ms`, `p99=2.22 ms` (-20%), `102.24 Mcycles` (-13.2% CPU), `5.78 MiB` (-11.6% peak RAM), `0` errors.
  - `LLIR_EV_FAST_PATH=0` dropped to `158 req/s` (`275.14 Mcycles`, `1` error), confirming the fast path is critical for non-blocking routes; `LLIR_KEEPALIVE_TIMEOUT_MS=2000` hurt tail latency (`p99=20.46 ms`).
