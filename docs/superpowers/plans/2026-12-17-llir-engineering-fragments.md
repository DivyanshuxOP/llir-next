# LLIR Engineering Plan — Ordered Fragments

> **For agentic workers:** Use `superpowers:executing-plans` or `superpowers:subagent-driven-development` to implement this plan fragment by fragment. Each fragment has an independent review and verification gate. Do not begin a dependent fragment until its prerequisite gate passes.

**Goal:** Mature LLIR’s compiler, runtime, measurement system, and Android framework through small verifiable changes, while keeping Windows and Linux reliable and Android explicitly experimental until its public APIs work on devices.

**Architecture:** Keep the LLIR language and C11 runtime as the stable core. Treat web, desktop, Android, and other integrations as optional modules or target adapters with explicit capability, ownership, and compatibility contracts. Measure each compiler/runtime change against named workloads and preserve the existing source-of-truth and standalone-C build paths.

**Tech Stack:** Rust workspace (`llir-syntax`, `llirc`), generated C11 runtime, Clang/GCC, Windows and Linux/WSL, Android NDK/Gradle/JNI, existing Rust and Python benchmark/test harnesses.

**Source documents:** [Performance and maturity roadmap](../../LLIR_PERFORMANCE_MATURITY_ROADMAP.md), [capability inventory](../../LLIR_CAPABILITY_INVENTORY.md), [Android phase status](../../M8_ANDROID_PHASE.md), [Android ABI v1 contract](../../ANDROID_MODULE_ABI.md), [Android runtime profile](../../ANDROID_RUNTIME_PROFILE.md), [Android audio contract](../../ANDROID_AUDIO_CONTRACT.md), and [Android A1–A14 plan](2026-12-15-llir-android-framework-a1-a10.md).

## Product objective

Build a compact, agent-friendly systems language that has predictable CPU, memory, binary size, and build costs, with clear errors and control flow. LLIR should let users build scripts, native services, websites, desktop programs, and eventually Android programs through a shared language and optional libraries. The near-term objective is trustworthy compiler/runtime behavior and a real reusable Android framework boundary. A general claim that LLIR is faster than Rust is not a plan objective. Performance claims must name the workload and be supported by repeatable comparable measurements.

## Explicit scope boundary

- This plan changes LLIR itself: the compiler, runtime, standard modules, Android target adapter, CLI, tests, docs, and build/release workflows.
- Android templates are framework test hosts. Do not implement a downstream product or app-specific workflow in the LLIR repository.
- Do not implement a walkie-talkie product, a bot, Oracle service configuration, or product UI as part of this plan. A separate consumer project may validate a documented LLIR API.
- Do not weaken type checks, filesystem containment, memory bounds, capability checks, C warnings, or sanitizer gates to improve a benchmark.
- Do not add a dependency until profiling or maintenance evidence shows it removes real work. Record its license, supported targets, binary impact, and fallback behavior.
- No release, tag, commit, push, deployment, or secret change is authorized by this plan.

## Global engineering constraints

1. `crates/llirc/src/rt/*.c` plus `rt_prelude.h` remain the C11 runtime source of truth. Keep `runtime_fwd.h` declarations synchronized.
2. Before reading an allocation header, establish ownership with `llir_req_arena_owns` or `llir_scratch_owns` as appropriate.
3. Every changed C module must compile with `-std=c11 -Wall -Wextra -Werror`. Run ASan and UBSan harnesses for changed memory-sensitive code where supported.
4. Compiler or runtime changes require `cargo fmt --all -- --check`, strict Clippy, and `cargo test --workspace` on Windows and Linux/WSL.
5. Android changes add NDK/Gradle and physical-device verification. A host-model test does not count as an Android platform integration test.
6. Record benchmark fixture, source revision, toolchain, machine/CPU quota, flags, sample count, warmup, raw samples, spread, successful operations, errors, latency, and peak memory.
7. Keep compatibility and ownership rules documented before adding syntax or public ABI surface.

## Review focus

- Fragmented, escaped, malformed, and near-limit source must retain deterministic diagnostics and bounded resource use.
- Runtime optimizations must preserve request/response order, queue bounds, cancellation, and arena escape behavior under mixed and pipelined traffic.
- ABI callers may supply empty, malformed, oversized, stale, or concurrently accessed values. The runtime must reject them without leaking or exposing invalid pointers.
- Android permission denial/revocation, activity recreation, route changes, Wi-Fi changes, and shutdown during active work must return defined errors and release resources.
- Performance improvements must not hide higher error rates, worse tail latency, larger retained memory, or an unbounded queue.

## Fragment map

| Fragment | Objective | Depends on | Exit decision |
|---|---|---|---|
| F0. Baseline and scope lock | Establish exact verified tree and project contracts | None | Accept current baseline or file concrete defects |
| F1. Measurement infrastructure | Measure compiler phases, memory, and runtime workloads reproducibly | F0 | Trustworthy baseline exists |
| F2. Compiler/parser efficiency | Reduce measured compiler CPU and peak memory | F1 | Retain only behavior-preserving wins |
| F3. Runtime efficiency and limits | Optimize named runtime workloads without weakening safeguards | F1 | Retain only repeatable workload-specific wins |
| F4. Runtime boundaries and dependencies | Make runtime maintainable and optional dependencies intentional | F0, F1 | Source/build parity preserved |
| F5. Android ABI v2 design | Specify safe bytes, handles, lifecycle, and compatibility | F0 | ABI design review passes before implementation |
| F6. Android lifecycle, network, and audio APIs | Expose reusable capability-gated platform APIs | F5 | Contract + device evidence pass per API |
| F7. Android UI and system-service APIs | Add reusable host adapters and service modules | F5, F6 lifecycle events | Each API has device-tested contract |
| F8. Android support and packaging gate | Decide whether Android remains experimental or becomes supported | F0–F7 | Explicit go/no-go based on repeatable evidence |
| F9. Developer workflow and ecosystem | Improve agent/human usability and modular library path | F0–F4; Android CLI builds on F5 | User-facing workflows documented and tested |

## F0 — Verify baseline and lock project boundaries

**Objective**

Know exactly which tree is being changed, ensure it passes current gates, and prevent app-specific work from being mistaken for compiler/framework work.

**Work**

- Record the checked-out revision and working-tree changes before editing. Preserve existing user changes.
- Run `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` on Windows, and the equivalent workspace tests on Linux/WSL.
- Run Android-focused suites (`android_abi_tests`, `android_bridge_tests`, `android_net_tests`, `android_audio_tests`, and `android_framework_tests`) and a clean `templates/android` Gradle build.
- Run `git diff --check`. Do not commit, push, publish, deploy, or modify downstream app source.
- Compare test evidence and stated status in `M8_ANDROID_PHASE.md`, `LLIR_CAPABILITY_INVENTORY.md`, `ANDROID_MODULE_ABI.md`, and the A1–A14 plan.

**Deliverables**

- A dated baseline note with exact commands, toolchain/platform, results, and skipped tests.
- A short list of reproducible failures, if any. Do not turn a passing targeted suite into a full-workspace claim.

**Acceptance gate**

- Full Windows and Linux workspace suites pass on the same source tree, or each failure is isolated and assigned before feature work proceeds.
- Android targeted tests and clean template build pass, with host tests and device tests labeled separately.
- No downstream application code is added to LLIR.

## F1 — Build trustworthy measurement infrastructure

**Objective**

Make compile time, parser work, runtime throughput, tail latency, and resource usage visible independently, so optimizations target measured costs.

**Compiler measurements**

- Use `--timings=json` or extend it to report file/import loading, lexing, AST/span construction, type inference/validation, lowering/C emission, runtime cache/hash/build, and native compile/link.
- Report source bytes, cumulative import bytes, token count, AST nodes, emitted C bytes, cache hit/miss, wall time, and peak RSS where available.
- Add fixtures around 1 KiB, 100 KiB, 1 MiB, and the current source limit. Include real programs, string-heavy input, imports, generated short forms, and near-limit failures.
- Measure parse-only, span-aware parse, import parse, warm cache, and cold cache separately.

**Runtime measurements**

- Extend benchmark scripts to report successful operations, errors/timeouts, CPU time, p50/p95/p99, peak RSS/PSS, worker count, queue depth/wait, scanned bytes, copies, and configured limits.
- Include keep-alive, fresh connections, mixed fast/slow routes, pipelining, large bodies/responses, SQLite, TLS, and saturation.
- Use fixed offered-rate tests for queueing behavior as well as closed-loop saturation tests. Keep profiling/instrumentation runs separate from scored runs.
- Compare against equivalent optimized Rust, Go, Node, or Python fixtures only when available and label missing implementations clearly.

**Files likely involved**

- `crates/llirc/src/cli_tools.rs` and compiler timing implementation.
- `crates/llir-syntax/benches/` and `scripts/benchmark_*.py`.
- `docs/performance/` and `docs/LLIR_PERFORMANCE_MATURITY_ROADMAP.md`.

**Verification and acceptance**

- Harnesses run from a clean checkout and record exact tool versions and raw samples.
- At least five alternating warm samples per candidate after warmup for runtime comparisons. Report medians and spread.
- A measurement regression test confirms machine-readable output fields are stable and deterministic apart from timing values.
- Baseline results are descriptive. Do not claim a win until F2 or F3 candidate comparisons pass.

## F2 — Reduce compiler and parser CPU/RAM based on profiles

**Objective**

Reduce avoidable token, AST, span, and import overhead while preserving language behavior, source locations, limits, and error quality.

**Work sequence**

1. Profile allocations and peak RSS in F1 fixtures to identify the largest contributors.
2. Prototype compact source-span tokens. Allocate decoded text only for symbols/strings that need owned storage in the AST.
3. Compare owned-token movement, span references, and current representation on string-heavy, identifier-heavy, import, and ordinary source.
4. Measure whether default parsing needs the span tree. Keep spans available for diagnostics and tools, but avoid duplicate structures on paths that do not use them if API compatibility allows.
5. Profile AST and inference allocation before considering an arena. Include arena retention and cleanup cost in the measurement.
6. Add deterministic cancellation/resource budgets only when the public diagnostic and behavior contract is clear.

**Required tests**

- Escaped strings, UTF-8, comments, malformed escapes, identifiers, deeply nested expressions, duplicate/diamond imports, import cycles, and cumulative source/token limits.
- Compare AST shape, type results, emitted C, diagnostics, line/column spans, and `.llir`/`.llh` behavior before and after.
- Run parser fuzz targets and regression corpus.

**Acceptance gate**

- No semantic, import, diagnostic, formatter, or source-span regression.
- Peak memory and parse throughput are reported on Windows and Linux. Retain a change only if the intended resource improvement repeats and small-file performance remains acceptable.
- Update the roadmap with measured results, including neutral or negative results.

## F3 — Optimize runtime CPU/RAM and network behavior

**Objective**

Improve CPU per successful operation, peak memory, or tail latency on named workloads without cutting features, weakening bounds, or changing observable semantics.

**Work sequence**

1. Choose one profiled bottleneck and one primary acceptance metric per experiment.
2. For HTTP, measure parsing passes, header scan work, queue transitions, queue wait, copies, pipeline depth, worker fallback, and response capture.
3. Prototype an incremental header-scan cursor and a validated immutable request envelope only if profiling shows repeat scanning/parsing is material.
4. Benchmark worker counts under the same CPU quota. Do not increase workers as a blanket fix.
5. For allocators/arenas, verify escape analysis, promotion, ownership, error paths, and RSS plateau after queue drain.
6. Run memory plateau tests for max body/response, pipeline saturation, cancellation, long-lived keep-alive, SQLite statement reuse, and WebSocket queues.
7. Treat allocator replacement, LTO/PGO, and new event-loop backends as isolated experiments with executable size and cold build measurements.

**Required invariants**

- HTTP response order remains correct for pipelined slow/fast/slow traffic.
- Request, response, worker, queue, WebSocket, SQLite, and per-connection memory remain bounded.
- Worker fallback, cancellation, timeouts, capability behavior, and request arena cleanup remain correct.
- All runtime C changes pass strict C11 warnings and relevant ASan/UBSan suites.

**Acceptance gate**

- Every candidate has identical correctness/checksum or protocol behavior against baseline.
- Gains repeat across paired runs. Report CPU, memory, p95/p99, errors, and binary size together.
- A result is scoped to its workload. Revert or mark inconclusive if it does not repeat or creates a material regression.

## F4 — Improve runtime module boundaries and dependency discipline

**Objective**

Make runtime changes easier to review and maintain without changing behavior or adding unnecessary dependencies.

**Work**

- Map functions and dependencies in `rt_net_sql.c` and other large modules before splitting.
- Define narrow internal headers for shared declarations. Preserve generated runtime module ordering and standalone C emission.
- Split by responsibility, such as HTTP server/event loop, WebSocket, HTTP client, SQLite, and filesystem, when each boundary is independently testable.
- Use existing OS libraries and current system dependencies first. Evaluate yyjson, libuv, allocator replacements, or lexer libraries only against measured alternatives.
- Track dependency version, license, transitive licenses, supported targets, static/dynamic linkage, fallback, and package/binary impact.

**Acceptance gate**

- Behavior-preserving split passes full Windows/Linux workspace suites, standalone `-c` builds, thin-mode archive builds, strict C checks, and sanitizers.
- Any dependency is optional or justified with evidence and documented compatibility/support limits.

## F5 — Design Android ABI v2 before implementing platform resources

**Objective**

Extend the experimental scalar/string ABI only after specifying how binary data and native resources cross the generated-library/JNI boundary safely.

**Required design decisions**

- ABI versioning and generated symbol/header compatibility. Existing ABI v1 consumers must continue to work or fail with a clear version diagnostic.
- A bounded `Bytes` contract with pointer/length validation, maximum size, input borrow/copy rules, output allocation/release, embedded NUL support, and malformed-span behavior.
- Opaque generation-checked handles with type tags, stale/forged handle rejection, deterministic close, and shutdown behavior. Never expose raw pointers as `Int`.
- Per-call error isolation and ownership. Define whether values may cross calls or threads.
- Module init, repeated init, shutdown, re-init, active-call drain, host-thread cleanup, callback thread attachment, and module unload policy.
- Effect/capability restrictions for Android APIs and source-located compile-time rejection of unsupported signatures/effects.
- Memory bounds and concurrency rules, including allocation failure behavior.

**Files likely involved**

- `docs/ANDROID_MODULE_ABI.md` and ABI decision records.
- `crates/llirc/src/android_abi.rs`, code generation and ABI tests.
- `templates/android` JNI bridge and generated-header tests.

**Required test design before implementation**

- Empty, maximum-size, over-limit, malformed, embedded-NUL, and retained byte buffers.
- Stale, wrong-type, double-close, and forged handles.
- Concurrent calls, callback/shutdown races, repeated init/shutdown, and errors after partial allocation.
- C and JNI callers compile against generated headers on Windows/Linux and Android NDK targets.

**Acceptance gate**

- ABI v2 contract and compatibility matrix reviewed before implementation begins.
- Ownership/release rules can be demonstrated from generated code and tests. No scratch or request-arena pointer escapes.

## F6 — Expose Android lifecycle, local network, and audio as reusable APIs

**Objective**

Turn existing host models and template probes into capability-gated LLIR modules with real Android host adapters and device evidence.

### F6.1 Lifecycle and permissions

- Connect Activity lifecycle and permission callbacks through JNI into the bounded event queue.
- Define typed event/result values exposed by `std/android`.
- Add instrumentation tests for Activity recreation, foreground/background, permission denial, later grant, revocation, stale callback handles, and shutdown.
- Verify denied permissions cause no corresponding platform operation or network traffic.

### F6.2 Local networking and discovery

- Preserve the existing bounded UDP contract and explicit socket-close behavior.
- Implement real `NsdManager` discovery, browse, resolve, cancellation, and callback ownership. Current NSD browse behavior is a validation/test counter, not discovery.
- Add API 36 and API 37+ local-network permission tests, Wi-Fi/hotspot transitions, interface loss, malformed datagrams, timeouts, and two-device packet exchange.
- Add LLIR module APIs only after callback/handle/error semantics are defined.

### F6.3 Audio

- Preserve the existing AAudio adapter’s bounded SPSC capture and playback queues and serialized lifecycle owner.
- Expose open/configure/read/write/stop/close through ABI v2 and a documented `std/android/audio` API.
- Define permission, foreground, callback-thread, frame-size, overflow, underrun, route-change, and shutdown behavior.
- Test permission revocation, route changes, background transitions, stop/restart during active streams, and repeated teardown.
- Measure capture-to-playback latency, dropped frames, CPU, native memory, and battery on at least two physical devices.
- Keep acoustic/network latency claims separate from queue-to-callback metrics.

**Acceptance gate for each API**

- Contract tests plus real device instrumentation tests pass. Host C models alone do not satisfy this gate.
- Native resource counts and memory return to a documented plateau after close, cancellation, permission loss, and process lifecycle changes.
- The API is usable by a separate minimal LLIR consumer without editing generated C or undocumented template internals.

## F7 — Add reusable Android UI and platform-service modules

**Objective**

Provide a small, explicit LLIR-to-Android host bridge without embedding a GUI framework in the compiler or runtime core.

**UI module**

- Define bounded state and event schemas over ABI v2.
- Add reusable Kotlin/Java host adapters for text, buttons, inputs, lists, navigation, loading, and error states.
- Dispatch UI changes on the Android main thread and worker computation off the main thread.
- Preserve state across configuration changes and process recreation.
- Test accessibility labels, focus, back navigation, event ordering, stale events, and frame-time budgets on devices.

**Platform modules**

- Storage: real SAF `ContentResolver` reads/writes, persisted URI grants, revocation, and typed errors.
- Secrets: Android Keystore-backed storage with key lifecycle and failure handling. Do not treat in-memory zeroing as secure storage.
- Notifications: channel creation, posting, API 33+ notification permission requests, and denial results.
- Background work: WorkManager scheduling, cancellation, constraints, process recreation, and lifecycle integration.
- SQLite: use the documented deterministic packaged dependency and verify native library packaging per ABI.

**Acceptance gate**

- Each module has a capability declaration, ownership and error contract, API-level support matrix, host contract tests, and instrumented device tests.
- The template demonstrates the API only. Product-specific UI or business flows remain in separate consumer projects.

## F8 — Make an Android support decision

**Objective**

Decide from evidence whether Android stays experimental or is promoted to a supported target.

**Required evidence**

- Clean-checkout build, install, launch, and test for every declared ABI and target API range.
- Repeatable ABI compatibility, lifecycle, permission, network, audio, UI/service, cleanup, and security tests.
- API 36 and API 37+ behavior documented and tested where applicable. Do not generalize one API 36 arm64 device result.
- Device CI or a maintained repeatable device matrix, plus at least two named physical devices for audio/network performance claims.
- Startup, JNI transition, native allocation, APK/.so size, CPU, memory, and battery measurements with repeats.
- Offline test with WAN disabled, dependency/license inventory, signing guidance, native crash symbolication, known limitations, and rollback guidance.
- A separate consumer project uses only the documented LLIR API and does not rely on source-inclusion hacks or undocumented symbols.

**Go/no-go rule**

- Keep Android experimental if any critical path depends on one device, manual undocumented setup, source inclusion, untested permission transitions, or an unsafe ABI lifetime.
- A successful template build or app smoke test alone is not a support decision.

## F9 — Improve LLIR authoring, CLI, and optional ecosystem

**Objective**

Make LLIR easier for humans and agents to use while keeping errors, types, ownership, and control flow explicit.

**Work**

- Expand stable structured diagnostics and test exact source locations in compiler, LSP, `check`, and import resolution.
- Maintain `.llir` and `.llh` conversion tests for round trips, imports, comments, strings, and semantic equivalence.
- Improve scaffolding, incremental build/watch, `test`, `verify`, package/lock workflows, and actionable capability errors based on agent-authored task studies.
- Build a representative task corpus. Measure completion rate, compile/fix iterations, source size, prompt-token count by named tokenizer, compile time, runtime correctness, and resource cost.
- Keep web helpers and future frontend/backend framework features in optional LLIR source packages. Define routing, validation, sessions, templates, static assets, security defaults, errors, and compatibility before expanding the surface.
- Evaluate external libraries for protocol/format work rather than hand-rolling cryptography, TLS, HTTP framing, or complex formats.

**Acceptance gate**

- Task corpus is reproducible and includes failure/correction behavior, not just source-length examples.
- Token measurements identify tokenizer and corpus. They are reported separately from compiler tokens, CPU, and memory.
- Optional packages do not silently enlarge the minimal executable/runtime closure.

## Cross-fragment release gate

For every accepted compiler/runtime fragment:

- `cargo fmt --all -- --check` passes.
- `cargo clippy --workspace --all-targets -- -D warnings` passes.
- `cargo test --workspace` passes on Windows and Linux/WSL against the exact candidate tree.
- Relevant standalone C and thin-mode builds pass. C changes pass strict warnings and applicable ASan/UBSan tests.
- Security, memory ownership, resource caps, docs, and benchmark evidence are reviewed before marking the fragment complete.
- No result is marked complete solely because code exists. Completion means its acceptance gate has evidence.

## Execution rules

- Implement one fragment at a time. F1 can begin after F0, while F5 ABI design can proceed in parallel with F1 only if the same baseline and scope are agreed.
- Do not combine an optimization experiment, runtime refactor, and public API change into one unreviewable patch.
- Prefer small changes with tests that fail before the fix and pass after it.
- If a benchmark is neutral or loses, record it and keep the simpler implementation unless another documented reason justifies the change.
- Revisit this plan when evidence changes. Keep completed fragments checked and add links to reports rather than silently changing acceptance thresholds.

## First execution slice

Start with F0. Record the exact source revision and worktree state, run the Windows and Linux full workspace suites, run the four Android host suites and clean Gradle build, and publish a baseline note. If F0 passes, implement F1 timing/RSS fixtures before making another broad performance change. In parallel only at the design level, review ABI v2 requirements in F5. Do not start F6 platform bindings until F5 has a reviewed ownership and compatibility contract.
