# LLIR Performance, Memory, and Ecosystem Roadmap

[Next release plan](strategy/LLIR_NEXT.md) · [Language comparison](strategy/COMPARISON.md) · [Open gates](strategy/GATES.csv)

**Scope:** next engineering cycle after LLIR `1.0.0`  
**Status:** proposed work plan; performance targets below are goals, not measured results  
**Last reviewed:** 2026-12-19

> Version note: both workspace crates currently report `1.0.0`. This document is a forward-looking roadmap, not release notes for `v0.1.5` or a request to change the package version.

## Goal

Advance LLIR toward its [long-term vision](LLIR_VISION.md): one concise, agent-friendly language spanning scripts, APIs/networking, websites, rendering, and desktop/Android apps. The current compiler/runtime is an early foundation, not that complete platform. Keep CPU, peak memory, binary size, compiler time, and operational complexity predictable as language modules, frameworks, and target adapters are added.

The performance north star is Rust-class performance on equivalent workloads, and wins over named Rust implementations where measurements show them. “Faster than Rust” is not a claim about languages in general. Accept a win only when repeatable measurements show higher successful throughput or lower CPU time per successful operation, with comparable latency, memory, correctness, and security. A win on one route says nothing about unrelated programs.

### Active runtime optimization campaign (2026-12-13)

The current implementation focus is generated-program runtime performance on Windows and Linux. Keep features and safety behavior intact. Profile the workload first, compare candidates with at least five alternating warm runs, and retain a change only when output is identical, its gain repeats, and no preselected critical workload regresses by more than 5%. The campaign target is at least 10% higher throughput than an equivalent optimized Rust implementation on one named workload, with p95 latency no more than 5% worse, before claiming a win on that workload.

The first CPU-kernel calibration selected a 64×64 tile for `GPUMatMul`: in paired Windows process-level runs, it was about 2.8% faster than 32×32 at both 512² (100.0 → 97.3 ms median) and 1024² (641.4 → 623.3 ms). At 1024², 16×16 was about 3% slower than 64×64, while 128×128 was effectively tied. These timings include process startup, vector conversion, the kernel, and result reduction; they are exploratory LLIR-only measurements, not a Rust comparison or a general runtime claim. Revalidate the selected tile on Linux before treating it as a cross-platform default.

### JSON string encoding call reduction (2026-12-15)

`llir_sb_append_json_str` now writes ordinary UTF-8 spans in batches and formats control-byte escapes without `snprintf`. Quotes, backslashes, JSON control escapes, and UTF-8 round trips are covered by `test_v02_json_string_encoder_escapes_controls_and_preserves_utf8`. Windows `v02_features_tests`, `discord_tests`, and `security_audit_tests` passed after the change. The emitted standalone C also compiled and ran under Linux GCC with `-std=c11 -Wall -Wextra -Werror`.

A local Windows probe encoded one short string containing ordinary spans and a small number of escapes 200,000 times. The seven-run median was 182.41 ms before the change and 137.02 ms after it, about 25% lower. These were separate batches with visible timing noise, so treat this as exploratory. The repeatable `json_encode` workload is now part of `scripts/benchmark_m6.py`; use paired warm runs before making a durable speed claim. It is not a comparison with another language or a measure of every JSON shape.

### Matrix output allocation

`GPUMatMul` writes into its final packed float buffer, borrows packed inputs for the duration of the call, and converts only the needed prefix of tagged inputs. For the Windows CPU benchmark, nine alternating runs after warmup produced identical checksums on both builds. These are process wall times and peak working sets, including input construction and reduction.

| Matrix size | Previous median | Candidate median | Previous peak memory (median) | Candidate peak memory (median) |
|---|---:|---:|---:|---:|
| 512 × 512 | 142.46 ms | 139.61 ms | 37.32 MiB | 36.32 MiB |
| 1024 × 1024 | 874.43 ms | 852.77 ms | 133.32 MiB | 129.32 MiB |

Packing integer inputs as 64-bit integers reduced memory further without changing the benchmark source. In a separate Windows CPU comparison against the direct output build, nine alternating runs per size produced identical checksums.

| Matrix size | Previous median | Packed integers median | Previous peak memory (median) | Packed integers peak memory (median) |
|---|---:|---:|---:|---:|
| 512 × 512 | 156.17 ms | 133.75 ms | 36.32 MiB | 12.43 MiB |
| 1024 × 1024 | 1182.69 ms | 1020.92 ms | 129.32 MiB | 33.43 MiB |

The larger case used 25.9% of its previous peak working set. Mixed vectors still use tagged elements. Integer vectors switch to tagged elements on the first write of another type.

For 1024 × 1024 on WSL, GCC `-O2` builds of the emitted C used 125.55 MiB before and 29.62 MiB after. These are median peak RSS values from GNU `time` across seven alternating runs after warmup. Both builds produced the same checksum.

### CPU matrix kernel

The SSE path accumulates 16 adjacent outputs in registers within each tile. The portable C loop handles remaining columns and builds without SSE. Both paths visit the inner dimension in the same order and use the existing result buffer.

| Platform and matrix size | Previous LLIR | LLIR with SSE | Matched Rust fixture |
|---|---:|---:|---:|
| Windows 192 × 192 | 21.16 ms | 16.72 ms | 15.88 ms |
| Windows 512 × 512 | 88.34 ms | 39.15 ms | 44.26 ms |
| Windows 1024 × 1024 | 630.35 ms | 159.33 ms | 288.49 ms |
| WSL 1024 × 1024 | 211.09 ms | 134.65 ms | — |

These are median process wall times, including input generation and output reduction. Windows used nine rotating samples after warmup with native LLIR builds and `rustc -O`. WSL used seven rotating samples after warmup with GCC `-O2` builds of the emitted C. All checksums matched. Windows LLIR peak working set was 33.43 MiB before and after at 1024 × 1024. The Rust fixture used 24.30 MiB in that run. The Windows LLIR benchmark executable grew from 71,680 to 72,192 bytes.

### Adaptive integer vector storage

Integer vectors use four bytes per element while all values fit in signed 32 bits. Appending or setting a wider integer promotes the backing buffer to signed 64 bits. Mixed values still use the tagged representation.

| 1024 × 1024 CPU workload | Previous peak memory (median) | Adaptive integers (median) |
|---|---:|---:|
| Windows | 34.09 MiB | 26.09 MiB |
| WSL | 29.62 MiB | 21.62 MiB |

Windows used nine alternating samples after warmup. Its median wall time was 119.75 ms before and 118.45 ms after. WSL used seven alternating GCC `-O2` samples and recorded peak RSS with GNU `time`. All samples produced the same checksum. The Windows 512 × 512 case also matched and used 11.09 MiB, down from 13.09 MiB.

The M6 JSON guard workload ran 50,000 iterations in 178.64 ms before and 178.27 ms after, with 7.18 MiB median peak working set for both standalone Clang `-O2` builds on Windows. All nine alternating samples matched the checksum.

### CPU conversion of integer matrix tiles

When both inputs use packed 32-bit integers and the operation runs on the CPU, LLIR converts one tile of the right operand and one row segment of the left operand at a time. The workspace is 16,640 bytes of stack storage. OpenCL still receives contiguous float operands.

| Platform and size | Median time before → after | Median peak memory before → after |
|---|---:|---:|
| Windows 512 × 512 | 25.75 → 23.94 ms | 11.09 → 9.12 MiB |
| Windows 1024 × 1024 | 110.25 → 95.23 ms | 26.10 → 18.12 MiB |
| Windows 1025 × 1025 | 121.18 → 101.46 ms | 34.11 → 26.13 MiB |
| WSL 1024 × 1024 | 111.21 → 100.48 ms | 21.62 → 13.75 MiB |

Windows used nine alternating native samples after warmup. WSL used seven alternating GCC `-O2` samples of the emitted C with GNU `time`. All runs matched checksums, including the 1025 × 1025 case with partial tiles.

The 1024 × 1024 guard workload with float inputs took 216.20 ms before and 217.04 ms after in nine alternating Windows standalone Clang `-O2` samples. Its checksums matched.

### AVX and the matched Rust fixture

Packed integer CPU multiplication uses 32-column AVX blocks for matrices with at least 256 output columns when the CPU and OS support AVX. It retains the same scratch buffers and accumulation order. The feature check follows the [Intel AVX detection procedure](https://cdrdv2-public.intel.com/843827/253665-sdm-vol-1-dec-24.pdf#page=360).

| Windows CPU workload | Previous LLIR | LLIR with AVX dispatch | Rust `-O` | Rust `-O -C target-cpu=native` |
|---|---:|---:|---:|---:|
| 192 × 192 | 11.97 ms | 12.21 ms | 11.76 ms | 12.40 ms |
| 512 × 512 | 24.58 ms | 21.52 ms | 29.03 ms | 45.51 ms |
| 1024 × 1024 | 102.47 ms | 75.19 ms | 161.56 ms | 284.07 ms |
| 1025 × 1025 | 110.29 ms | 82.73 ms | 181.99 ms | 301.22 ms |

The table shows 12 rotated samples per build after warmup. Every run matched the checksum. Timings include startup, input construction, conversion and reduction. At 1024 × 1024, median peak working set was 18.12 MiB before and 18.13 MiB after, compared with 24.96 MiB for Rust `-O` and 24.97 MiB for the host-tuned Rust build. The Windows LLIR benchmark executable grew by 1,024 bytes.

In WSL, the 1024 × 1024 LLIR case took 113.37 → 87.53 ms and used 13.75 MiB in both builds. The 192 × 192 case, which uses the existing row kernel, measured 5.65 → 6.10 ms. WSL used nine alternating GCC `-O2` samples after warmup.

Run `python scripts/benchmark_m6_rust.py --rust-native --runs 12 --sizes 192 512 1024 1025` to compare the current LLIR build with both Rust build settings. The Rust fixture uses its own tiled loop. The results compare those implementations on this machine and workload.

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

### Response-header event fast-path validation (2026-12-19)

The compiler now permits bounded `RespHeader` operations in the compiler-proven plain-HTTP event fast path. A ten-round WSL2 open-loop test with 80% fast routes and 20% bounded work routes validated every response ID and exact body. At 300 offered requests/second, toggling `LLIR_EV_FAST_PATH` on reduced median LLIR `p50` from 1.740 ms to 0.706 ms and CPU/request from 0.0844 ms to 0.0644 ms, with the same 2,816 KiB process high-water RSS. `p95` and `p99` improved by 9.0% and 14.5%. See the [raw comparison and A/B data](performance/open-loop-linux-2026-12-19-resp-header.md).

In the same run, LLIR was close to Rust on `p50` (0.706 vs 0.702 ms) and lower in measured CPU/request (0.0644 vs 0.0822 ms), while Rust had lower `p95`, `p99`, and RSS. The fixture is a single load point on WSL2 and does not demonstrate a general language or saturation-throughput advantage. Next profile queue wait and copied request bytes on worker-backed routes, then measure a bounded per-worker arena-retention experiment with RSS ceilings and sanitizer coverage. For compiler time, instrument the repeated function-signature inference passes before changing its map-copy behavior.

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

`rt_net_sql.c` still combines HTTP parsing, socket primitives, and server/event-loop scheduling, including Linux epoll and Windows IOCP. SQLite, WebSockets, HTTP clients, and process execution now have separate runtime modules. Further splitting should be behavior-preserving and follow clear ownership boundaries. Keep the `rt/*.c` build and standalone `-c` embedding contract intact. A file split is a maintainability improvement; do not label it a runtime speedup without measurements.

The F4 slice moved HTTP client code into `rt_http_client.c` and process execution into `rt_process.c`, registered both modules in `codegen/runtime_sources.rs`, and updated the combined standalone source list. Regression harnesses were updated to include the new module boundaries. Windows and WSL formatting, strict Clippy, and full workspace tests passed. This was a structural change with no performance claim. Remaining server/event-loop and WebSocket separation should be driven by ownership boundaries and profiles, with the same standalone-C and runtime-cache coverage.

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

## F1 & F2 Compiler/Parser Measurements (2026-12-18)

Added `import_bytes` and `ast_nodes` to `--timings=json` and created reproducible harnesses in `scripts/benchmark_compiler_f1.py` (`docs/performance/f1-compiler-baseline.json`) and `scripts/benchmark_runtime_f1.py` (`docs/performance/f1-runtime-baseline.json`).

In F2, replaced the `Peekable<Chars>` character-by-character lexer with zero-copy byte-slice scanning (`crates/llir-syntax/src/lexer.rs`) and `FastToken<'a>` (`Cow<'a, str>` in `lexer.rs` / `parser.rs`, avoiding heap `String` allocations for opcodes and unescaped strings). Five warm Windows samples (`llirc 1.0.0`, `rustc 1.99.0`, `clang 22.1.7`):

| Fixture (`llirc check --timings=json`) | F1 Baseline wall / peak RSS | After byte-slice lexer | After `FastToken` (`Cow`) |
|---|---:|---:|---:|
| `1k_real` (`514 B`, `209` tokens) | `16.92 ms` / `4.64 MiB` | `6.40 ms` / `4.64 MiB` | `13.12 ms` / `4.64 MiB` |
| `100k_strings` (`104 KB`, `15,347` tokens) | `23.62 ms` / `6.84 MiB` | `10.91 ms` / `6.83 MiB` | `21.51 ms` / — |
| `1m_short_forms` (`1.06 MB`, `199,741` tokens) | `108.16 ms` / `33.60 MiB` | `57.31 ms` / `33.63 MiB` | `109.04 ms` / `32.72 MiB` |
| `near_limit_ok` (`15.73 MB`, `46,921` tokens) | `190.24 ms` / `42.79 MiB` | `77.63 ms` / `42.92 MiB` | `254.44 ms` / `42.61 MiB` |

The byte-slice lexer cut `lex_ms` by `2.0×–2.95×` across all fixtures. Adding `FastToken` (`Cow<'a, str>`) saved ~`0.9 MiB` peak RSS on `1m_short_forms`, while `Cow` enum size/branching made `near_limit_ok` noisier/slower under `--timings=json` materialization.

## F3 Runtime Measurements (2026-12-18)

Replaced the byte-by-byte `llir_sock_find_eoh` scan with `memchr('\n')` (`llir_sock_find_eoh_from`) and added an incremental `eoh_scan_pos` cursor on `LlirEvConn` in `crates/llirc/src/rt/rt_net_sql.c` (with 3-byte overlap so split `\r\n\r\n` boundaries are never missed). Five warm Windows samples per workload (`scripts/benchmark_runtime_f1.py`, `llirc 1.0.0`, `clang 22.1.7`, `0` errors / `0` timeouts):

| Workload | F1 Baseline (`p50` / `p95`) | F3 After EOH (`p50` / `p95`) |
|---|---:|---:|
| `keepalive_ping_100` (`500` ops) | `0.194 ms` / `0.863 ms` | `0.200 ms` / `0.597 ms` |
| `fresh_ping_50` (`250` ops) | `2.006 ms` / `17.577 ms` | `1.794 ms` / `19.346 ms` |
| `large_resp_50` (`250` ops) | `0.219 ms` / `0.805 ms` | `0.195 ms` / `0.493 ms` |
| `closed_loop_mixed_320` (`1,600` ops) | `0.805 ms` / `16.262 ms` | `0.614 ms` / `17.370 ms` |

## F4 Runtime Module Boundaries

F4 fixed the `#if`/`#endif` imbalance in `rt_net_sql.c`, extracted the HTTP client and process execution implementations into `rt_http_client.c` and `rt_process.c`, and registered both modules in the compiler runtime registry and combined standalone runtime include list. Security and feature harnesses were updated to inspect and compile the split modules where needed.

Verification passed on Windows and WSL Ubuntu 24.04 with `cargo fmt --all -- --check`, strict workspace Clippy (`-D warnings`), and `cargo test --workspace -- --test-threads=4`. The Linux verification copy initially lacked `templates/android`, which `llirc` embeds at compile time. The missing template directory was copied from the working tree into the temporary Linux copy before rerunning verification. No runtime speedup is claimed for this refactor.

## F5 Android ABI v2

Specified the module ABI in `ANDROID_MODULE_ABI_V2.md` and implemented version 2 in `crates/llirc/src/codegen/android_abi.rs`. Version 2 preserves `LlirAbiValue` size and field offsets, bounds byte payloads at 4 MiB while preserving embedded NUL bytes, makes value release idempotent, and adds opaque generation-checked handles with create, resolve, close, and active-count operations. Shutdown drains active calls and reclaims handles, and initialization supports re-entry. `abi_v2_bytes_handles_lifecycle_and_sanitizers` covers the byte and handle lifecycle under sanitizers.

## F6 Android Lifecycle, Local Network, and Audio

Added and registered `std/android/audio.llir` for the minimal Android library profile. Wired Activity lifecycle events, runtime-permission callbacks, and `NsdManager.ResolveListener` through the Android platform bridge and JNI boundary. Hardware-level discovery and audio validation remains open.

## F7 Android UI and Platform-Service Bridge

Connected `LlirAndroidUiTree` dirty-mask updates through `nativeUiReset`, `nativeUiPutNode`, and `nativeUiCommitDirtyMask` in the Android JNI and Activity layers. The Android framework contract test passed, and the Android Gradle template built debug APKs for `arm64-v8a` and `x86_64`.

## F8 Android Support Decision

`ANDROID_SUPPORT_DECISION.md` keeps Android marked experimental. No physical devices were attached during validation, so two-device NSD/audio behavior and API 37+ instrumentation remain unverified on hardware.

## F9 Authoring, Diagnostics, and Task Corpus

Capability diagnostics now use source spans to report exact `line:col` locations, covered by `test_cli_capability_diagnostic_reports_exact_location`. The reproducible `scripts/f9_task_corpus.py` and `docs/performance/f9-task-corpus-2026-12-18.md` record `o200k_base` prompt-token counts, diagnostics, compile/run timings, and minimal executable sizes. The reported minimal executables are approximately 51.7–56.8 KiB. Treat these results as a named task corpus, not a general language ranking.

The user-reported final verification passed Windows formatting, strict Clippy, diff checks, and the full workspace suite. WSL Ubuntu 24.04 formatting, strict Clippy, and the locked full workspace suite also passed. Android Gradle `assembleDebug` completed successfully for both listed ABIs. Android support remains experimental pending physical-device checks.

## Rejected parser AST-count experiment

The `--timings=json` path counts AST nodes after parsing. A prototype replaced its explicit heap-backed traversal stack with recursive traversal, relying on the parser's 512-level nesting limit. Five Windows release samples from `scripts/benchmark_compiler_f1.py` showed no useful memory reduction and slower end-to-end `check --timings=json` results. For `1m_short_forms`, the median moved from `96.940 ms` to `103.128 ms`, while peak RSS changed from `35,364,864` to `35,422,208` bytes. For `near_limit_ok`, the median moved from `147.250 ms` to `160.200 ms`, while peak RSS changed from `45,809,664` to `45,805,568` bytes. The recursive implementation was rejected and the explicit-stack traversal retained. Raw samples are in `f5-ast-count-stack.json` and `f5-ast-count-recursive.json`.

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
- [Parser import-buffer optimization](performance/parser-import-buffer-2026-12-12.md)
- [Parser allocation and peak-memory reductions](performance/parser-storage-2026-12-12.md)
- [Compiler import setup optimization](performance/compiler-import-setup-2026-12-12.md)
- [Compiler frontend timing baseline](performance/compiler-baseline-2026-12-08.md)
- [Native compile/link baseline](performance/compiler-compile-baseline-2026-12-08.md)
- [Security and memory audit](security-and-memory-audit.md)
