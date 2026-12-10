# LLIR Universal Language Delivery Plan

> **For agentic workers:** Use this plan as the program index. Before implementation of a milestone, create or update a focused sub-plan for that subsystem and use test-driven development. Track progress in the LLIR delivery ledger. Do not commit, push, tag, publish, or deploy without the user's explicit authorization.

**Goal:** Evolve the current LLIR `1.0.0` compiler/runtime into one concise, agent-friendly, high-performance language for CLI tools, APIs, web applications, rendering, desktop, and Android, with each capability backed by tests and measured platform support.

**Architecture:** Keep the existing language semantics and C11 runtime working while adding measurable compiler phases, a typed internal representation, explicit module/ownership/package contracts, and optional adapters for larger platform libraries. Deliver vertical slices in dependency order; do not build every framework into the compiler or replace the backend without comparative evidence.

**Tech Stack:** Rust compiler (`llir-syntax`, `llirc`), emitted C11 runtime, platform C toolchains (Clang/GCC/MSVC as supported), Cargo tests, ASan/UBSan/LSan, Windows/Linux CI, browser/Android toolchains only in their later platform milestones.

**Spec:** [LLIR Vision](../../LLIR_VISION.md), [Product Roadmap and Timeline](../../LLIR_PRODUCT_ROADMAP.md), [Technical Guide](../../LLIR_TECHNICAL_GUIDE.md), and [Universal-Language Research](../../performance/llir-universal-language-research-2026-12-08.md).

## Global Constraints

- First performance/application gates are CLI tools and HTTP APIs; both solo agent-assisted developers and production teams are target users.
- Short LLM-authored source is an authoring metric; compiler work and generated-program CPU/RAM are separate measurements.
- Preserve the C runtime source-of-truth contract: `crates/llirc/src/rt/*.c` plus `rt_prelude.h`; keep `runtime_fwd.h` declarations synchronized.
- Never inspect an arbitrary pointer's allocation header without first checking `llir_req_arena_owns` or `llir_scratch_owns` as appropriate.
- Every C change must compile with `-std=c11 -Wall -Wextra -Werror` and receive relevant sanitizer coverage on Windows and Linux.
- Keep `--fs-root`, capability checks, queue/body/response bounds, ownership, request ordering, and cancellation invariants intact.
- Reuse libraries through narrow, optional adapters; record license, ABI, target, binary-size, allocator, and update costs before adoption.
- Do not claim general Rust superiority. Compare equivalent, named workloads with raw results, CPU, latency, RSS, startup, and binary size.
- Preserve the current uncommitted workspace edits. Do not reset, clean, commit, push, release, or deploy as part of this plan.
- Run Windows workspace tests and Linux parity (`ssh dzai ...` or the configured WSL equivalent) after source changes; C changes also require strict C/sanitizer checks.

## Review Focus

1. **LLM tokens confused with compiler/runtime cost:** keep three separate measurements in reports and avoid using prompt-token count to justify runtime optimization.
2. **Memory lifetime across arenas, async work, or FFI:** tests must cover reset/escape, cancellation, callback, and allocation-failure paths.
3. **Concurrency and HTTP ordering:** mixed fast/slow routes, pipelined response order, queue saturation, timeout, and bounded memory must remain correct.
4. **Cross-platform API mismatch:** tests must exercise Windows/Linux behavior independently; Android or desktop support is incomplete until a build, package, launch, and lifecycle workflow passes.
5. **Dependency cost and security:** pinned versions, license/transitive inventory, native ABI, unsupported-feature errors, supply-chain metadata, and update response must be reviewed.

---

## Program status

- [x] Product vision and staged roadmap documented.
- [x] Primary-source ecosystem research collected.
- [x] Current implementation and tooling gaps inventoried in [Capability Inventory](../../LLIR_CAPABILITY_INVENTORY.md).
- [x] Verify the current uncommitted baseline on Windows and Linux before changing compiler/runtime behavior.
- [ ] Execute the staged workstreams below; milestone completion requires its test and evidence gates.

## Calendar and sequencing

Use the milestone windows in the [product roadmap](../../LLIR_PRODUCT_ROADMAP.md): M0 Jan–Feb 2027; M1 Mar–May; M2 Jun–Sep; M3 Oct 2027–Feb 2028; M4 Mar–Aug 2028; M5 Sep 2028–Mar 2029; M6 Apr–Dec 2029. These are planning windows, not promises. For a part-time solo maintainer, re-estimate to 2–3× duration and defer UI/mobile work until core gates pass. Dependencies, not calendar dates, decide when work starts.

## Workstream 0 — Establish and protect the baseline

**Purpose:** Know exactly which inherited working-tree changes compile and pass before stacking new work on top.

**Files:** no source files; evidence recorded in this plan's progress ledger and, when stable, a dated baseline report under `docs/performance/`.

- [ ] Record `git status --short`, HEAD, toolchain versions, OS, and whether the Linux run uses WSL or `dzai`; preserve all existing edits.
- [x] Run `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets --locked -- -D warnings`.
- [x] Run Windows `cargo test --workspace --locked --quiet -- --test-threads=4` and record each test count/failure.
- [x] Run Linux `cargo test --workspace --locked --quiet -- --test-threads=4` through WSL or `ssh dzai`; record platform-specific skips.
- [ ] For changed C runtime files, run strict C11 compilation and ASan/UBSan-backed C integration tests on Windows and Linux.
- [ ] Reproduce the parser A/B benchmark and record current raw results; do not call it a speedup unless it repeats on both platforms.

**Gate:** A known-good, reproducible baseline exists. Any failure is diagnosed and fixed before new features are layered on.

## Workstream 1 — Freeze the language/product contracts (M0)

**Deliverable:** A small set of decision records and runnable examples for syntax, modules, type/error semantics, ownership, effects/capabilities, packages, and FFI.

- [x] Audit current language/runtime features as implemented, partial, unsafe, or absent; cite exact source/test paths in [Capability Inventory](../../LLIR_CAPABILITY_INVENTORY.md).
- [ ] Define the initial agent-task suite: CLI args/files, structured data, error handling, HTTP endpoint, validation, compiler-error repair, and dependency update.
- [x] Define matched CLI and HTTP benchmarks against Rust, Go, Node, and Python; pin equivalent behavior and resource constraints (`benchmarks/cli_http/*`, `scripts/benchmark_cli_http.py`, `docs/performance/cli-http-benchmark-2026-12-08.md`).
- [ ] Compare candidate memory models (static ownership/lifetimes, region/arena inference, managed references) with small prototypes and test ownership across requests, async calls, and FFI.
- [ ] Record C11-backend baseline and a narrowly scoped alternative-backend prototype only if it can be compared without destabilizing current output.

**Tests/evidence:** decision records include examples that compile or explicit expected diagnostics; ownership prototypes include use-after-free/escape, cancellation, and allocation-failure cases; benchmark harnesses record source and binary artifacts.

**Gate:** Product, safety, compatibility, and performance metrics are agreed before new syntax or backend work expands.

## Workstream 2 — Agent-ready compiler foundation (M1)

**Deliverable:** Fast, predictable compile/check/test/format/editor loop that agents can use without guessing.

- [x] Add opt-in JSON timing for import/read, lex, parse, codegen setup, function type inference, symbol/worker analysis, C lowering/emission, runtime-cache preparation, combined native compile/link, source/token/generated-C counts, and peak RSS; see [Compiler Timing Output](../../performance/compiler-timings.md).
- [ ] Refine timings to separate type/effect analysis, lowering, cache hit/miss, native compilation, and linking; report partial measurements on failed builds and watch rebuilds.
- [x] Add a deterministic small/medium/large/imported-source `check` corpus and save raw Windows/WSL2 frontend measurements. The initial three-run sample is exploratory only; native compile/link and native Linux measurements remain open.
- [ ] Report source bytes, compiler token count, AST nodes, generated bytes, cache result, and peak RSS separately from LLM-token counts.
- [x] Add stable diagnostic codes and structured output with file/span, expected/found information, and fix data where unambiguous (`--diagnostics=json` with `E_SYNTAX`, `E_TYPE`, `E_CAPABILITY`, `E_IO`, `E_UNBOUND`, `E_ARITY`, `E_NATIVE`, `E_CODEGEN`, `E_CLI`).
- [x] Add or stabilize canonical formatter, check-only mode, test selection, project build command, and LSP essentials: diagnostics, completion, symbols, go-to-definition, and formatting (`llirc fmt`, `llirc check`, `llirc test`, `llirc build`, `llirc lsp`).
- [ ] Add project manifest/lockfile only after module and native-dependency contracts are settled.
- [ ] Optimize lexer/parser allocation only against the corpus, retaining exact spans, imports, error behavior, and bounded input semantics.

**Tests:** syntax/parser unit/property/fuzz tests; import and span regression tests; snapshot tests for structured diagnostics; formatter idempotence; language-server protocol fixtures; CLI end-to-end clean-checkout build/test; phase metric completeness and JSON validity.

**Gate:** A new agent task can compile, locate and repair errors, format, run a focused test, and reproduce its dependency graph with no manual compiler knowledge.

## Workstream 3 — Safe, performant CLI language (M2)

**Deliverable:** Common scripts can be written in LLIR with reliable errors, arguments/environment/files/processes, collections, and tests.

- [ ] Specify and implement `Result`/error propagation, collections, module visibility, generic/static specialization, and concurrency semantics in focused sub-plans.
- [ ] Encode ownership/lifetime rules in semantic analysis and generated wrappers; retain an explicit unsafe/native escape hatch.
- [ ] Add standard modules for arguments, environment, paths, files, process execution, time, randomness, serialization, and logging with portable error behavior.
- [ ] Add optional-feature/dependency manifest and lockfile with checksums and target requirements.
- [ ] Build the agent task harness with pinned models/tool versions and repeatable scoring for correctness, tests, security, repair turns, token use, and wall time.

**Tests:** Windows/Linux API conformance; parser/compiler fuzzing; sanitizers; property/differential execution; allocation failure; adversarial paths; process timeout/cancellation; generated examples compiled and run; 30+ pinned agent tasks; baseline and candidate reports.

**Gate:** CLI fixtures meet declared correctness/security requirements and publish measured compile/runtime/RSS/binary costs. Performance targets are selected before the final comparison run.

## Workstream 4 — Runtime/network and web framework (M3)

**Deliverable:** A production-oriented HTTP API standard module and optional web framework, without growing the default compiler/runtime unnecessarily.

- [ ] Stabilize request/response ownership, cancellation, error mapping, TLS/configuration, backpressure, and request-size limits.
- [ ] Implement optional package-level routing, validation, middleware, HTML escaping/templates, forms, cookies/sessions, static assets, test client, and secure defaults (including CSRF where applicable).
- [ ] Reuse mature protocol/serialization libraries only behind measured adapters with reviewed licenses and allocator ownership.
- [ ] Benchmark keep-alive and fresh connections, mixed fast/slow traffic, pipelining/order, large bodies/responses, SQLite, TLS, and saturation at one/two CPU quotas.
- [ ] Audit SSRF, path containment, header parsing, auth/session defaults, request smuggling, denial-of-service bounds, and secrets handling.

**Tests:** Windows/Linux full workspace suites; strict C11 + ASan/UBSan/LSan; fuzz HTTP framing/headers/URL and framework parsers; response-order and timeout tests; max-limit and over-limit tests; security regression suite; 5+ interleaved benchmark runs with raw samples and RSS/CPU/latency.

**Gate:** No correctness/security regression; bounded memory at overload; documented behavior and repeatable workload results. Do not claim Rust speed generally.

## Workstream 5 — Desktop app path (M4)

**Deliverable:** A small LLIR desktop application can build, debug, package, sign, launch, update, and communicate with native LLIR logic.

- [ ] Compare one system-webview host with one native-widget path using the same sample, selecting one supported first path before implementation.
- [ ] Define IPC command schema, capability allowlist, origin/isolation policy, permission model, and crash/error boundary.
- [ ] Add project templates, target-specific build checks, packaging/update/signing instructions, and developer preflight.

**Tests:** clean Windows/Linux builds and installs; lifecycle, reload, offline, IPC validation, origin spoofing, permission denial, crash, and update tests; idle/active CPU/RSS, startup, install size, and binary/package comparison.

**Gate:** A documented sample app is reproducibly packaged and launched on both target OSes with its security model reviewed.

## Workstream 6 — Android path (M5)

**Deliverable:** LLIR native logic can be cross-compiled and shipped inside a maintainable Android application workflow.

- [ ] Add NDK/Clang and Gradle integration, ABI selection, minimum API policy, JNI wrapper, and lifecycle-aware cancellation.
- [ ] Define UI strategy and platform module contract; do not equate compiling a `.so` with an Android app platform.
- [ ] Add SDK/NDK preflight, reproducible builds, packaging, signing, permissions, asset/storage integration, and crash-symbol flow.

**Tests:** build/install/run on emulator and at least one physical device; supported API/ABI matrix; pause/resume/process-death/network loss/permission denial tests; leak and native sanitizer coverage where available; APK size/startup/CPU/RSS measurements.

**Gate:** A clean-checkout sample app is packaged, signed, installed, exercised, and debugged through documented steps.

## Workstream 7 — Rendering and ecosystem maturity (M6)

**Deliverable:** An optional rendering package and a maintainable ecosystem without turning every application into a large runtime bundle.

- [ ] Decide the first rendering use case (2D app UI, 3D/game rendering, or embedded visualization) before selecting a backend.
- [ ] Compare established rendering/window/UI libraries for platform reach, license, binary/RSS cost, C/Rust/C++ ABI, and support lifecycle.
- [ ] Add a stable adapter contract for windows, input, rendering resources, frame scheduling, device loss, and accessibility/UI integration where applicable.
- [ ] Establish package compatibility policy, SBOM/license metadata, vulnerability intake/update response, reproducible build provenance, and deprecation process.

**Tests:** same sample across supported Windows/Linux/Android targets; backend conformance; resource/device-loss tests; frame-time and memory baselines; dependency/license/SBOM checks; fuzzed asset/input parsers; compatibility tests across supported package versions.

**Gate:** The feature has at least one maintained backend, published target/support matrix, reproducible sample, and measured footprint. Do not promise identical output/performance across GPUs.

## Every feature's test ladder

1. Unit tests for semantics and boundary conditions.
2. Property/fuzz tests for parsers, encoders, path handling, and untrusted input.
3. Compiler/runtime integration tests that compile and run generated programs.
4. Strict C11 warning and sanitizer checks for C changes.
5. Windows and Linux workspace tests; platform features additionally run on their native CI/runtime.
6. Security review and failure injection for ownership, permissions, cancellation, and allocation failure.
7. Benchmarks with equivalent behavior, pinned toolchains, controlled CPU, raw samples, and all relevant memory/latency/size metrics.
8. Clean-checkout user workflow test before marking a platform/package milestone complete.

## Execution rules

- Start with Workstream 0. Never discard the existing working tree to make a baseline pass.
- Before each implementation task, write a focused spec/plan, define a failing regression test, then implement the smallest passing change.
- Keep one measurable feature or experiment per change set; do not bundle performance claims with unrelated refactors.
- Update this plan's checkbox and the progress ledger immediately after each verified task. Record failed commands, platform gaps, and rulings.
- Re-read the relevant vision, current implementation, security invariants, and tests before changing C/runtime ownership code.
- Do not move past a gate with a failing test or unmeasured claim. Narrow scope or fix the issue first.
- Do not commit, push, tag, publish, deploy, or release without explicit user authorization.

## Current execution ledger

### Task 0 — Baseline verification

- [ ] Capture current revision and complete working-tree status; preserve all existing changes.
- [ ] Run Windows formatting, strict Clippy, and full workspace tests.
- [ ] Run Linux full workspace tests through available WSL or SSH host.
- [ ] Record exact pass/fail/skip counts and decide whether baseline is stable enough to start Workstream 1.

**State:** complete — Windows formatting, strict Clippy, and workspace tests passed; WSL workspace tests passed. The source tree remains uncommitted and unchanged by this baseline task.

### Task 1 — Implement `llirc check`

- [x] Add failing CLI tests for success/no executable, semantic error, disabled capability, and help output.
- [x] Implement check-only LLIR validation without C compilation/linking.
- [x] Verify focused CLI tests and full Windows/Linux workspace suites.

**Ruling:** Pull the isolated `check` command ahead of unresolved M0 memory/package decisions — it reuses current compiler validation and does not constrain those designs. Its focused plan is [`2026-12-08-llirc-check-command.md`](2026-12-08-llirc-check-command.md).
**State:** complete — focused red/green tests passed; full Windows/WSL suites passed; strict formatting/Clippy passed.

### Task 2 — Reject unknown CLI options

- [x] Add a failing `llirc check ... --llir-unknown-option` regression test.
- [x] Change the CLI to return an error for unsupported options.
- [x] Run focused CLI tests, formatting, strict Clippy, and full Windows/Linux workspace tests.

**Ruling:** Rejecting unknown options is the next small agent-usability task — the current warning-and-continue behavior can make a typo look like a successful configured build. Focused plan: [`2026-12-08-cli-unknown-options.md`](2026-12-08-cli-unknown-options.md).
**State:** complete — test failed before the fix, then passed; Windows/WSL suites and lint checks passed.

### Next task — Compiler timing refinement and workload corpus

- [x] Define the first schema and output channel in [Compiler Timing Output](../../performance/compiler-timings.md).
- [x] Add opt-in `--timings=json` for check, C emission, and native compile/run-build. Verify the default stdout remains unchanged.
- [x] Measure imported source bytes/tokens, import/read, lex, parse, analysis, C lowering/emission, runtime-cache preparation, combined native compile/link, generated C bytes, and peak RSS.
- [x] Add focused CLI and parser tests for the schema, native compiler timings, and cumulative import metrics.
- [x] Add `scripts/benchmark_compiler.py`; run three measured Windows release and WSL2 release iterations after one warmup, and save raw JSON plus a caveated summary.
- [x] Split setup, type inference, symbol analysis, and C lowering/emission at current codegen boundaries.
- [ ] Split native compile/link subphases; add failure and watch-mode records.
- [ ] Expand to matched native compile/link workloads, more repetitions, controlled resources, and a native Linux checkout before setting performance thresholds.

**State:** first instrumentation and reproducible front-end corpus complete; phase refinement and controlled full-pipeline baselines remain.
