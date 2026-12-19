# LLIR Codebase Review

**Reviewed:** 2026-12-16  
**Scope:** workspace architecture, runtime correctness, platform evidence, tests, performance evidence, and agent-facing documentation.  
**Status:** read-only review. No product code was changed.

## Executive summary

LLIR has a substantial native compiler and runtime foundation. The repository contains a parser and formatter, typed analysis and C11 code generation, a CLI and early LSP, modular C runtime sources, an HTTP server and client, SQLite, FFI, desktop UI adapters, Discord helpers, web examples, and an experimental Android library path. Windows and Linux are the evidence-backed primary targets.

The review found one high-confidence concurrency defect in worker shutdown, one socket reliability weakness, and material drift in capability and agent documentation. The Android work is ahead of the capability inventory, although it remains experimental and narrow. Performance improvements are documented for named workloads, but the available evidence does not support a general claim that LLIR is faster than Rust or uses a fixed fraction of its memory.

Recommended order is to fix and test worker self-wait, make socket writes report and handle interrupted/failed sends, reconcile capability and skill documentation, then strengthen runtime-profile and platform support gates. Broader web, Android, WASI, and package ecosystem expansion should build on those contracts.

## Review evidence

- Read the compiler/runtime architecture, capability inventory, Android phases and ABI contract, performance roadmap, release readiness docs, CI workflows, and LLIR agent skill.
- Read-only source audits were performed in parallel for compiler behavior, runtime behavior, and platform/documentation claims.
- A source-cited research note was added at [LLIR platform, safety, and performance research](research/llir_platform_safety_research_2026-12-16.md).
- On Windows, `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace -- --test-threads=4` passed.
- On WSL Ubuntu 24.04, `cargo test --workspace --locked --quiet -- --test-threads=4` passed. Windows-only tests are cfg-skipped on Linux.
- This review did not run external service smoke tests or a fresh cross-language performance comparison.

## Findings by priority

### P1 — A worker can deadlock by waiting for the worker pool

**Confidence:** high.  
**Evidence:** [`rt_threads.c`](../crates/llirc/src/rt/rt_threads.c#L158) `llir_wait_threads` detects the current thread's slot and skips joining it. The subsequent active-slot scan at [`rt_threads.c`](../crates/llirc/src/rt/rt_threads.c#L208) still counts that same slot. The current worker therefore loops forever when it calls `WaitTasks` or cleanup that invokes `llir_wait_threads`.

**Impact:** a worker task that waits for the pool can hang indefinitely. This can also prevent orderly process shutdown. Existing concurrency tests cover bounded channels, mutexes, and ordinary task completion, but do not exercise a worker calling `WaitTasks` itself.

**Recommended action:** define the intended semantics for pool waits called from a worker. Either reject/report that call or make the active-task accounting exclude the caller while preserving child-task semantics. Add a regression test with a bounded timeout on Windows and Linux, and run it under the C sanitizers where available.

### P2 — Socket send/receive error handling can truncate or lose progress

**Confidence:** high for missing retry/reporting; frequency depends on platform and socket state.  
**Evidence:** [`rt_net_sql.c`](../crates/llirc/src/rt/rt_net_sql.c#L745) returns immediately when `recv` reports an error. [`llir_sock_write_n`](../crates/llirc/src/rt/rt_net_sql.c#L771) loops over partial sends but stops on every `send <= 0`. POSIX `EINTR` is not retried. The writer returns `void`, so most callers cannot distinguish a complete response from a truncated one.

**Impact:** interrupted or failed writes can leave a client with an incomplete HTTP/WebSocket payload, while application code may proceed as though the response was sent. TLS and plain socket paths also need consistent error semantics.

**Recommended action:** introduce a result-returning internal write primitive, retry retryable interruptions, define behavior for zero progress and closed sockets, and propagate failure to response handling. Keep the public opcode behavior compatible if required. Test partial writes, interrupted calls, peer close, TLS write failure, and binary payloads with deterministic socket shims.

### P2 — Android ABI lifecycle shutdown can race an exported call

**Confidence:** medium.  
**Evidence:** generated wrappers check the atomic lifecycle state at entry in [`android_abi.rs`](../crates/llirc/src/codegen/android_abi.rs#L279). `llir_abi_shutdown` sets the state and cleans up the calling thread in [`android_abi.rs`](../crates/llirc/src/codegen/android_abi.rs#L138), without waiting for already-entered calls. The ABI contract documents concurrent calls for a restricted call graph and process-lifetime module loading in [`ANDROID_MODULE_ABI.md`](ANDROID_MODULE_ABI.md#L154), but the generated header also exposes shutdown.

**Impact:** a host that invokes shutdown concurrently with an exported call has no synchronization guarantee. Current lifecycle tests exercise sequential init/shutdown and thread cleanup.

**Recommended action:** specify whether shutdown requires host-side quiescence. If it does, state that clearly in the header and contract and test the supported calling sequence. If runtime synchronization is intended, add an in-flight call gate and wait protocol, including concurrent init/shutdown tests. Do not claim dynamic unload safety.

### P2 — Agent skill advertises Android commands that are not the current workflow

**Confidence:** high.  
**Evidence:** [`.agents/skills/llir/SKILL.md`](../.agents/skills/llir/SKILL.md#L39) lists `llirc init --android`, `--target=android`, `llirc build --target=android`, and `llirc run --target=android`. The current CLI instead scaffolds Android through `llirc init android` and the tested Android build uses the external NDK/Gradle project documented in [`M8_ANDROID_PHASE.md`](M8_ANDROID_PHASE.md). The skill also presents `std/android.llir` as providing APIs more broadly than the phase gates currently support.

**Impact:** coding agents may issue invalid commands or assume Android APIs and release support exist, causing wasted work and inaccurate status claims.

**Recommended action:** rewrite the skill from current CLI help, integration tests, and M8 docs. Label the NDK/Gradle path experimental and list only APIs verified by contract tests. Add a small documentation check that validates command examples against `llirc --help` or CLI integration tests.

### P1 — Android A7/A8/A11/A12 host adapters are not connected to the corresponding Android services

**Confidence:** high by direct source inspection.  
**Evidence:** The template activity only invokes the ABI smoke function in [`MainActivity.java`](../templates/android/app/src/main/java/dev/llir/template/MainActivity.java#L12). The audio adapter in [`llir_android_audio.c`](../templates/android/app/src/main/cpp/llir_android_audio.c) implements an in-memory PCM ring and permission/foreground flags, but contains no AAudio stream creation or capture/playback callbacks. [`llir_android_net.c`](../templates/android/app/src/main/cpp/llir_android_net.c#L206) validates an NSD callback and increments a counter instead of invoking Android `NsdManager`. [`llir_android_services.c`](../templates/android/app/src/main/cpp/llir_android_services.c#L36) validates SAF URI strings, stores values in fixed in-memory arrays, and increments notification/work counters. The separately built `app2_framework` test app exercises those C models and manually applies UI state through its own JNI methods.

**Impact:** host C tests, NDK compilation, loopback UDP, and UI state benchmarks establish bounded helper behavior. They do not establish microphone/speaker access, Android permission request/revocation, real NSD discovery, persisted Keystore secrets, SAF document access, posted notifications, scheduled WorkManager tasks, or a reusable Java/Kotlin UI bridge. The Android framework should remain experimental and these A7/A8/A11/A12 platform features should not be described as implemented Android APIs.

**Recommended action:** update phase status to distinguish contract helpers from Android integration. Implement one thin JNI/Kotlin adapter per platform service, then add instrumentation tests that exercise the actual Android APIs. Prioritize real foreground audio input/output and local peer discovery before further micro-optimizations, since they are core to the intended Android use case.

### P2 — The first UI “jank” comparison used different update algorithms

**Confidence:** high.  
**Evidence:** the first app2 test reapplied all 32 Java Views each frame but let the LLIR path apply only the two dirty nodes. It measured synchronous setter work in a UI-thread runnable without `Choreographer` frame timing. The old `79.5×` and “jank” labels were therefore not a comparable language benchmark or display-jank measure.

**Status:** replaced by a five-round, alternating-order comparison of Java full updates, Java-side dirty diffing, and LLIR native-state/JNI dirty diffing. Two fresh app launches on the connected API 36 device measured `1,666–1,723 ms`, `22.59–23.14 ms`, and `18.41–19.24 ms` respectively for 200 frames. The LLIR path was about 20–23% faster than the Java dirty path in this fixture. This is one-device bridge evidence only. The report now labels update-call timing and states that actual display jank remains unmeasured.

### P2 — Capability inventory contradicts current source and itself

**Confidence:** high.  
**Evidence:** [`LLIR_CAPABILITY_INVENTORY.md`](LLIR_CAPABILITY_INVENTORY.md#L13) says check, fmt, test, and LSP commands are absent, while its table later says they are present. It describes Android as an A0/A1 probe without APIs at [the Android row](LLIR_CAPABILITY_INVENTORY.md#L64), but [`M8_ANDROID_PHASE.md`](M8_ANDROID_PHASE.md) records A0–A3 and contract tests for audio, networking, and UI bridge layers. The inventory is marked checked on Dec 10, before those later changes.

**Impact:** roadmap and release decisions may rely on stale evidence. Existing claims can understate tested prototype coverage while overstating or conflating support status.

**Recommended action:** refresh the inventory from current tests and docs. For each target, distinguish implementation present, host-mock-tested, device-tested, packaged, and supported. Keep Android experimental until its documented A4/A5 gates pass.

### P3 — Documentation index gives the Android plan the wrong phase range

**Confidence:** high.  
**Evidence:** [`docs/README.md`](README.md#L44) labels the plan “A1–A14” while linking to a file named `2026-12-15-llir-android-framework-a1-a10.md`.

**Impact:** readers can mistake planned scope and completion status.

**Recommended action:** correct the index title and keep phase labels generated or checked against the plan heading.

**Status:** corrected the index title to A1–A10 while preparing this review.

### P3 — Unknown identifiers are inferred as integers

**Confidence:** medium; intended language semantics need confirmation.  
**Evidence:** [`typecheck.rs`](../crates/llirc/src/codegen/typecheck.rs#L25) returns `Int` when an identifier is absent from the current scope. Related assignment lowering has similar fallback behavior. This may allow misspelled or undeclared names to compile and become implicit integer storage.

**Impact:** errors can be hidden as default-valued variables, which is fragile for agent-generated code and weakens diagnostics.

**Recommended action:** document whether implicit integer declaration is intentional. If it is not, turn unknown identifiers into a source-located type error and add negative tests for misspelled reads, assignments, function parameters, and nested scopes. If it is intentional, make declaration explicit in syntax or diagnostics before treating the language as strict.

### P3 — LSP import navigation and completion are narrower than compiler imports

**Confidence:** high by source inspection; behavior coverage is limited.  
**Evidence:** diagnostics resolve imported source through the parser, while symbol collection and definition extraction parse the current document. See [`lsp.rs`](../crates/llirc/src/lsp.rs#L371) and [`lsp.rs`](../crates/llirc/src/lsp.rs#L438).

**Impact:** imported definitions can compile while completion, definition navigation, or symbols in the editor fail to show them. Full-document reparsing on changes also makes editor work scale with the entire document.

**Recommended action:** add multi-file LSP tests for imported symbols, nested imports, aliases if supported, and file changes. Then add per-document parse caching or incremental parsing only after profiling larger real projects.

### P3 — Windows CI uses a moving C toolchain release

**Confidence:** high.  
**Evidence:** [the Windows workflow](../.github/workflows/ci.yml#L34) downloads the latest llvm-mingw release at job time.

**Impact:** the same commit can build against different C compiler/linker releases. This weakens reproducibility and can make test failures difficult to bisect.

**Recommended action:** pin an llvm-mingw version and verify its archive checksum. Upgrade it in a separate reviewed change. Record compiler versions in benchmark artifacts.

## Architecture overview

LLIR has two Rust crates. `llir-syntax` owns lexing, parsing, the AST, source spans, formatting, and `.llh` conversion. `llirc` owns type/signature analysis, lowering, C emission, CLI orchestration, manifests, LSP, runtime source packaging, and tests. Generated programs either link thin output against the cached runtime archive or embed the runtime in standalone C. The C sources under `crates/llirc/src/rt/` are authoritative and are packaged through a runtime source manifest.

The repository structure is substantially more modular than the original compiler/runtime layout, but major concentration points remain in [`codegen.rs`](../crates/llirc/src/codegen.rs), [`rt_core.c`](../crates/llirc/src/rt/rt_core.c), and [`rt_net_sql.c`](../crates/llirc/src/rt/rt_net_sql.c). The architecture document already identifies these seams. Continue splitting only when a boundary has an explicit shared header, ownership contract, and focused tests. A superficial file split alone will not reduce compile time or runtime cost.

## Strengths worth preserving

- The parser enforces source, token, nesting, and import budgets, with tests for cumulative import limits and malformed input.
- The runtime has separate thin and standalone build forms with automated declaration/source-manifest parity tests.
- Filesystem root containment and response budgets have dedicated security tests.
- Capability checks, structured diagnostics, formatting, test discovery, manifests, and an early LSP make the compiler usable by scripts and agents.
- The performance roadmap records workload-specific measurements and limitations rather than claiming a universal Rust advantage.
- The Android ABI contract explicitly covers ownership and thread cleanup and states that it is not a sandbox.

## Product and ecosystem gaps

| Area | Current evidence | Expandable next step |
|---|---|---|
| Safe and predictable language semantics | C runtime ownership and type inference; implicit integer fallback needs a decision | Publish a stable language/ownership spec, reject ambiguous names, test effects and errors |
| Compiler diagnostics and editor use | Structured diagnostics and early LSP | Cross-file navigation/completion, document caching, protocol conformance tests |
| Package/dependency ecosystem | Manifest and lockfile exist; registry is deferred | Define package identity, source integrity, versioning, license and native dependency metadata before a registry |
| Runtime profiles | Multiple runtime modules and Android profile selection exist | Generate dependency-closed CLI/server/desktop/Android closures and test symbol completeness and binary size |
| Web backend | HTTP runtime and starter framework are implemented | Close real TLS/proxy deployment evidence and production session/form/security contracts |
| Browser automation | No maintained browser automation layer identified in inventory | Integrate a maintained protocol/runtime through a narrow adapter instead of implementing a browser engine |
| Desktop | Win32 and SDL3 foundation; platform dependency caveats documented | Declare per-platform support, test packaging/dependencies on clean machines, add Linux native UI evidence |
| Android | Experimental ABI/build path with host-side adapter models and one API 36 device smoke app | Wire audio, permissions, NSD, services, and UI through the template host; test real APIs on devices and update support matrix |
| WASI | No production backend | Prototype a separate, capability-scoped target with filesystem preopens and explicit unsupported operations |
| Performance | Named parser, JSON, HTTP, and matrix workloads | Publish paired raw runs, distributions, CPU/RSS, sizes, exact toolchains, and equivalent correctness checks |

## Recommended sequence

1. Fix the worker self-wait defect and land a regression test before more concurrency features.
2. Define socket I/O error semantics and add deterministic short-write/interruption tests.
3. Decide the ABI shutdown contract and enforce it in generated headers and tests.
4. Reconcile the capability inventory, Android status, and LLIR agent skill against current CLI and test evidence.
5. Add a cross-platform release matrix that distinguishes compile, integration-test, package, device-test, and supported status.
6. Establish dependency-closed runtime profiles and measure binary/package size before adding more adapters.
7. Grow platform targets and libraries behind explicit capability, ownership, licensing, and support contracts.
8. Continue optimization only against named workloads with correctness checks and paired measurements. Avoid accepting regressions based on one best run.

## Research and limitations

See [LLIR platform, safety, and performance research](research/llir_platform_safety_research_2026-12-16.md) for primary-source references on C safety practices, Android ABI and local-network permissions, WASI, benchmark methods, and external library integration.

This is a prioritized engineering review, not a complete line-by-line audit or security certification. Sanitizer coverage and passing tests reduce risk but do not prove correctness. External service credentials, production deployments, and the Oracle services were not inspected or changed. The only new performance measurement in this continuation is the scoped UI bridge benchmark described above. No broad LLIR-vs-Rust/Go/Java comparison was run.
