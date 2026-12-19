# LLIR Codebase Scorecard and Engineering Checklist

**Review date:** 2026-12-18
**Scope:** the checked-out LLIR compiler/runtime, standard library, Android template, web examples, website source, documentation, and benchmark evidence.
**Decision:** this review records current maturity and work priorities. It does not certify a production release or claim general superiority over another language.

**Path to 5/5:** see [LLIR 5/5 Maturity Program](LLIR_5_OF_5_PROGRAM.md) for acceptance gates and sequenced work.

## Rating method

Scores use a 1–5 scale. `1` means a small or fragile prototype, `2` means useful but experimental, `3` means implemented with meaningful tests and important gaps, `4` means mature for the stated scope with repeatable evidence, and `5` means independently validated, broadly supported, and production-proven. Ratings are engineering judgments, not a single composite grade. Confidence describes how much repository evidence supports each rating.

| Area | Score | Confidence | Evidence and current limit |
|---|---:|---|---|
| Compiler and language foundation | 3/5 | Medium | Parser, type/lowering, diagnostics, CLI, LSP, `.llir`/`.llh`, and a large cross-platform test corpus exist. The language specification and compatibility policy still need consolidation. |
| Correctness and regression testing | 4/5 | Medium-high | Windows and WSL workspace suites have passed on recent trees, with C sanitizers and platform E2E coverage. Tests do not prove every unsafe interop, OS, or workload edge case. |
| Runtime memory behavior | 3/5 | Medium | Arenas, scratch reuse, loop reclamation, and allocation-focused tests exist. The new Linux open-loop fixture reports 2,816 KiB peak RSS, close to its bare Rust fixture and below Go, Node, and Python for that workload. Representative JSON, SQLite, TLS, large-response, and one-CPU reports remain open. |
| Runtime performance | 3/5 | Medium | The 10-round Linux open-loop mixed HTTP report adds CPU/request, RSS, and tail-latency evidence. LLIR used less CPU per successful request than Go in that run, while Rust and Go had lower p50/p95/p99. Existing matched Linux keep-alive results also show LLIR behind the custom Rust fixture. These are fixture-specific results. |
| Security and containment | 3/5 | Medium | Capability restrictions, filesystem-root containment, request limits, adversarial tests, and security audits exist. Production deployment configuration and broader independent testing remain open. |
| Web framework | 3/5 | Medium | W1–W5 helpers and starter applications exist with local E2E/security tests. Coverage across deployment, streaming, observability, sessions, and real reverse-proxy/TLS staging is incomplete. |
| Android framework | 2/5 | Medium | ABI v2, Android build template, selected JNI/platform bridges, and a single API 36 physical-device probe exist. The probe's cached APK reported ABI v1, so it is limited integration evidence. Android remains experimental pending two-device, lifecycle, API-version, and repeatable release tests. |
| Standard library and external ecosystem | 3/5 | Medium | Useful modules cover HTTP, SQLite, filesystem, crypto, FFI, concurrency, Discord, UI, and Android. Semver/deprecation and dependency policies plus a pinned native FFI adapter example are documented. Compatibility and maintenance evidence remain incomplete. |
| Documentation and website | 4/5 | Medium | A machine-readable capability manifest, generated docs/skill bundle, and CI checks for status drift and local links are present. Benchmark provenance still needs exact source revisions, and clean-environment install/recovery plus accessibility checks remain open. |
| Separate project/repository boundaries | 3/5 | Medium-low | Repository boundaries and split criteria are documented, and the public-history/hygiene audit is recorded. Components remain together because core release units are coupled. Separate ownership and release workflows are not established. |

## Implemented checklist in the reviewed tree

- [x] C11 runtime modules and thin/standalone runtime assembly share the documented runtime source model.
- [x] Request arenas, scratch allocation, escape promotion, and selected loop reclamation are present and covered by tests.
- [x] Filesystem-root checks and platform-specific containment paths have regression coverage.
- [x] HTTP keep-alive/event-loop/IOCP paths and opt-outs have named benchmark reports.
- [x] Web framework W1–W5 helpers and starter examples are present. Local E2E coverage includes forms, CSRF validation, HTML escaping, SQLite, health routes, and static assets.
- [x] Android ABI v2 preserves the public value layout and supports bounded binary values, opaque handles, lifecycle gating, and handle borrow/release.
- [x] Android Java/JNI template work connects lifecycle and permission callbacks, NSD resolution, and dirty-mask UI changes. Android remains experimental.
- [x] Capability diagnostics include source locations, and an authoring task corpus records token counts and subprocess timings.
- [x] Benchmark reports disclose workload, fixture, sample count, and important limitations rather than asserting one language-wide ranking.
- [x] The website, capability inventory, Android docs, and LLIR skill now describe web and Android maturity more accurately than the prior stale wording.
- [x] Run full Windows and WSL workspace suites after the ABI implementation and test changes.
- [x] Add a CI/docs check for key capability-status drift, generated skill parity, and local website links.
- [x] Add a machine-readable capability manifest and CI status/link consistency checks. The inventory and site rows are checked against manifest markers, though they are not fully generated from it yet.
- [ ] Record exact source revisions alongside every published raw benchmark result. The Linux open-loop raw JSON and report are checked in, but the JSON currently lacks a source revision field.
- [x] Add a deterministic Linux open-loop mixed-load comparison with client and server CPU placement recorded. See the 2026-12-18 report and raw JSON below.
- [ ] Complete real TLS/reverse-proxy staging and production-style configuration exercises for web deployment.
- [ ] Complete Android multi-device audio/discovery, API 37+ permission behavior, lifecycle recovery, and supported-device matrix.
- [ ] Define which stable components merit independent repositories. Keep application ports, server data, binaries, and secrets out of public repositories.

## Benchmark comparison, limited to measured fixtures

| Workload | LLIR result | Comparison | Interpretation |
|---|---|---|---|
| WSL matched HTTP, keep-alive | Median `20,583 req/s` | Go `29,214`, Node `21,743`, custom Rust `34,947` | LLIR trails Go and custom Rust and is near Node on this fixture. Only three runs were recorded. See [v1.0 matched HTTP report](performance/v1.0-matched-http-benchmark-2026-12-02.md). |
| WSL mixed HTTP, keep-alive fast route | `14,451 req/s` | Go `17,673`, custom Rust `18,630`, Node `12,227`, Python `5,143` | LLIR is behind Go/Rust and ahead of Node/Python in this short closed-loop test. The Python fixture and short scoring windows limit interpretation. See [mixed HTTP report](performance/mixed-http-two-cpu-2026-12-03.md). |
| Windows IOCP, `/bench` `/json` `/echo 4 KiB` | `10,038` / `9,230` / `10,724 req/s` | Go `9,381` / `10,194` / `9,097`; Node `12,166` / `11,957` / `10,209`; custom Rust `7,463` / `8,375` / `9,351` | LLIR wins some fixture rows and loses others. Closed-loop loopback test with a Python generator consuming about one CPU core. Not a general ranking. See [Windows IOCP comparison](performance/windows-iocp-comparison-2026-12-03.md). |
| Windows mixed open-loop, 3,000 offered req/s | Fast-route p95 `1.53 ms`; slow-route p95 `528.86 ms`; `604` HTTP 503s | Go had no HTTP errors and slow-route p95 about `21.76 ms` in this run | This is useful overload/queueing evidence that identifies a real capacity and tail-latency gap. It is not a sustainable-capacity SLO. See [Windows mixed open-loop report](performance/windows-mixed-open-comparison-2026-12-03.md). |
| WSL Linux open-loop, 300 offered req/s, 80/20 fast/work, 10 rounds | LLIR p50/p95/p99 `1.739/2.274/2.787 ms`; `0.0822 ms` CPU/OK request; `2,816 KiB` peak RSS; no errors/drops | Rust had lower latency and RSS (`0.601/0.988/1.262 ms`, `2,176 KiB`); Go had lower latency but higher CPU/request and RSS; Node/Python used more RSS | One-CPU server, four-CPU load generator, connection-close fixture. Useful comparative evidence for this workload, not a general ranking or sustained-capacity SLO. See [Linux open-loop report](performance/open-loop-linux-2026-12-18.md) and [raw JSON](performance/open-loop-linux-2026-12-18.json). |
| Matrix and parser/LLM authoring tasks | Several strong task-specific CPU, RSS, or token results | Different tasks, runtimes, sample designs, and process-startup costs | Keep performance, memory, startup, and token count as separate axes. Do not combine these into one score. |

## Priority work, in order

### P0 — Correctness and lifecycle

1. **Complete:** full Windows and WSL workspace suites passed after the ABI implementation and regression tests. WSL ran from a fresh ext4 copy.
2. **Complete:** ABI concurrency tests cover shutdown while a borrow is held, close/deferred destruction, and repeated lifecycle transitions. The contract requires caller serialization for legacy raw `resolve`; concurrent callers use `borrow`/`release_borrow`.
3. **Complete:** ABI tests cover null payloads, no-destructor handles, table pressure, generation retirement, allocation failure, and repeated init/shutdown barriers.
4. **Complete for current matrix:** generated C passed strict Windows checks and Linux ASan/UBSan in the reported workspace runs. Preserve the documented unload rule that the host must stop calls and join threads before unloading the shared library.

### P1 — Evidence-quality performance work

1. **Complete for one named workload:** the 2026-12-18 Linux report provides ten scored rounds with separate server/load-generator CPU placement, correctness checks, latency, CPU/request, RSS, and raw samples. Add exact source revision metadata and more workloads.
2. Extend the one-CPU comparison to JSON, SQLite, TLS, large responses, and mixed traffic, recording completed requests, dropped requests, 503s, p50/p95/p99, CPU/request, RSS, and checksums.
3. Compare equivalent maintained implementations, including a clearly named Rust server stack, Go `net/http`, Node `http`, and a named Python ASGI server. State where custom fixtures are used.
4. Add web cases for fresh connections, keep-alive, small/large responses, TLS, SQLite, JSON sizes, slow clients, and overload recovery.
5. Measure compiler parse throughput, peak RSS, allocation counts, cache effects, cold/warm CLI startup, and representative source/token corpora separately.

### P1 — Production usability and security

1. Exercise W1–W5 behind a real reverse proxy with TLS, request-size and timeout limits, rooted static files, database backup/restore, and log rotation.
2. Complete a threat-model review for ABI handles, FFI lifetime, process execution, filesystem containment, TLS configuration, and dependency updates.
3. Add generated/contract-based tests for malformed HTTP, path encodings, oversized bodies, timeouts, partial writes, and shutdown under load.
4. Keep production approval separate from local test completion. Record operator-owned live checks as evidence with dates and environment identifiers that contain no secrets.

### P2 — Ecosystem boundaries and maintainability

1. Keep compiler, runtime, standard library, package manager metadata, and language documentation together while their interfaces change together.
2. Evaluate the website as an independent repository only if it has separate contributors, release cadence, deployment, and issue ownership. Make a migration checklist before moving files.
3. Consider an Android framework repository after the JNI/ABI surface and support policy stabilize. Keep the current template available in the compiler repository as an integration fixture.
4. Keep benchmarks and application examples separated by folder and ownership. Do not publish Oracle service ports, deployment credentials, databases, generated binaries, or machine-local state.
5. Add compatibility/versioning rules for stdlib modules and external C libraries before expanding the package surface.

## Separate repository recommendation

The current evidence supports documenting repository boundaries before creating or moving repositories. Recommended eventual layout:

| Candidate | Initial placement | Split condition |
|---|---|---|
| LLIR compiler, syntax, C runtime, standard library | Existing LLIR repository | Keep together while compiler/runtime/stdlib release as one versioned unit. |
| Website | `website/` in the existing repository for now | Split only after it has independent deployment ownership and release automation. |
| Android framework | `templates/android/`, `std/android.llir`, Android bridge modules in core for now | Split after API stability, device support, and a supported-target decision. |
| Benchmark fixtures and reports | `benchmarks/`, `scripts/`, `docs/performance/` | Split only when independent maintenance requires its own toolchain and cadence. Keep reports linked to exact compiler revisions. |
| Oracle service ports and server data | Private deployment workspace, outside the public LLIR repository | Never move secrets, service tokens, databases, production state, or server binaries into a public language repository. |

## External library integration policy

Prefer established native libraries when they provide mature platform behavior that LLIR should not recreate. Keep the LLIR API small and typed, and keep foreign ABI details behind one adapter.

1. Record the upstream project, exact version, license, supported platforms, security-update path, and build/link requirements in `docs/LLIR_DEPENDENCY_INVENTORY.md`.
2. Make optional integrations opt-in at build or capability selection. A project that does not use SDL, OpenCL, SQLite, or libcurl should not inherit that dependency accidentally.
3. Keep C ABI values and handle ownership explicit. Do not retain pointers into request arenas, temporary scratch, or caller buffers after a call returns. Use generation-checked handles and borrow/release for concurrent resource lifetimes.
4. Wrap each library behind a narrow module with a small contract test, malformed-input tests, failure injection where feasible, and one platform build test per supported target.
5. Prefer upstream-maintained implementations for codecs, cryptography, TLS, audio, and platform APIs. LLIR should own the language-facing contract and safety checks while the established library owns the specialized implementation.
6. Add a dependency only when it reduces maintenance or expands a supported capability. Compare runtime footprint, static/dynamic linking options, startup cost, license, and update burden before adoption.

Current adapters already use native dependencies for areas such as SQLite, libcurl, SDL3, OpenCL, and Android NDK services. The inventory is the source of truth for each dependency's target and link behavior.

## Review limitations

- The benchmark comparisons use different machines, server backends, fixture implementations, and load models. Their reports state these differences. This document quotes those measurements without pooling them.
- Ratings are rubric-based maintainer assessments and are not derived from a formal certification or user survey.
- Full Windows and WSL workspace suites passed after the ABI implementation and regression tests. The WSL verification used a fresh ext4 copy under `/tmp/llir_review_2026_12_18`; Windows used the checked-out workspace. Website bundle regeneration and its `--check` were run afterward.
- Repository splitting and GitHub publication were not performed. The local checkout has an `origin` remote configured. The available GitHub connector has no repository-creation operation, and the `gh` CLI is unavailable. No external artifact was published.
