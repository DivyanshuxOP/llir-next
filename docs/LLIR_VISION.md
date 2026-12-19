# LLIR Vision

**Status:** product direction, not a claim about current feature completeness
**Current release:** `1.0.0`

## The goal

LLIR aims to become one fast, compact, agent-friendly language for building software across the stack: scripts and command-line tools, APIs and network services, websites, rendering workloads, and desktop and Android applications.

The authoring experience should let a person or coding agent describe intent with little ceremony, learn a small and consistent set of language rules, and use the same compiler, package ecosystem, and tooling across those jobs. The generated programs should have native performance and predictable CPU, memory, startup, and binary-size costs.

The performance target is **Rust-class performance where the workload and implementation permit it**. LLIR should aim to beat well-written Rust on specifically measured workloads, but that must be demonstrated with equivalent programs and repeatable measurements. No language is universally faster than Rust, Go, Node, or Python across every task.

## Product principles

1. **Compact to write, explicit to understand.** Keep syntax and common workflows concise. Make types, errors, effects, ownership/lifetimes where relevant, and resource limits understandable to both humans and agents.
2. **One language, coherent standard library.** Files, processes, data, networking, HTTP clients and servers, serialization, testing, and concurrency should have consistent names, errors, and behavior across platforms.
3. **Small core, rich modules.** Keep the compiler and core runtime lean. Put web frameworks, UI toolkits, database adapters, and other domain features behind stable language-level interfaces and optional packages.
4. **Native speed with bounded costs.** Optimize based on profiles. Publish CPU time, throughput, latency, peak memory, binary size, and compile time for named workloads. Preserve behavior, security, and capability controls when optimizing.
5. **Portable capabilities.** A program should declare what it needs. Platform adapters should provide equivalent behavior where possible and clearly report unsupported features where not.
6. **Designed for coding agents.** Favor predictable syntax, machine-readable diagnostics, formatter-enforced style, stable package metadata, discoverable APIs, small examples, and compiler errors that suggest actionable fixes. Optimize for the number of source tokens needed to express a task without making semantics ambiguous.

## Intended reach

| Area | Direction |
|---|---|
| Scripts and CLI tools | Fast startup, simple distribution, strong standard modules |
| APIs and networking | HTTP, sockets, TLS, async/concurrency, clients, routing, testing |
| Websites | An optional framework for routes, templates/components, forms, sessions, assets, and deployment |
| Rendering | A portable graphics/rendering interface with native backends and an explicit GPU story |
| Desktop apps | A native UI/application framework, with a thin webview adapter available when useful |
| Android apps | Cross-compilation, Android platform bindings, packaging, and lifecycle-aware UI integration |

“Universal” means a consistent language and development experience across these targets. It does not mean every target must be implemented in the compiler or that every program can run unchanged on every operating system. Platform-specific adapters remain necessary.

## What exists today

LLIR `1.0.0` is an early native compiler and C runtime. It has a compact parenthesized syntax, emits C11, and supports command-line programs, HTTP services, filesystem operations, SQLite, HTTP clients, WebSockets, JSON, CSV, hashing, regular expressions, and selected GPU/native-UI operations. Windows and Linux are its primary tested targets.

The current release has an early W1–W5 website framework slice and an experimental Android target. It is **not yet** a complete general-purpose standard library or package ecosystem, a production-ready website framework, a mature rendering system, an Electron/Tauri replacement, or a supported Android development platform. It also does not establish Rust-class performance across representative workloads. The [technical guide](LLIR_TECHNICAL_GUIDE.md) documents current behavior and evidence; the [maturity roadmap](LLIR_PERFORMANCE_MATURITY_ROADMAP.md) tracks the work needed to close those gaps.

## A practical path

1. **Language foundation:** settle the syntax and semantics for modules, errors/results, collections, concurrency, resource ownership, package metadata, formatting, and diagnostics. Keep compatibility rules explicit.
2. **Performance and safety:** add allocation/peak-memory and compile-phase instrumentation; build reproducible workload suites; fuzz parser and runtime inputs; harden FFI and capability boundaries; optimize measured bottlenecks.
3. **Agent-ready tools:** deliver a stable formatter, language server, package manager, test runner, docs generation, cross-compilation workflow, and structured diagnostics.
4. **Portable standard modules:** provide consistent filesystem, process, crypto, serialization, HTTP client/server, database, and async/concurrency interfaces through small platform adapters.
5. **Framework ecosystem:** build web and application frameworks as optional packages on those interfaces. Evaluate mature external libraries before writing replacements; use narrow adapters and track license, ABI, binary-size, and platform costs.
6. **Broader targets:** add rendering, desktop, and Android backends only after the language, package model, FFI, cross-compilation, and deployment tooling can support them sustainably.

Each stage should ship working examples, compatibility notes, security review, and measured resource costs. A feature is not “done” merely because a binding compiles.

## How to judge progress

- A small task takes fewer source tokens and less setup than an equivalent mainstream-language example, while remaining readable and diagnosable.
- Equivalent optimized builds are compared with Rust, Go, Node, and Python where relevant. Report workload, compiler/runtime versions, hardware, flags, warm-up, repetitions, throughput, p50/p95/p99 latency, CPU, peak RSS, and binary size.
- Performance claims distinguish cold start from steady state, keep-alive from fresh connections, and parser/compiler time from application runtime.
- Security and reliability suites cover malformed input, concurrency, cancellation, memory lifetime, filesystem containment, dependency updates, and platform-specific behavior.
- Package and framework choices keep the default compiler/runtime small and allow applications to opt into larger dependencies.

## Related documents

- [Technical guide](LLIR_TECHNICAL_GUIDE.md): current compiler/runtime behavior and measured evidence.
- [Performance, memory, and ecosystem roadmap](LLIR_PERFORMANCE_MATURITY_ROADMAP.md): engineering priorities and measurement gates.
- [Product roadmap and timeline](LLIR_PRODUCT_ROADMAP.md): staged milestones for compiler, runtime, web, desktop, Android, and rendering.
- [Library evaluation](performance/library-evaluation-2026-12-08.md): candidate libraries and integration tradeoffs.
