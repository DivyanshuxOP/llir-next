# About LLIR

![LLIR logo](assets/llir-logo.svg)

LLIR’s long-term goal is one fast, compact, agent-friendly language for scripts, APIs and networking, websites, rendering, and desktop and Android apps. Its syntax should be concise to write and predictable for coding agents, with a coherent set of language modules across targets. The performance aim is Rust-class performance on measured workloads, not an unsupported universal speed claim.

Today LLIR is an early native compiler and C runtime. It uses a prefix-style parenthesized syntax, emits C11, and builds native executables. It supports command-line programs and HTTP services plus filesystem, SQLite, networking, JSON, hashing, and other runtime operations. Windows and Linux are its primary tested targets. A complete web framework, rendering system, Electron/Tauri-style app platform, Android toolchain, and Rust-wide performance evidence are future work. See the [v1.0.0 release notes](docs/releases/v1.0.0-release-notes.md) for current release scope.

Read the [architecture map](docs/ARCHITECTURE.md) for module ownership and build flows, the [LLIR vision](docs/LLIR_VISION.md) for product direction, the [product roadmap](docs/LLIR_PRODUCT_ROADMAP.md) for timeline and release gates, and the [technical guide](docs/LLIR_TECHNICAL_GUIDE.md) for current language/compiler/runtime behavior, parser token limits, memory and CPU model, pipelining, and measured evidence. The [performance, memory, and ecosystem roadmap](docs/LLIR_PERFORMANCE_MATURITY_ROADMAP.md) lists engineering priorities and measurement gates.

## What LLIR provides

- **A small, explicit language surface.** Expressions and statements are forms such as `(Set count 3)`, `(If condition ...)`, and `(Call handler request)`. Types are inferred from expressions and function signatures.
- **Native compilation.** `llirc` emits C11, then builds a native program with the system C toolchain. It can also emit standalone C with `-c`.
- **System and service operations.** The runtime includes HTTP/1.1 `Serve` and `ServeTLS`, routing, request metadata, filesystem operations, SQLite, HTTP clients, WebSockets, JSON, CSV, regular expressions, hashing, and optional native UI support. GPU/OpenCL support is experimental, with limited device and workload coverage.
- **Explicit capability selection.** `--cap=...` enables or restricts language operations at compile time. `--fs-root=...` confines supported filesystem opcodes to a configured root. These controls reduce access through LLIR features; they are not an operating-system sandbox for arbitrary native code.
- **Request-scoped memory management.** HTTP handlers use request arenas for eligible temporary allocations. The runtime is implemented in C, so LLIR should not be described as formally memory-safe; pointer lifetime and native runtime correctness still matter.

LLIR has built-in HTTP server primitives. It does not currently ship a complete website framework with templates, sessions, forms, and an application ecosystem. The framework research recommends keeping transport and security controls in the runtime while building higher-level web features as an optional source library.

## Compiler and runtime flow

```mermaid
flowchart LR
    A[.llir source] --> B[llir-syntax: lexer, parser, AST, spans]
    B --> C[llirc: validation, type analysis, lowering]
    C --> D[C11 output]
    D --> E[platform C compiler]
    E --> F[native executable]
    G[C11 runtime sources] --> E
```

The runtime has two build forms:

- **Thin build:** generated program code includes `crates/llirc/src/runtime_fwd.h` and links to the cached runtime archive.
- **Standalone C (`-c`):** emitted C includes the runtime declarations from `rt_prelude.h` and embeds `rt/*.c`.

The runtime C files plus `rt_prelude.h` are the source of truth. `runtime_fwd.h` must stay API-compatible with the standalone declarations. This split keeps the compiler independent from the runtime implementation while allowing standalone C output.

## Repository map

```text
.
├── crates/
│   ├── llir-syntax/           Lexer, AST, parser, source spans, syntax tests
│   └── llirc/                 Compiler library and `llirc` command-line program
│       ├── src/codegen.rs     Type analysis, lowering, C emission, native build
│       ├── src/main.rs        CLI, compile/run/watch modes and options
│       ├── src/runtime_fwd.h  Thin-build runtime API declarations
│       ├── src/rt/             C11 runtime source and standalone prelude
│       └── tests/              Compiler, runtime, HTTP and security integration tests
├── examples/                  LLIR programs demonstrating language/runtime features
├── docs/
│   ├── performance/            Benchmarks, performance research and audit notes
│   ├── releases/               Release-specific reports
│   ├── superpowers/             Design specs and implementation plans
│   └── ...                      Security, web, language and contributor notes
├── fuzz/                       Fuzz harness instructions and corpus guidance
├── scripts/                    Token and HTTP stress utilities
└── .github/workflows/          Windows/Linux CI configuration
```

Build outputs and local benchmark artifacts belong under Cargo `target/` or ignored `target_*` directories. They are not source code and are not part of the documented benchmark evidence unless a report names and describes them.

### Where to make changes

- **Syntax or parsing:** `crates/llir-syntax/src/` and its tests.
- **Types, opcodes, or generated C:** `crates/llirc/src/codegen.rs` and compiler tests.
- **Runtime behavior:** `crates/llirc/src/rt/*.c`, runtime headers, and focused integration tests.
- **CLI flags:** `crates/llirc/src/main.rs` and CLI end-to-end tests.
- **User examples:** `examples/`.
- **Explanations and evidence:** `README.md`, this file, and the relevant topic under `docs/`.

## Performance comparison

The following is the median of five short Windows loopback rounds collected on December 3, 2026. Each server was pinned to two logical CPUs and the same Python client to two other CPUs. The client used 32 persistent tasks, checked every status, request ID, and body, and measured two seconds per route per round. The fixtures closed keep-alive connections after response 64. The table compares complete sample servers, not compiler quality.

| Server fixture | GET `/bench` req/s | GET `/json` req/s | POST `/echo` 4 KiB req/s | Peak RSS across routes |
|---|---:|---:|---:|---:|
| LLIR, IOCP on | 14,092 | 13,066 | 12,426 | 6.07 MiB |
| LLIR, IOCP off (`WSAPoll`) | 4,588 | 5,569 | 5,032 | 5.70 MiB |
| Rust, custom 16-worker server | 11,696 | 10,141 | 10,319 | 5.45 MiB |
| Go 1.22.2 (`net/http`) | 14,309 | 13,106 | 11,067 | 16.32 MiB |
| Node 25.9.0 (`node:http`) | 15,303 | 13,451 | 11,407 | 57.66 MiB |

In this sample, LLIR IOCP was about 2.4–3.1× faster than its own WSAPoll mode. Its request rates were near Go and Node on the tested routes. This does not establish a general advantage over Rust or Go: the Rust fixture is a custom blocking worker-pool server, the client is closed-loop, and the test uses loopback rather than a networked load generator. See the [full method, p95/p99 results, CPU measurements, and limitations](docs/performance/windows-iocp-comparison-2026-12-03.md).

## Security and operational limits

- `--cap` restricts which LLIR capabilities a program may use. It does not replace OS account restrictions, containers, or process isolation.
- `--fs-root` applies to supported LLIR filesystem operations. On POSIX, protect the configured root and its ancestors against hostile concurrent renames while the process runs; see the [security audit](docs/security-and-memory-audit.md).
- Plain HTTP on Windows can use IOCP; `LLIR_WIN_IOCP=0` selects the `WSAPoll` path. TLS follows a separate server path.
- SQLite read-connection reuse and its prepared-statement cache apply only to eligible HTTP worker reads when `LLIR_SQL_REUSE_READ_DB` is explicitly configured.
- The compiler and runtime have separate correctness and performance gates. Benchmark scores are always tied to a fixture, platform, compiler/runtime version, and load method.

## Research and references

These sources inform design and measurement choices. They do not prove that LLIR inherits another system's results.

- [LANCET (USENIX ATC 2019)](https://www.usenix.org/conference/atc19/presentation/kogias-lancet) studies open-loop tail-latency measurement and client-side measurement limits.
- [IX (OSDI 2014)](https://www.usenix.org/conference/osdi14/technical-sessions/presentation/belay) studies bounded packet batches, per-core processing, and coordination costs in a specialized dataplane.
- [Observer Effect and Measurement Bias in Performance Analysis](https://sape.inf.usi.ch/publications/cu-cs-1042-08.html) explains how instrumentation and environment choices can distort performance conclusions.
- [RFC 9112 §9.3](https://www.rfc-editor.org/rfc/rfc9112.html#section-9.3) defines HTTP/1.1 connection management and persistence.
- [NGINX development guide: event loop](https://nginx.org/en/docs/dev/development_guide.html#event_loop) documents an event-driven server architecture and offloading blocking work.
- [SQLite C interface §6](https://sqlite.org/cintro.html#binding_parameters_and_reusing_prepared_statements) documents bound parameters and prepared-statement reuse.
- [LLIR public performance research notes](docs/performance/llir-public-research-notes-2026-12-03.md) links those sources to LLIR-specific evidence and limits.

## Build and test

```sh
cargo build --release --workspace
cargo test --workspace
```

For supported CLI options:

```sh
llirc --help
```
