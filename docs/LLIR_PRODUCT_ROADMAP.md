# LLIR Product Roadmap and Timeline

[Next release plan](strategy/LLIR_NEXT.md) · [Language comparison](strategy/COMPARISON.md) · [Open gates](strategy/GATES.csv)

**Planning start:** January 2027  
**Current baseline:** LLIR `1.0.0`, an early C11-emitting native compiler/runtime  
**Status:** proposed sequence and estimates; not a release commitment  
**Product direction:** [LLIR Vision](LLIR_VISION.md)

## Executive direction

Build LLIR into one concise, agent-friendly language for scripts, APIs and networking, websites, rendering, desktop, and Android. Serve solo developers working with agents and production teams equally. Keep the default language and runtime small. Put substantial capabilities in optional packages and platform adapters. Make generated code efficient; do not confuse low prompt-token counts with low runtime CPU or memory.

The first proof workloads are **CLI tools and HTTP APIs**. They fit the existing compiler and runtime, cover both individual and production use, and can be benchmarked and secured before LLIR takes on UI platform complexity.

The performance bar is Rust-class behavior on named, equivalent workloads. Beating a well-written Rust implementation is a per-workload result, never a language-wide promise. Compare correctness, throughput, latency, CPU per successful operation, peak memory, startup, executable size, and build time.

## Timeline assumptions

The calendar windows below assume a small team of roughly three engineers: compiler/language, runtime/performance, and tooling/ecosystem, with coding-agent assistance and regular external testing. They include integration and stabilization time, not only coding time. They assume Windows and Linux CI machines are available.

If one maintainer is contributing part-time, treat each phase as a 2–3× longer effort and defer graphics and mobile until the core/package/web gates pass. More agents can reduce implementation time, but cannot remove platform integration, review, security work, or real-device testing. Re-estimate at each gate using measured throughput.

## Milestone timeline

| Window | Milestone | User-visible result | Exit gate |
|---|---|---|---|
| **Baseline** | **M1: Existing compiler foundation** | LLIR `1.0.0` C11 codegen, `--diagnostics=json`, `--timings=json`, `fmt`, `lsp`, Windows/Linux CI | Workspace tests + ASan/UBSan + strict C11 passing on Windows and Linux |
| **Phase 2** | **M2: General-purpose CLI language foundation** | Typed `Result`/`Try`/`UnwrapOr` + unused-`Result` checks, hybrid arena+RC memory rules, `std/{cli,fs,json,proc,path,time,strings,collections}`, `llir.toml` + `llir.lock` | Build and distribute a real CLI app handling files, JSON, subprocesses, and errors; ASan/UBSan + CLI benchmark suite |
| **Phase 3** | **M3: Native systems & application runtime** | `std/{net,http,sql,task,sync,channel,ffi,log,crypto}` wrapping mature native libraries (implemented and tested) | Mixed fast/slow HTTP & SQLite stress tests, bounded memory, ASan/UBSan concurrency & FFI checks |
| **Phase 4** | **M4: Native desktop & graphics foundation** | Windowing, GPU 2D rendering, custom declarative UI (`rt_ui_sdl3.c`, `std/ui_sdl3.llir`, `std/ui.llir`, `examples/sdl3_dashboard.llir`) | 2-candidate prototype gate measured on startup, RSS, frame time, and LLIR ergonomics (**Done**; see [`M4_DESKTOP_PROTOTYPE_GATE.md`](M4_DESKTOP_PROTOTYPE_GATE.md)) |
| **Phase 5** | **M5: Production application ecosystem** | Desktop apps (`examples/m5_desktop.llir`, `ui_text_input`, `ui_scroll_list`, `ui_atlas_text`), web APIs, AI-first CLI (`inspect`, `explain`, `bench`, `verify`), packaging (`scripts/package_app.py`) | Desktop packaging and the web API foundation verified across Windows and Linux (**Done**; see [`M5_PACKAGING.md`](M5_PACKAGING.md)). The W1–W5 web framework implementation and starter are now present; the M7 release gate is still open. |
| **Phase 6** | **M6: Advanced performance & rendering** | Loop arena reclamation, inline `Vec` ops, SDL3 2D rect batching, `ui_shadow_panel`/`ui_gradient_v`, tiled SIMD `GPUMatMul`/`GPUDot` | Reproducible benchmark suite on JSON, matrix, HTTP, and desktop frame times (**Done**; see [`scripts/benchmark_m6.py`](../scripts/benchmark_m6.py)) |
| **Phase 7** | **M7: Web application framework** | Optional `std/web` for server-rendered pages, safe views, forms, cookies/CSRF helpers, static assets, and a Windows/Linux starter app | W1–W5 source implementation is present. Complete workspace, security, resource, matched-performance, and agent-authoring evidence before marking M7 released; see [`LLIR_WEB_FRAMEWORK_PHASE.md`](LLIR_WEB_FRAMEWORK_PHASE.md). |
| **Phase 8+** | **M8+: Platform expansion** | Mobile (Android/iOS), browser/Wasm frontend experiment, additional platforms, experimental backends | Android A0 build/package and A1 physical-device JNI smoke test passed on Android API 36 arm64. A1–A10 framework gates are documented. A2–A10 and the M7 release gates remain open. See [M8 Android phase](M8_ANDROID_PHASE.md) and the [Android framework implementation plan](superpowers/plans/2026-12-15-llir-android-framework-a1-a10.md). |

These are **gated estimates**. A milestone moves when its exit evidence exists. If memory safety or package distribution requires redesign, schedule moves rather than dropping the gate.

## Research conclusions that shape the plan

### 1. LLM source tokens and runtime efficiency are separate budgets

An LLM tokenizer counts model-specific text units. The LLIR lexer counts language tokens. Neither count determines the machine instructions or allocations of a compiled executable. Shorter source can reduce prompt/context cost; generated runtime overhead comes from the chosen representation, dispatch, allocation, I/O, and compiler output.

Measure both independently:

- **Agent authoring:** source/model tokens, successful compile rate, repair turns, wall time, diagnostic recovery, and task correctness across a versioned set of real tasks.
- **Compiler:** import, lex, parse, analysis, code generation, link time, generated C/IR size, peak RSS, and allocations.
- **Program:** startup, throughput, latency percentiles, CPU per successful operation, peak RSS, binary/package size, and error behavior.

Keep compact syntax where it reduces authored text without making behavior ambiguous. Prefer statically resolved/generic/compile-time abstractions when profiling shows they erase cleanly; do not ban higher-level code just because it was designed for people. Do not add dynamic dispatch, hidden allocation, or a runtime framework layer without a measured reason. See the [performance research note](performance/llir-universal-language-research-2026-12-08.md) and the existing [parser/runtime roadmap](LLIR_PERFORMANCE_MATURITY_ROADMAP.md).

### 2. Preserve the C backend until evidence says to replace it

The current C11 backend already gives LLIR a route to Windows/Linux toolchains and, in principle, Android's NDK. Keep it for the CLI/API foundation while adding phase measurements and backend-independent tests. In M0, prototype the smallest representative programs through the existing C backend and at most one alternative (LLVM IR or a portable code-generation library). Compare compiler installation size, generated binary size, compile latency, runtime speed, sanitizer support, debugging, FFI, Windows support, and Android cross-compilation.

Do **not** start a backend rewrite because another compiler is fashionable. A replacement advances only if it wins against predeclared criteria and has an incremental migration path. A C backend still requires strict runtime ownership rules and C sanitizers; it is not itself a memory-safety guarantee.

### 3. Define a safe memory model before adding broad libraries

Target safe defaults with an explicit low-level escape hatch. The implementation choice remains a design gate: evaluate ownership/borrow checking with static lifetime rules, region/arena inference, and reference-counted managed values on representative programs. Measure runtime cost, compiler complexity, diagnostics, FFI interaction, cycles, cancellation, and ease of agent code generation. Avoid committing to a garbage collector, ARC, or borrow checker based only on aesthetics.

The accepted design must specify who owns every returned string/buffer, how values cross async/request boundaries, what FFI promises, and how allocation failure is represented. Run memory-safety and concurrency tests before calling a library or app framework production-ready.

### 4. Use external libraries at stable seams, not as a language substitute

Keep the compiler core and default executable small. Wrap mature parsers, crypto/TLS, UI/webview, graphics, and platform APIs behind narrow LLIR modules. Prefer optional, pinned dependencies with known license, ABI, platform, binary-size, allocator-ownership, and update behavior. Do not implement cryptography, browser engines, TLS, or a complete widget stack from scratch.

For a first desktop direction, evaluate a system-webview host (Tauri/Wry-style) before bundling a browser engine. For Android, start with the NDK/Gradle integration and an explicit native UI bridge rather than promising that a desktop widget backend will port automatically. For rendering, choose a backend only after the app use-cases are specified. The source-backed choices and unresolved constraints belong in the [library evaluation](performance/library-evaluation-2026-12-08.md) and the new [universal-language research note](performance/llir-universal-language-research-2026-12-08.md).

### 5. Make “agent-friendly” an empirical quality gate

Create a fixed benchmark of tasks that agents must complete from a clean checkout: add a CLI command, parse structured data, build an HTTP endpoint, add validation, fix a compiler diagnostic, and update a dependency. Run the same tasks against selected Rust, Go, TypeScript/Node, and Python baselines. Pin model, prompt, tools, and versions; repeat tasks; score correctness and security as well as model tokens. Do not optimize only for one model's tokenizer or accept code that compiles but is unsafe or hard to maintain.

## Technical roadmap by workstream

### Language and compiler

1. Freeze the first language surface and compatibility policy before adding many syntax forms.
2. Add machine-readable diagnostics, source maps, formatter, module graph, build/test commands, and an LSP implementation using the standard editor protocol.
3. Instrument compiler phases and parser memory before optimizing. Prototype borrowed source-span tokens and arena-backed ASTs as separate changes; preserve diagnostics and import behavior.
4. Design `Result`/error propagation, collections, generics/specialization, module visibility, FFI, and concurrency semantics. Avoid syntax additions without executable examples and agent task tests.
5. Keep an alternative backend as a measured experiment; share the typed intermediate representation and conformance tests if a second backend is justified.

### Runtime and standard modules

1. Define common value ownership and failure semantics; make allocation failure and I/O errors observable.
2. Stabilize arguments/environment, filesystem, process, clocks, paths, serialization, logging, testing, and concurrency before expanding to many wrappers.
3. Keep networking incremental and bounded: request parsing, queue limits, backpressure, cancellation, pipeline ordering, TLS, and memory accounting are part of the module contract.
4. Reuse mature platform libraries through adapters. Make optional dependencies visible in package metadata and generated-binary reports.

### Web and application framework

1. Close the M7 web gates in [`LLIR_WEB_FRAMEWORK_PHASE.md`](LLIR_WEB_FRAMEWORK_PHASE.md): run full Windows/Linux suites and security review, record matched performance and agent-authoring results, then publish the starter support matrix.
2. Keep browser assets separate from the native server. Evaluate Vite as an optional build-time tool and HTMX as optional progressive enhancement; neither is a production server runtime dependency.
3. Do not claim LLIR runs in the browser. A browser/Wasm frontend is an M8+ backend experiment with its own standard-library and security contract.
4. For desktop, evaluate system webviews against native widgets using the same example app. Do not start by recreating Electron's bundled Chromium footprint.
5. For Android, compile native modules with the NDK, package by ABI through Gradle, and bridge lifecycle/UI through platform APIs. Confirm Android's C library and runtime API availability rather than assuming Linux equivalence.

## Quantitative release gates

| Gate | Required evidence |
|---|---|
| Agent authoring | At least 30 versioned tasks; report completion, tests, security defects, repair turns, wall time, and model-token usage for fixed model/tool versions |
| Compiler efficiency | Small/medium/large real corpus; phase timing and peak RSS; at least 5 interleaved release runs; no semantic or diagnostic regressions |
| Runtime performance | Matched fixtures and equivalent functionality; 5+ paired runs; report CPU/request, throughput, p50/p95/p99, RSS, startup, and executable size |
| Memory model | Sanitizers, fuzzing, failure injection, concurrency tests, FFI tests, and documented escape/ownership rules; no known unbounded growth under configured limits |
| Platform | Windows and Linux CI for core; app target must include clean build/package/run on real or emulated target devices and documented support matrix |
| Dependency | Pinned version, license/transitive-license inventory, ABI and platform support, package-size delta, ownership contract, and update plan |

Thresholds should be set after collecting baselines in M0. Do not choose favorable targets after seeing experimental results. Retain raw harnesses and fixtures so regressions can be reproduced.

## Risks and explicit non-goals

- **Scope explosion:** CLI, server, web framework, renderer, desktop, and Android cannot all be built at once. Keep one platform milestone active at a time.
- **False speed claims:** emit C11 and compact syntax do not guarantee runtime speed. Benchmark generated binaries under equal conditions.
- **Safety gap:** the current C runtime can have memory bugs. Capability flags are not an OS sandbox. Add static/runtime guarantees and process isolation where needed.
- **Dependency sprawl:** optional packages can still fragment ownership and platform support. Require adapters and a compatibility policy.
- **Platform parity:** Windows, Linux, and Android APIs differ. Define supported subsets and test each instead of hiding differences.
- **Human operations:** coding agents can author quickly, but people still review, debug, secure, release, and maintain the result. Optimize the whole delivery loop, not just code generation.

## First 30 days

1. Inventory current syntax/runtime features and mark implemented, partial, unsafe, or absent.
2. Build the first six agent benchmark tasks and at least ten CLI/API workload fixtures.
3. Add compiler phase timing and parser/compiler peak-RSS measurements without changing default output. Initial opt-in JSON output is documented in [Compiler Timing Output](performance/compiler-timings.md); refine phase boundaries before collecting optimization baselines.
4. Write decision records for memory ownership, module/package model, compiler backend experiment, and FFI.
5. Select one clean desktop sample and one Android sample as future acceptance fixtures; do not implement both platforms yet.
6. Run baseline builds and tests on Windows and Linux; publish exact compiler, C toolchain, machine, and resource limit metadata.

## Related documents

- [Vision](LLIR_VISION.md)
- [Technical guide](LLIR_TECHNICAL_GUIDE.md)
- [Performance, memory, and ecosystem roadmap](LLIR_PERFORMANCE_MATURITY_ROADMAP.md)
- [Compiler timing output](performance/compiler-timings.md) and [initial Windows/WSL2 frontend baseline](performance/compiler-baseline-2026-12-08.md)
- [Library evaluation](performance/library-evaluation-2026-12-08.md)
- [Web framework phase](LLIR_WEB_FRAMEWORK_PHASE.md) and [implementation plan](superpowers/plans/2026-12-10-llir-web-framework.md)
- [Universal-language research](performance/llir-universal-language-research-2026-12-08.md)
- [Security and memory audit](security-and-memory-audit.md)
