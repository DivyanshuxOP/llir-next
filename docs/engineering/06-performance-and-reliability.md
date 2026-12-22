# 6. Performance, memory and reliability experiments

[Next release plan](../strategy/LLIR_NEXT.md) · [Language comparison](../strategy/COMPARISON.md) · [Open gates](../strategy/GATES.csv)

A useful result explains which build performed which work, what it cost and how often it failed. A fast response with a wrong body is a failed request. Keep the [measurement ledger](../performance/MEASUREMENT_LEDGER_2026-12-20.md) as historical context. Store new raw samples under a distinct candidate identifier.

## Reproduce before optimizing

1. Write the decision first. For example, retain a JSON change if it removes at least 25% of allocations per valid document with identical output, bounded invalid-input cost and no critical regression above 5%.
2. Freeze corpus, data generator, order seed, compiler flags, runtime features, connection policy, worker count, OS, hardware, CPU allocation and dependency versions. Keep a manifest for control and candidate. Hash the actual compiled applications as well as the compiler.
3. Run the same control twice, interleaved, to estimate noise. If noise spans the proposed benefit, isolate the host or enlarge the workload before interpreting results.
4. Separate cold startup, filesystem cache effects, runtime cache state, compilation, linking and steady application work. Use a disposable cache root or isolated user for cold runs. Do not clear the developer's shared cache.
5. Use at least two warmups and ten balanced pairs for comparisons, fifteen for word count. Alternate AB and BA, record all trials and restart between independent pairs. Incorporate a cooldown where thermal throttling or storage contention matters.
6. Keep per-run records. Use paired ratios and resample whole pairs for a 95% interval on the median ratio. Record the resampling seed. Do not treat correlated requests in one process as independent builds. For latency comparisons collect at least 10,000 requests per scored configuration and retain per-route counts.
7. For lower-is-better metrics, ratio = candidate / control. A 15% CPU target means the upper confidence bound must be at most 0.85 for a claimed win. For throughput, a permitted 5% loss means the lower bound must be at least 0.95. If a bound straddles the threshold, report inconclusive. Investigate contradictory platform results separately.

### Local commands

The examples assume a release compiler built by guide 5. From the repository root create a fresh output directory for each candidate. Replace `candidate-001` for every run. The default runtime and stream harness paths can overwrite historical reports. Always pass `--out`.

```sh
python scripts/benchmark_provenance.py --self-test
python scripts/benchmark_runtime_f1.py --samples 10 --out target/candidate-001/runtime.json
python scripts/benchmark_provenance.py --validate target/candidate-001/runtime.json --require-clean --min-samples 10
python scripts/benchmark_stream_sum_64m.py --size-mib 64 --runs 10 --out target/candidate-001/sum.json
```

Run with a clean source tree when using `--require-clean`. If validation fails, keep the report explicitly marked diagnostic. Inspect all workload errors, counts and raw observations. The validator is a metadata check. It cannot validate every output or the claim made about it. Verify the streaming report actually contains an LLIR result, since the harness also runs two C implementations when the compiler is absent.

## Compiler and runtime measurement matrix

| Experiment | Control and changes | Required outputs |
|---|---|---|
| Small compiler | Empty program, one print, standard CLI import, then real CLI app. Run check, standalone emit and native build separately. | Wall time by phase, cold and warm medians, process peak, generated C bytes and final executable bytes. A faster parser cannot explain unchanged linker time. |
| Large projects | Imported tree and large valid inputs. Edit one transitive dependency and repeat with a deliberately incompatible lock. | Time, diagnostic parity, correct invalidation and a clean-build comparison. Skip caching if the measured phase is negligible. |
| Runtime selection | Compare none, individual capabilities and all. Test both standalone and cached paths. | Source size, archive size, linked native libraries, startup time and denied operation evidence. |
| JSON and delimited text | Small objects, escaped UTF-8, nested structures, long arrays, malformed suffix, split and sum. | Input bytes, output digest, allocations, copied bytes, slab high-water, error category and first failing offset where available. |
| HTTP | Bare vs equivalent framework routes. Fast handler enabled vs disabled. Separate new connections, persistent requests, mixed traffic and TLS. | Scheduled, started, successful, late, timed out, rejected and dropped requests, percentiles, CPU per success, RSS and queue saturation. |
| Desktop and compute | Same resolution, DPI, visible rows, rendering device, driver and interaction replay. GPU compute includes transfers and initialization. | Frame times, idle CPU, allocation and handle drift, dropped frames, output accuracy and CPU crossover size. |

## Requalify the 100× claim

The [64 MiB record](../performance/p4-stream-sum-64m-2026-12-19.json) describes a particular modified source tree. Its reported peak working sets of approximately 165.23 and 5.06 MiB imply a ratio near 32.7 on that fixture. The [harness](../../scripts/benchmark_stream_sum_64m.py) calculates the materialized vector capacity but emits `temp_bytes=0` literally for the streaming path. Its RSS collection is Windows-specific. Use **unmeasured** for missing values. Never convert an absent measurement to zero.

**Proposed repair protocol**

- Define the primary metric as maximum simultaneously live temporary heap bytes during the reduction. Count allocator requests and cumulative bytes separately. Include arena backing allocations once. Account for reallocation growth, failed allocations, frees, parser buffers and application-owned copies on both paths.
- Report stack buffer size, file I/O buffering and full process peak separately. State whether the instrument covers runtime allocations, library allocations or both. Avoid claiming process-wide zero allocations from a partial hook.
- Use an empty control and a fixture with a known temporary allocation that cannot be optimized away. Verify the instrument detects creation, growth and release. Record measurement resolution and run the timed comparison without counters too.
- Pair identical inputs and compare data, errors, counts where exposed, buffer splits and numeric limits against an independent oracle. The current empty and malformed C comparison must be extended to the LLIR executable.
- Require the upper bound on comparable temporary bytes to be at most 1% of a positive, reliably measured baseline. When below resolution, report the upper bound and resolution. Never divide by a measured zero. Keep latency, CPU and process peak ratios separate.

## A3 mixed-service qualification

Use the [pilot profile](../release/A3_PILOT_LOAD_PROFILE_TEMPLATE.md). The [Linux open-loop comparator](../../scripts/benchmark_open_loop_linux.py) uses short rounds, fixed CPU choices and a fast/work fixture. It is not a drop-in A3 harness. Confirm available CPU IDs and record actual affinity. A two-vCPU host needs a suitable separate generator or an explicit resource allocation. The generator must log missed starts even when the server slows.

**Proposed traffic specification pending operator approval.** Freeze a deterministic sequence of 30% JSON reads, 20% validated form writes, 25% SQLite reads, 15% static assets and 10% health requests. Record the payload size distribution, cache state, test identities, per-route expected outputs, request IDs and starting database digest. Use synthetic data and disposable credentials. Replacing these weights later creates a different experiment.

| Step | Procedure | Required interpretation |
|---|---|---|
| Calibration | Check the generator against a known responder. Confirm queue wait, connection limits, monotonic timestamps and load-generator headroom. | Reject saturated generator or clock anomalies. |
| Steady | 100 scheduled requests/s, 16 clients, two workers, single writable database up to 256 MiB. Proposed duration 30 minutes after warmup. | 180,000 scheduled arrivals if the full 30 minutes run. Reconcile the count independently. |
| Burst | 150 scheduled requests/s for 30 minutes, unchanged data and settings. | 270,000 scheduled arrivals. Account for every start and every terminal outcome. |
| Overload | On authorized isolated staging only, step above the approved capacity until the first resource limit. Stop at the agreed safety ceiling. | Bounded rejection and recovery within five minutes. Protect unrelated workloads. |
| Recovery | Drain requests, reconcile durable writes and compare with an equally drained baseline. | Outstanding work reaches the documented idle state and every acknowledgment has an explanation. |

Report end-to-end latency from scheduled arrival and separately from actual dispatch. Record p50 ≤ 5 ms, p95 ≤ 20 ms, p99 ≤ 50 ms, peak service RSS ≤ 32 MiB, service CPU ≤ 0.5 ms per successful request, zero wrong responses and overload 503 fraction below 0.1%. Keep unexpected errors, missed starts and timeouts visible. A proposed acceptance rule is zero unaccounted requests or unexpected failures at intended load. A p99 pass cannot offset a p95 failure.

For CPU per success use 1,000 × change in service CPU seconds / successful validated requests. Include work spent on rejected requests in the numerator. A zero-success run fails. For framework comparison preserve the 5% minimal-route throughput and p99 limits. PERF07 additionally targets a 15% CPU reduction on a named route and 20% mixed peak RSS reduction against the same baseline.

## Endurance and cleanup

The [interim run](../performance/oracle-churn-2026-12-20.md) has a separate scope. To check that archived prefix, use the following command with the working-tree checker.

```sh
python scripts/check_churn_soak.py docs/performance/oracle-churn-2026-12-20-partial.txt
```

Expected exit is **2** for incomplete evidence. Exit 1 means invalid or failed. Exit 0 covers the checker's fixed-route criteria only. The checker compares under-load windows and looks for report gaps above 330 seconds. It does not observe post-drain arenas or read durable application data.

For MEM07/P2 collect at least 24 hours, 10-second resource samples and flushed five-minute reports. Schedule hourly bursts followed by controlled drains. Capture active requests, queue depth, live allocation bytes, retained slab capacity, RSS, worker count and descriptors. Compare equivalent idle windows after warmup. Retained RSS must be within 5% of the first stable reference with no continuing upward trend. A flat RSS can conceal increasing live bytes. Preserve missing intervals as unknown. Repeat incomplete qualifying runs without erasing the original.

## D2 and editor evaluation

Treat human and agent authoring as separate from machine speed. The local `python scripts/run_d2_eval.py --dry-run` checks scheduling and prompt coverage and also compiles and executes one trusted compact reference locally. It does not grade every reference in both formats. The prompt scan excludes short answers and several named tasks. Inspect those manually. Require independent hidden inputs that reject constant answers. Keep expected results outside the worker.

Before a paid attempt, demonstrate the [isolation policy](../security/SEC05_EVALUATOR_ISOLATION_AND_RESPONSE_2026-12-20.md) with benign controls. Pin requester, model, full prompt, task corpus, tools, compiler, worker image, repair policy and cost ceiling. Use 30 tasks × two formats × three fresh trials = 180 initial attempts. Repairs are additional calls, not additional independent trials. Save failures, refusals and timeouts. On resume require matching run identity and unique attempt IDs.

Report first-pass and repaired completion separately, per-group counts, median turns, time, tokens and spend per solved task. Require at least 27 of 30 tasks solved twice in three trials for each format and zero accepted unsafe outputs under the proposed gate. Repeat on held-out variants for DEV08. Do not infer authoring success from smaller source token counts.

---

LLIR engineering handbook · [1](01-research-and-decisions.md) · [2](02-system-architecture.md) · [3](03-engineering-principles.md) · [4](04-implementation-roadmap.md) · [5](05-testing-handbook.md) · **6** · [7](07-release-and-operations.md) · [Documentation index](../README.md)
