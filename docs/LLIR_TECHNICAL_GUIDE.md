# LLIR Technical Guide

**Documented source version:** LLIR `1.0.0`  
**Status:** guide to the current compiler/runtime plus measured performance and future work  
**Updated:** 2026-12-10

There is no `v0.1.5` tag in this repository. The current workspace crates are version `1.0.0`, so this guide describes the current code rather than inventing a historical release. Version-specific release facts belong in [`releases/v1.0.0-release-notes.md`](releases/v1.0.0-release-notes.md).

## 1. What LLIR is for

LLIR is a statically typed, prefix-style programming language and native compiler for compact command-line programs and system services. Its compiler is written in Rust. It parses `.llir` source, validates and lowers the program, emits C11, then invokes a platform C compiler to create a native executable. A C runtime provides networking, memory, file, database, cryptography, JSON, and other system operations.

The long-term product goal is broader: one concise, agent-friendly language for scripts, APIs and networking, websites, rendering, and desktop and Android applications. The language should hide repetitive platform setup behind coherent standard modules and optional frameworks. It should target Rust-class performance where equivalent programs and measurements support that claim. See the [LLIR vision](LLIR_VISION.md) for the product principles and stages.

This guide describes the current `1.0.0` implementation, which is an early native compiler and C runtime—not the finished universal platform. Its existing strengths are native compilation, command-line tools, HTTP services, and several system/runtime operations. A full website framework, rendering stack, desktop/Android app platform, and a Rust-wide performance result remain future work. Short source and LLM-token counts are authoring goals; they do not by themselves make generated programs faster.

LLIR is not currently a self-hosted compiler, a formally memory-safe language, or a full web framework. `--cap` and `--fs-root` constrain supported LLIR operations; they do not sandbox arbitrary native code or replace operating-system process isolation.

## 2. First program and compiler commands

```llir
(Set name "LLIR")
(P (Cat "Hello from " name "\n"))
(Ret 0)
```

Compile and run a source file, emit standalone C, restrict capabilities, or watch a source file:

```sh
llirc hello.llir -o hello
llirc run hello.llir
llirc hello.llir -c -o hello.c
llirc hello.llir --cap=net,fs --fs-root=./data
llirc watch hello.llir
```

`llirc --help` is authoritative for the current CLI syntax. The capabilities recognized by the current CLI are `net`, `sqlite`, `gpu`, `sh`, `fs`, `ffi`, `all`, and `none`. Programs that use OS APIs directly through generated/native C are outside this capability restriction.

Programs use forms such as `(Set x 1)`, `(If predicate ...)`, `(Fn name (arg) ...)`, `(Call name value)`, `(Serve port ...)`, and `(Route "GET" "/path" ...)`. Types are inferred from literals, opcode rules, and function signatures. The parser and compiler validate forms and arity before emitting C. The historical [`llir-v0.2-spec.md`](llir-v0.2-spec.md) is not a complete v1.0 language reference; use current parser/codegen behavior and examples when they disagree.

## 3. Compiler and runtime architecture

```mermaid
flowchart LR
    S[.llir files] --> I[Import resolution and source limits]
    I --> L[Lexer: tokens and source positions]
    L --> P[Parser: AST and optional span tree]
    P --> V[Validation, type inference, capability checks]
    V --> C[C11 code generation]
    C --> R[Runtime cache or standalone runtime]
    R --> N[Platform C compiler and linker]
    N --> X[Native executable]
```

### Rust crates

- `crates/llir-syntax/` defines the lexer, token types, AST, parser, source spans, and syntax tests.
- `crates/llirc/` contains the compiler library, command-line tool, C code generator, runtime headers, and C runtime.
- `crates/llirc/src/codegen.rs` is the current compiler/type-analysis/lowering/C-emission implementation. It is large; substantive decomposition should preserve language behavior and be handled as a focused refactor.
- `crates/llirc/src/main.rs` handles CLI parsing, compile/run/watch modes, and options.

### The two runtime build modes

- **Thin native build:** generated C includes `crates/llirc/src/runtime_fwd.h` and links a cached runtime archive.
- **Standalone C (`-c`):** generated output embeds the declarations in `rt_prelude.h` and the `rt/*.c` runtime sources.

`crates/llirc/src/rt/*.c` plus `rt_prelude.h` are the canonical runtime implementation. Keep declarations in `runtime_fwd.h` in sync. A runtime function must work in both thin and standalone modes.

## 4. Parser tokens, LLM tokens, and source limits

The parser’s token count and an LLM tokenizer’s token count describe different things:

- **LLIR lexer tokens** are syntax units such as parentheses, identifiers, numbers, and string literals. Their count and owned storage affect compiler work and memory.
- **LLM tokens** estimate how much text a model processes. They do not indicate parser speed, generated binary size, runtime memory, or CPU.

The current lexer stores token kinds with source line/column positions. Identifier and string tokens own decoded `String` values. The parser consumes the token vector into the AST, moving those owned strings instead of cloning them. Span-aware parsing also builds a span tree for diagnostics. The current parser is still not zero-copy; compact tokens that reference source ranges are a future experiment.

| Parser limit | Current value | Scope |
|---|---:|---|
| Source size | 16 MiB | Cumulative across root source and distinct imported files |
| Tokens | 262,144 | Cumulative across root source and distinct imported files |
| Expression nesting | 512 | Recursive parse depth |
| Import nesting | 16 | Import recursion |

These ceilings prevent unbounded input growth but are not a precise compiler-memory budget. Current work does not yet report peak bytes by lexer, AST, spans, analysis, code generation, and native build phase.

The token-to-AST move was compared against the parser at the `v1.0.0` commit (`2110c66`) on a synthetic 2,025,000-byte input with 25,000 forms. Windows median parse time was 47.14 ms before and 41.88 ms after across five paired process runs (11.2% lower). Ubuntu 24.04 WSL was effectively neutral after a ten-pair follow-up (21.85 ms before, 21.82 ms after). Peak RSS and allocations were not measured. This does not establish a general parser-speed or memory win. Reproduce with:

```sh
python scripts/benchmark_parser_ab.py --baseline-ref v1.0.0 --pairs 5
cargo bench -p llir-syntax --bench parser-throughput
```

The benchmark fixture is synthetic. A representative corpus must include normal programs, imports, large strings, many short forms, span-aware parsing, and near-limit files before changing parser defaults.

The separate [`benchmark_tokens.py`](../scripts/benchmark_tokens.py) compares three exact code snippets under `o200k_base`. It reports prompt-text counts only; its output must not be used as a compiler or runtime benchmark.

## 5. Runtime memory and concurrency model

LLIR runtime memory has multiple owners and lifetimes:

- **Global tracked allocations** are process-lifetime values. The global arena is synchronized across threads.
- **Request arena** holds eligible request-local values and reclaims them together. Its default limit is 2 MiB per request (`LLIR_REQ_MEMORY_LIMIT`). Its slabs start at 16 KiB and grow by 64 KiB; large allocations use a separate path. Values that escape the request must be copied/promoted to longer-lived storage.
- **Thread-local scratch** is temporary working memory with a 32 KiB default arena. Scratch pointers cannot be retained across a reset.
- **Loop-scoped arena reclamation** is emitted for eligible main-scope loops whose values do not escape or carry across iterations.
- **Event-server buffers and queues** have aggregate limits separate from the request arena. Realloc growth accounts for old and new capacities at the same time so the transient peak is bounded too.

The C runtime requires explicit pointer-lifetime review. Never inspect an arbitrary pointer’s allocator header; first prove it belongs to the request arena or scratch arena with the ownership helpers. ASan/UBSan/LSan tests catch many errors but do not prove formal memory safety.

### HTTP server defaults and bounds

| Setting | Default | Valid range / effect |
|---|---:|---|
| Blocking workers (`LLIR_SERVE_WORKERS`) | 16 | 1–64 workers |
| Concurrent connections (`LLIR_MAX_CONNS`) | 1,024 | 1–1,024 connections |
| Complete-request queue (`LLIR_QUEUE_CAP`) | 256 | 1–256 queued requests |
| Header limit (`LLIR_MAX_HDR`) | 16 KiB | 1–64 KiB |
| Request body (`LLIR_MAX_BODY`) | 256 KiB | 1 KiB–16 MiB |
| Aggregate ingress capacities (`LLIR_INGRESS_BUFFER_MAX`) | 64 MiB | 4 KiB–1 GiB; excess allocation is rejected with HTTP 503 |
| Aggregate live response buffers (`LLIR_RESP_BUFFER_MAX`) | 64 MiB | 1 KiB–1 GiB |
| `(RespFile ...)` file limit (`LLIR_RESP_FILE_MAX`) | 16 MiB | 1 KiB–256 MiB |

These are independent controls. A rough upper bound must account for per-connection state, retained input buffers, queued raw requests, active responses, worker-local request arenas, TLS state, and application allocations. Multiplying one limit by connection count is not a substitute for measuring the complete process.

### CPU and scheduling

Linux plain HTTP uses an `epoll` event loop. Windows plain HTTP uses IOCP by default, with `LLIR_WIN_IOCP=0` selecting the `WSAPoll` fallback. TLS uses a separate poll-based path. Eligible compiler-proven nonblocking plain-HTTP routes can run on the event-loop thread; `LLIR_EV_FAST_PATH=0` disables this path. Blocking operations use a bounded worker queue. `LLIR_LEGACY_SERVE=1` selects the legacy server.

More workers are not automatically faster, especially on one-core/low-memory hosts. Queueing, lock contention, wakeups, scheduling, C-library work, and memory pressure all affect CPU time per successful request. Benchmark worker counts such as 1, 2, 4, 8, and 16 under a fixed CPU quota before changing defaults.

### HTTP/1.1 keep-alive and pipelining

The event server reads a request, validates framing and configured limits, and dispatches complete work to an event-loop fast path or a bounded worker queue. It keeps connection state and buffers until the response is written or the connection closes. HTTP/1.1 pipelining requires response order to match request order even when handler durations differ; current tests include pipelining and slow/fast/slow ordering probes.

### Response headers

Inside a `Serve` route, `(RespHeader name value)` returns `1` when a custom header is staged and `0` when rejected. `std/http.llir` exposes the same operation as `(Call http_resp_header name value)`. Headers retain insertion order and may repeat, which allows distinct `Set-Cookie` fields. The runtime limits a response to 32 custom fields, 8192 aggregate bytes, 256 bytes per name, and 4096 bytes per value. Header names must use HTTP token characters; values reject control bytes (except horizontal tab). Runtime-managed framing fields, including `Content-Length`, `Connection`, `Transfer-Encoding`, and `X-Request-Id`, cannot be overridden. Staging resets at request setup and after response emission. This API does not yet supply cookie, redirect, or session helpers.

Pipelining must stay bounded. Do not let a connection accumulate unlimited parsed requests or completed responses while a prior response is blocked. Preserve body/header limits, response caps, deadlines, queue backpressure, shutdown behavior, and request-arena ownership when optimizing the path.

An instrumented two-CPU WSL run measured two queue transitions per request, about 140 μs mean combined queue wait for keep-alive, roughly 170 header-terminator scan positions, and 76 explicit request-copy bytes per keep-alive request. These are useful leads, not proof that a worker handoff or parser pass should be removed. The report includes the workload and measurement limitations: [`mixed-http-two-cpu-2026-12-03.md`](performance/mixed-http-two-cpu-2026-12-03.md).

## 6. Performance goal and current evidence

### Goal

The target is to make LLIR competitive with and eventually faster than a named Rust implementation on selected, equivalent workloads. “Faster than Rust” is not a general language claim. A claim needs an equivalent service/operation, same machine and CPU budget, same input/output behavior, repeated interleaved runs, and published latency, error, memory, and CPU-per-successful-request results.

For a selected workload, a proposed win gate is at least 10% more successful throughput, zero correctness errors, p95/p99 no more than 5% worse, and no material peak-memory regression across five paired runs. If the measurements do not meet the gate, report the result without making the speed claim.

### What existing comparisons say

The December 2 WSL matched `/bench` fixture measured LLIR at 20,583 requests/s keep-alive and 5,138 requests/s with connection close. The custom Rust fixture measured 34,947 and 6,356 requests/s, respectively. The three-run tails had large moving outliers, especially for connection close. LLIR used 2.50 MiB sampled peak RSS on keep-alive and 2.38 MiB on close; the custom Rust server used 2.50 and 2.73 MiB. See [method and limitations](performance/v1.0-matched-http-benchmark-2026-12-02.md).

In the December 3 mixed fast/20 ms slow route test on two CPUs, LLIR delivered 14,451 fast keep-alive requests/s; the custom Rust fixture delivered 18,630 and Go delivered 17,673. All scored fixtures reported zero errors/timeouts. The LLIR fast p95/p99 were 1.99/2.87 ms in that setup. It did not establish a throughput win over Rust or Go. See [mixed-load results](performance/mixed-http-two-cpu-2026-12-03.md).

Windows IOCP did substantially better than LLIR’s own WSAPoll fallback in one matched five-round test, and was near the Go/Node fixtures on the listed routes. That compares particular complete server fixtures; it does not prove LLIR is generally faster than another language. See [Windows IOCP comparison](performance/windows-iocp-comparison-2026-12-03.md).

### What to measure next

- **Compiler:** import/file read, lexing, parsing, span construction, type analysis, lowering, C emission, runtime-cache lookup/build, and native link as separate timings. Report bytes, tokens, node count, generated C size, cache status, and peak RSS. Keep cold and warm builds separate.
- **Parser:** measure parse-only and span-aware parse on actual LLIR projects and synthetic near-limit files. Track tokens/s, allocations, allocated bytes, and peak RSS. A compact source-span-token prototype should be compared against the current parser before adoption.
- **HTTP:** report successful req/s, CPU ms per successful request, p50/p95/p99, errors/timeouts, peak RSS, queue wait/depth, header scan work, copy bytes, and pipeline depth.
- **Workload shapes:** keep-alive, fresh connections, mixed fast/slow handlers, ordered pipelined requests, near-limit bodies/responses, SQLite reads/writes, TLS, and one-/two-core quotas.
- **Method:** alternate baseline/candidate order, use an open-loop load for saturation/tail latency, and keep the client CPU from becoming the bottleneck. Report the raw run samples and exact fixture source.

See the separate [performance and memory roadmap](LLIR_PERFORMANCE_MATURITY_ROADMAP.md) for priorities and numeric research targets.

## 7. External libraries and framework direction

LLIR should reuse mature libraries for complicated protocols and formats rather than reimplementing security-sensitive edge cases. Each library must fit LLIR’s platform, binary-size, licensing, memory-ownership, and standalone-C constraints. Adding a library is a decision after profiling, not a default optimization.

| Area | Candidate/direction | Current decision |
|---|---|---|
| Parser/lexer | Logos or a compact source-span scanner | Benchmark a lexer prototype. Keep LLIR’s parser and diagnostics until grammar complexity or profiles justify a change. Avoid owned token strings where source offsets suffice. |
| Parser composition | winnow | Consider if parser maintenance/error recovery becomes costly; it is not automatically faster and does not replace LLIR import, AST, or type rules. |
| AST allocation | bumpalo | Prototype only after allocation profiling. Measure peak RSS and drop/lifetime behavior; an arena can retain memory until the parse phase ends. |
| JSON | yyjson | Evaluate only if JSON is a material hotspot and UTF-8, binary-length, error, and response-budget semantics map safely. |
| Event loop | libuv | Alternate-backend research only if maintaining epoll/IOCP/WSAPoll is a verified cost. Do not layer a second scheduler on current socket ownership. |
| Database | SQLite C library | Continue using the existing SQLite interface; reuse is bounded to worker-owned read connections/statements and must retain cleanup rules. |
| HTTP client | libcurl / platform facilities | Linux already dynamically loads libcurl; Windows uses WinHTTP. Replacing or bundling must preserve SSRF checks, deadlines, response caps, and packaging. |
| Allocator | mimalloc | Keep as an opt-in experiment after subsystem allocation counts identify allocator cost. It does not replace request arenas or memory limits. |
| Measurement tools | Criterion, `perf`, ETW/WPA, sanitizers, load generators | Development tooling only. Keep profiling outside scored latency runs when instrumentation changes behavior. |

Compiler-side Rust crates change compiler build time and compiler binary size, but do not automatically add dependencies to generated executables. C runtime libraries affect native program linkage and deployment. Preserve one clear adapter per external library, document allocator ownership, pin versions, track licenses/SBOM, and test Windows, Linux, thin builds, and standalone C builds where applicable. Detailed sources, licenses, footprint, and gates are in the [library evaluation](performance/library-evaluation-2026-12-08.md).

For websites, keep transport, TLS, filesystem containment, resource budgets, and capability checks in the runtime. Put templates, sessions, forms, and higher-level middleware in an optional LLIR source library that composes the core instead of silently replacing it. See the [web framework background](llir-web-framework-background.md).

## 8. Security model and limits

- `--cap=...` rejects uses of disabled LLIR capabilities at compile time. It is not an OS sandbox for arbitrary native code.
- `--fs-root=...` confines supported LLIR file operations. Windows uses verified handles; Linux uses root-relative `openat2`/`openat` operations. See the [security and memory audit](security-and-memory-audit.md) for platform limits, including POSIX root/ancestor rename assumptions.
- HTTP input, queues, request arenas, and response capture have explicit bounds. Keep bounds and error behavior part of any optimization’s interface.
- The runtime is C and must be reviewed for memory safety. Every runtime C change should build with `-std=c11 -Wall -Wextra -Werror` and relevant ASan/UBSan/LSan harnesses on both primary operating systems.
- Use the OS CSPRNG for security-sensitive randomness. Do not write cryptographic primitives or protocol parsing ad hoc when an established system library fits.

## 9. Repository map

```text
.
├── ABOUT.md                         Short project orientation
├── crates/
│   ├── llir-syntax/                  Lexer, AST, parser, span types, parser benchmark/tests
│   └── llirc/
│       ├── src/main.rs               CLI and watch/run modes
│       ├── src/codegen.rs            Validation, type analysis, lowering, C emission
│       ├── src/runtime_fwd.h         Thin-build declarations
│       └── src/rt/                   Canonical C runtime and standalone prelude
├── examples/                         LLIR example programs
├── docs/
│   ├── releases/                     Version-specific release notes/reports
│   ├── performance/                  Benchmark methods, results, and library research
│   ├── superpowers/specs/             Language/architecture specifications
│   └── superpowers/plans/             Dated implementation plans
├── benchmarks/                       Checked-in benchmark fixtures and drivers
├── scripts/                           Local test/benchmark utilities
├── fuzz/                              Fuzzing instructions/corpus guidance
└── .github/workflows/                 CI and release workflows
```

Build outputs belong in `target/` or ignored `target_*` directories. Do not treat local ignored benchmark artifacts as reproducible public evidence unless the fixture and method are checked in and described.

## 10. Build and verification

To build LLIR from source, install Rust/Cargo. To compile LLIR programs, also install GCC on Linux or Clang/llvm-mingw on Windows. Prebuilt compiler archives do not require Cargo.

```sh
cargo build --release --workspace
cargo test --workspace
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
```

Windows and Linux x86_64 are the primary tested targets. Run the workspace suite on both after source changes. For runtime C changes, check strict warnings and sanitizer-backed C integration tests on both OS families. No soak is part of the current plan.

## Related references

- [LLIR vision](LLIR_VISION.md)
- [Product roadmap and timeline](LLIR_PRODUCT_ROADMAP.md)
- [Performance, memory, and ecosystem roadmap](LLIR_PERFORMANCE_MATURITY_ROADMAP.md)
- [Project summary and quick start](../ABOUT.md)
- [v1.0.0 release notes](releases/v1.0.0-release-notes.md)
- [Contributor handoff and runtime environment variables](CODEX_HANDOFF.md)
- [Performance, memory, and ecosystem roadmap](LLIR_PERFORMANCE_MATURITY_ROADMAP.md)
- [Documentation index](README.md)
