# LLIR Performance, Memory, and Ecosystem Roadmap

**Scope:** next engineering cycle after LLIR `1.0.0`  
**Status:** proposed work plan; performance targets below are goals, not measured results  
**Last reviewed:** 2026-12-08

> Version note: both workspace crates currently report `1.0.0`. This document is a forward-looking roadmap, not release notes for `v0.1.5` or a request to change the package version.

## Goal

Advance LLIR toward its [long-term vision](LLIR_VISION.md): one concise, agent-friendly language spanning scripts, APIs/networking, websites, rendering, and desktop/Android apps. The current compiler/runtime is an early foundation, not that complete platform. Keep CPU, peak memory, binary size, compiler time, and operational complexity predictable as language modules, frameworks, and target adapters are added.

The performance north star is Rust-class performance on equivalent workloads, and wins over named Rust implementations where measurements show them. “Faster than Rust” is not a claim about languages in general. Accept a win only when repeatable measurements show higher successful throughput or lower CPU time per successful operation, with comparable latency, memory, correctness, and security. A win on one route says nothing about unrelated programs.

## Current baseline and limits

LLIR 1.0.0 parses prefix expressions in Rust, lowers them to C11, and invokes a platform C compiler. Its runtime provides bounded request/response paths, worker queues, Linux `epoll`, Windows plain-HTTP IOCP, and runtime arenas. The compiler has no third-party Rust dependencies; the C runtime uses OS APIs and dynamically loads SQLite and Linux libcurl.

The current parser limits are:

| Limit | Current value | What it protects |
|---|---:|---|
| Source bytes | 16 MiB cumulative across root and distinct imports | Input and import memory/work |
| Tokens | 262,144 cumulative across root and distinct imports | Token/AST growth |
| Expression nesting | 512 | Recursive parser stack |
| Import depth | 16 | Import recursion and path processing |

These are safety ceilings, not a compiler memory budget. The lexer materializes owned token strings and source spans while the parser builds the AST. Span-aware parsing also builds a span tree. Peak bytes by phase are not currently reported. The parser now moves owned string and symbol token buffers into the AST instead of cloning them; this removes those token-to-AST copies, but does not make the lexer zero-copy.

### Initial parser allocation change

A release-mode A/B compared committed `HEAD` (`2110c66`, also the commit targeted by the annotated `v1.0.0` tag) with the current parser change. The annotated tag object itself is `70c8627`, while its peeled commit is `2110c66`. Windows used Windows 11 Pro, a 12th Gen Intel Core i5-12500H, and Rust 1.99.0. Each process parsed the same 2,025,000-byte source containing 25,000 `(Set sample "a moderately long literal value for parser allocation measurement")` forms (125,000 tokens). Each result is the median of seven parse-only samples after two warmups; five baseline/candidate process pairs alternated order:

| Platform / runs | `1.0.0` baseline | Candidate | Change |
|---|---:|---:|---:|
| Windows 11, five paired runs | 47.14 ms | 41.88 ms | 11.2% lower |
| Ubuntu 24.04 WSL, five paired runs | 21.97 ms | 22.85 ms | 4.0% higher |
| Ubuntu 24.04 WSL, ten paired runs | 21.85 ms | 21.82 ms | 0.1% lower |

Windows used Windows 11 Pro, an i5-12500H, and Rust 1.99.0. WSL used Ubuntu 24.04.5 with 16 visible CPUs and Rust 1.100.1. Windows candidate medians were lower in all five pairs, but times were noisy. The WSL follow-up was effectively neutral and did not reproduce a speed win. Keep the change for eliminating token-to-AST string copies, but do not claim a cross-platform parser speedup or memory reduction until allocation/peak-RSS data confirms it.

Reproduce with `python scripts/benchmark_parser_ab.py --baseline-ref v1.0.0 --pairs 5`; the fixture and parser harness are checked in at `crates/llir-syntax/benches/parser-throughput.rs`. This synthetic result did not measure peak RSS, allocations, imports, span-tree parsing, compiler analysis, generated-C output, or native build time. Treat it as evidence for this parse fixture only, not a general parser speed claim.

Existing HTTP evidence is mixed and workload-specific:

- The matched WSL comparison measured LLIR keep-alive at 20,583 requests/s, below the custom Rust fixture at 34,947 requests/s; LLIR had lower sampled RSS in that run. Connection-close tail results were noisy. See the [method and limitations](performance/v1.0-matched-http-benchmark-2026-12-02.md).
- On two CPUs with mixed fast and 20 ms slow routes, LLIR measured 14,451 fast keep-alive requests/s, compared with 17,673 for Go and 18,630 for the custom Rust fixture. All reported fixtures had zero errors/timeouts. See [mixed-traffic results](performance/mixed-http-two-cpu-2026-12-03.md).
- A separate instrumented LLIR run recorded two queue transitions per request, about 140 µs mean queue wait on keep-alive, roughly 170 header-terminator candidate positions scanned per request, and about 76 bytes of explicit request copies. Those counters identify experiments; they do not prove that removing a queue handoff or scan will improve throughput.

Benchmarks in this repository compare complete named fixtures. They do not prove a general compiler or language ranking. Current evidence does **not** establish that LLIR is generally faster than Rust or Go.

## Define and measure the work

### Compiler pipeline

Measure these phases separately with a machine-readable `--timings=json` mode:

1. File I/O and import resolution.
2. Lexing/token construction.
3. AST and optional span construction.
4. Type inference and validation.
5. Lowering and C emission.
6. Runtime-cache lookup/hash/build.
7. Native link and output publication.

For each phase report wall time, source bytes, token count, AST node count, generated C bytes, cache hit/miss, and process peak RSS. Separate cold and warm compile results. Do not infer parser cost from end-to-end compile time, because C compilation and linking can dominate.

Parser benchmark corpus should include small command-line files; real repository programs; generated code with many short forms; large identifiers and string literals; import graphs; and near-limit inputs. Run plain `parse`, span-aware parse, and import parse separately. Track bytes/s, tokens/s, allocations and allocated bytes where available, and peak RSS. Keep an LLM tokenizer count as a separate documentation metric: model tokens are not LLIR lexer tokens, parser operations, or compiler memory.

### Runtime and HTTP pipeline

For each server run record successful requests/s, CPU milliseconds per successful request, p50/p95/p99 latency, errors and timeouts, peak RSS/PSS, worker count, queue depth/wait, accepted connections, scanned header bytes, request/response copy bytes, and configured memory limits. Collect profiles separately from scored latency runs so instrumentation does not distort the measurement.

Use at least these traffic shapes:

- Keep-alive with short responses and a fixed client CPU budget.
- Fresh connections and connection churn.
- Mixed fast and slow routes on the same listener.
- Pipelined HTTP/1.1 requests, including slow/fast/slow order checks.
- Large request bodies and responses close to configured limits.
- SQLite reads and writes, TLS, and routes that fall back to workers.
- One-CPU and two-CPU quotas, plus an unconstrained reference host.

Run baseline and candidate alternately at least five times on an otherwise idle host. For saturation, use a load generator with CPU headroom and a fixed offered rate; a closed-loop test alone can hide queueing and coordinated omission. Publish each run, median, spread, machine/compiler versions, CPU quota/affinity, and exact fixture sources. A result is a win only if it repeats without a correctness/error regression or an unacceptable p95/p99 or memory regression.

### LLM token count versus runtime tokens

LLM token count is useful when comparing how much source text a person or model needs to read. It is not a performance metric for LLIR execution. `scripts/benchmark_tokens.py` compares one tiny echo-server snippet per language and labels the metric as prompt text size; do not generalize it to typical programs. Keep any future report corpus-based and identify the tokenizer/model encoding.

## Resource goals

These are proposed acceptance targets for representative workloads. Establish and check in reproducible baselines before treating the thresholds as release gates.

| Area | Goal | Acceptance evidence |
|---|---|---|
| Parser memory | Reduce peak RSS for large-source parsing by at least 25% from the measured 1.0.0 baseline without increasing parse time by more than 5% | Same compiler build, corpus, process limits; record phase timings and peak RSS; preserve AST and diagnostics |
| Parser time | Improve large-source tokens/s by at least 15% from baseline | Five interleaved release-mode runs; report parse-only and end-to-end compile time separately |
| HTTP CPU | Reduce CPU ms per successful request on keep-alive and mixed traffic | Same route semantics and resource limits; no error increase; compare p95/p99 |
| HTTP throughput | Reach or exceed the named optimized Rust fixture on at least one preselected workload before claiming a win there | At least five paired runs; throughput improvement >=10%, errors 0, p95/p99 no more than 5% worse, and report RSS/CPU/request |
| Memory bounds | No unbounded growth from pipelines, queued work, or response capture | Stress max-body, max-response, pipelining, queue saturation, and cancellation; RSS reaches a documented plateau after drain |
| Binary/build size | Track compiler download size, generated executable size, and cold/warm build time for every library/backend experiment | Report deltas versus baseline per target; no unreviewed default dependency expansion |

If a threshold cannot be reached, publish the result and narrow the claim. Do not lower the threshold after seeing a result without documenting why.

## Prioritized plan

### P0 — Make the current tree easy to trust

- Keep the recent float-division single-evaluation fix, token-buffer move, thread-table synchronization, and WebSocket control-frame bound only with cross-platform regression evidence.
- Preserve the single C runtime source of truth: `rt/*.c` plus `rt_prelude.h`; keep `runtime_fwd.h` declarations aligned.
- Run strict C11 warnings and ASan/UBSan on Windows and Linux. Run the full workspace suite on both platforms before accepting runtime or parser changes.
- Do not mix correctness changes and performance experiments in one benchmark comparison.

### P1 — Establish compiler and parser measurements

1. Add fixed source fixtures at 1 KiB, 100 KiB, 1 MiB, and near the current limit, plus representative real programs and import graphs.
2. Record the seven compiler phases above; include cold and warm runtime-cache cases.
3. Measure allocations/peak RSS for plain, span-aware, and import parsing. Add counters only in a profiling build where practical.
4. Compare the current move-owned-token implementation against the 1.0.0 baseline before deciding whether to keep or extend it.

### P2 — Reduce parser peak memory and compiler work

1. Prototype compact tokens that refer to byte spans in the source buffer; decode/allocate string literals only when constructing the AST. Keep escaped strings correct and retain exact line/column diagnostics.
2. Avoid building span trees for call paths that do not use diagnostics. If spans are required by the public API, keep that representation optional rather than duplicating it in the default parse path.
3. Measure AST node count and type-inference work. Consider an arena only if allocation profiles identify AST/token allocation as material; account for arena peak retention and destructors.
4. Add phase-specific cancellation/resource budgets only with deterministic error behavior and tests at each limit.

**Gate:** same AST, import semantics, errors/spans, and compiler output behavior; lower peak memory on large inputs; no meaningful slowdown on small files; bounded behavior at every existing limit.

### P3 — Reduce HTTP work without weakening semantics

1. Instrument header bytes scanned, parser passes, queue transitions, queue wait, response copies, and pipeline depth in a profiling build.
2. Add an incremental header scan cursor so fragmented requests do not repeatedly scan the full prefix.
3. Design one validated immutable request envelope containing the parsed method/path/header/body offsets and request ID. Pass it across the event-loop/worker seam instead of reparsing the same bytes.
4. Preserve request body and response caps, queue backpressure, cancellation, request-arena ownership, middleware order, and per-connection response order.
5. Test fast routes alongside slow routes; compare queue/fallback paths, pipelined ordering, timeouts, p95/p99 and memory under saturation.

Do not bypass a worker or add per-connection scheduling until measurements show handoff cost is material and the new ownership model has a clear bound for slow work.

### P4 — Make runtime structure easier to change

`rt_net_sql.c` currently combines HTTP parsing/server scheduling, IOCP, WebSockets, SQLite, and HTTP clients in one large file. Split it only as a behavior-preserving change behind a small internal runtime header. Keep the `rt/*.c` build and standalone `-c` embedding contract intact. A file split is a maintainability improvement; do not label it a runtime speedup without measurements.

### P5 — Adopt libraries where they remove real work

Use the [external library evaluation](performance/library-evaluation-2026-12-08.md) as a shortlist, not a dependency mandate.

- First reuse platform and system libraries already available: OS sockets/TLS facilities, SQLite, and the existing libcurl path.
- Benchmark Logos only as a lexer prototype; keep the handwritten parser unless grammar/diagnostic complexity justifies a parser-combinator dependency.
- Evaluate a C JSON implementation such as yyjson only if profiles show JSON parse/encode is material and LLIR's length-aware binary, error, arena, and response-budget semantics can be preserved.
- Evaluate libuv as an alternate runtime backend only if maintaining separate `epoll`/IOCP/WSAPoll paths is the larger verified cost. Do not layer two event-loop owners over the same sockets.
- Keep mimalloc opt-in until measured against LLIR arenas on CLI compilation, short requests, long-lived server load, fragmentation, and failure paths.
- Treat Criterion and profilers as development tooling, not runtime dependencies.

For each candidate record exact version, license and transitive licenses, supported targets, static/dynamic linkage, package and executable size, compiler RSS/build time, runtime RSS, allocations/copies, throughput, latency, sanitizer/fuzz results, and fallback behavior. Update SBOM/license notices when shipping third-party code. Keep standalone C builds working or state clearly when a backend is unavailable.

## Memory, CPU, and pipelining safeguards

- Keep source/import/token/nesting limits cumulative and checked before allocations grow without bound.
- Keep ingress, response capture, per-request arena, queue, WebSocket, SQLite statement, and worker limits explicit. Estimate worst-case memory as configured concurrency multiplied by each retained per-connection/request buffer, then verify with stress measurements.
- Pipelining must remain bounded. Preserve HTTP/1.1 response ordering; never let one connection accumulate an unlimited request or response queue while workers are blocked.
- Avoid increasing worker count as a blanket fix. Under a one-core quota, extra runnable workers can increase context switches and queue latency. Measure 1/2/4/8/16 workers under the same CPU cap.
- Use request arenas only when escape analysis proves values cannot outlive reset. Keep ownership promotion and cross-request shared data on the checked heap path.
- Treat allocator replacement, whole-program LTO/PGO, and new asynchronous backends as separate experiments. Record executable size and cold compile time along with CPU and RSS.

## External framework and library direction

Keep the core runtime small. LLIR should own language semantics, capability checks, request/response budgets, filesystem containment, error conversion, and runtime ownership. Place routing helpers, JSON response helpers, forms, sessions, templates, validation, and middleware in optional LLIR source libraries that compile to the same runtime interface. A web framework should compose LLIR's server primitives rather than silently replace them.

Before creating a source library, define its public forms, error behavior, memory ownership, security defaults, and compatibility policy. Reuse standards-compliant libraries for complex formats and protocols when their license, footprint, platform coverage, and behavior fit; do not implement cryptography, TLS, JSON edge cases, or HTTP framing ad hoc.

## Release checklist for performance changes

- Correctness tests pass on Windows and Linux, including parser/import limits, HTTP pipelining order, worker fallback, response caps, and error paths.
- Every runtime C change compiles with `-std=c11 -Wall -Wextra -Werror` and the relevant ASan/UBSan harnesses.
- `cargo fmt --all -- --check`, strict Clippy, and `cargo test --workspace` pass on both operating systems.
- Benchmarks state exact fixtures, compiler/runtime revisions, C compiler flags, CPU limits, client limits, warmup, run duration, sample count, raw results, and statistical summary.
- Performance claims are limited to measured workloads; a result that does not repeat is reverted or documented as inconclusive.
- Third-party dependencies have reviewed licenses, source/version pins, packaging behavior, and an updated dependency inventory.
- No release, tag, commit, push, or deployment is implied by this roadmap.

## Related documents

- [Performance research and code audit](performance/llir-performance-research-2026-12-03.md)
- [Matched HTTP benchmark](performance/v1.0-matched-http-benchmark-2026-12-02.md)
- [Mixed fast/slow HTTP benchmark](performance/mixed-http-two-cpu-2026-12-03.md)
- [External library evaluation](performance/library-evaluation-2026-12-08.md)
- [Parser A/B benchmark](performance/parser-ab-2026-12-08.md)
- [Compiler frontend timing baseline](performance/compiler-baseline-2026-12-08.md)
- [Native compile/link baseline](performance/compiler-compile-baseline-2026-12-08.md)
- [Security and memory audit](security-and-memory-audit.md)
