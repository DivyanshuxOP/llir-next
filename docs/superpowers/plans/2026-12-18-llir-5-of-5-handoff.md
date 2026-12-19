# LLIR 5/5 Engineering Handoff Plan

> **For agentic workers:** Use task-by-task execution with an independent reviewer for each completed gate. Keep tasks small and preserve the user's uncommitted work. Do not commit, push, publish, deploy, or change live services unless separately instructed.

**Goal:** Bring each LLIR scorecard area to an evidence-backed 5/5 for a clearly stated supported scope, while keeping experimental and operator-owned limits visible.

**Architecture:** Keep the compiler, syntax crate, C runtime, standard library, and Android integration together while they share release contracts. Use separate workstreams for language correctness, runtime measurement, web/security staging, Android hardware, ecosystem policy, documentation, and repository boundaries. A score only changes after its acceptance evidence is checked in and independently reviewed.

**Tech Stack:** Rust workspace (`llir-syntax`, `llirc`), emitted C11, Clang/GCC strict builds, ASan/UBSan, Windows and Linux CI, Python/Go benchmark harnesses, Android NDK/Gradle/ADB, static documentation and website checks.

**Source of truth:** [Codebase scorecard](../../LLIR_CODEBASE_SCORECARD_2026-12-18.md), [5/5 maturity program](../../LLIR_5_OF_5_PROGRAM.md), [capability manifest](../../CAPABILITY_MANIFEST.json), [language compatibility matrix](../../LANGUAGE_COMPATIBILITY_MATRIX.md), and [contributor handoff](../../CODEX_HANDOFF.md).

## Scope and baseline

This handoff uses the checked-in scorecard ratings as its baseline. The latest recorded ratings are compiler/language 3, correctness 4, memory 3, performance 3, security 3, web 3, Android 2, standard library/ecosystem 3, docs/website 4, and repository boundaries 3. These are maintainer assessments, not certifications.

Evidence already recorded includes full Windows and WSL workspace passes on recent trees, strict C/sanitizer coverage, ABI v2 lifetime tests, a ten-round Linux open-loop HTTP fixture comparison, an API 36 Android probe, a capability manifest, docs consistency checks, semver/dependency policy, and a pinned FFI adapter example. The Android probe used a cached APK whose generated module reported ABI v1. The benchmark raw JSON lacks an exact source-tree revision. The real TLS reverse-proxy staging and two-device Android tests remain open.

The tracked Linux open-loop result shows LLIR below the Rust and Go fixture latencies, near the Rust fixture's RSS, and below Go/Node/Python RSS for that specific workload. This is a useful baseline. It does not establish a language-wide performance ranking or a production capacity guarantee.

## Global engineering rules

- Preserve all existing uncommitted changes and inspect the worktree before editing.
- Keep `crates/llirc/src/rt/*.c`, `rt_prelude.h`, and `runtime_fwd.h` declarations consistent. Thin and standalone builds must both compile.
- Never read an allocation header from an arbitrary pointer. Verify arena ownership first.
- Every C change must pass `-std=c11 -Wall -Wextra -Werror`. Run sanitizers on Linux and the supported Clang/Windows path where feasible.
- Run `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace -- --test-threads=4` on Windows for source changes. Run the locked equivalents on WSL/Linux for cross-platform/runtime changes.
- Benchmark optimizations with an unchanged baseline and candidate, equivalent fixtures, correctness checks, raw samples, and negative results retained. Do not accept a speedup that regresses memory, correctness, or tail latency without an explicit tradeoff decision.
- Do not put private service code, credentials, databases, binaries, or machine-local deployment state in the public repository.
- Keep production approval separate from local CI success. Record dates and environment identifiers, never secrets.

## Review focus

Each implementation task must test the relevant boundary in addition to its happy path.

1. Parser/type/codegen changes must include malformed, oversized, boundary, and compatibility cases.
2. Runtime ownership and shutdown changes must include allocation failure, stale handle, race, and cleanup cases.
3. Network changes must include slow, truncated, malformed, overloaded, and disconnected clients.
4. Security behavior must test both enabled and disabled policy paths, with explicit capability/configuration expectations.
5. Android changes must separate host simulation from physical-device evidence and identify API-level behavior.

## Workstream order

### Gate 0 — Freeze the evidence baseline

**Purpose:** make the scorecard and benchmark artifacts auditable before making performance or support claims.

**Files:** `docs/LLIR_CODEBASE_SCORECARD_2026-12-18.md`, `docs/LLIR_5_OF_5_PROGRAM.md`, `docs/CAPABILITY_MANIFEST.json`, `docs/performance/open-loop-linux-2026-12-18.json`, `scripts/benchmark_open_loop_linux.py`, `scripts/check_docs_consistency.py`, `scripts/build_llir_docs_bundle.py`.

- [ ] Add benchmark provenance fields to future run output. Capture Git HEAD, dirty-worktree state, a deterministic digest of benchmark-relevant source/fixture files, compiler and runtime versions, OS/kernel, CPU placement, and harness version. Never retroactively assign a revision to a historical run whose exact tree cannot be reconstructed.
- [ ] Make the capability manifest the generator input for capability rows in `docs/LLIR_CAPABILITY_INVENTORY.md` and website docs, or explicitly narrow the claim to validation-only if generation is not adopted.
- [ ] Separate current verification status from historical reports. Current status must link to the exact report and command that produced it.
- [ ] Run the docs bundle generator and consistency checks. Add a negative test that deliberately changes one generated status marker and confirms CI fails.

**Acceptance:** clean `--check` passes, generated status rows are derived from one source or the docs clearly state they are only cross-checked, every current benchmark has raw data and provenance, and historical data is labeled historical.

### Gate 1 — Normative language and compiler compatibility

**Purpose:** raise language foundation maturity by stabilizing what valid LLIR means and mapping it to executable contracts.

**Files:** `docs/DUAL_SOURCE_SYNTAX.md`, `docs/LANGUAGE_COMPATIBILITY_MATRIX.md`, `docs/llir-v0.2-spec.md`, new versioned v1 language reference, `crates/llir-syntax/src/parser.rs`, `crates/llir-syntax/src/lexer.rs`, `crates/llirc/src/codegen/typecheck.rs`, parser/conversion/codegen tests.

- [ ] Create a normative v1.0 language reference covering tokens, literals, identifiers, imports, expressions, statements, functions, types, control flow, errors, effects/capabilities, and `.llh` conversion guarantees.
- [ ] For each documented form, add a stable reference ID and map it to positive and negative regression tests in `LANGUAGE_COMPATIBILITY_MATRIX.md`.
- [ ] Define compatibility rules for grammar, type inference, diagnostics, standard-library APIs, and converter round trips. Specify deprecation periods and what requires a major version.
- [ ] Expand bounded fuzz/property tests to parser, formatter, importer, typechecker, and source converter. Save minimized regressions in checked-in corpora.
- [ ] Verify import cycle, root confinement, total byte/token/depth bounds, malformed UTF-8, integer boundaries, deeply nested input, and deterministic diagnostics.

**Acceptance:** the normative reference is versioned, documented forms have test links, conversion round trips are deterministic, fuzz failures are minimized and retained, and CI passes from clean Windows and Linux checkouts.

### Gate 2 — Correctness, generated C, and lifetime assurance

**Purpose:** make correctness claims traceable across generated C, runtime modules, and OS-specific behavior.

**Files:** `crates/llirc/src/codegen.rs` and submodules, `crates/llirc/src/rt/`, `runtime_fwd.h`, `rt_prelude.h`, `crates/llirc/tests/`, `.github/workflows/ci.yml`.

- [ ] Maintain the full Windows and WSL workspace suites as required CI gates, with the same source revision and recorded compiler/toolchain versions.
- [ ] Add deterministic fault injection for allocation failures, partial socket writes, TLS provider symbol absence/failure, shutdown races, SQLite failures, FFI stale handles, and filesystem errors.
- [ ] Extend sanitizer coverage over generated standalone C and thin runtime builds. Preserve `-Werror` and include both C headers in parity tests.
- [ ] Add race tests for thread slots, request shutdown, ABI borrow/release, callbacks, and worker cancellation. Tests must use barriers or bounded completion conditions rather than timing-only sleeps.
- [ ] Obtain independent review for C pointer ownership, cross-thread lifetime, dynamic library unload, and failure cleanup.

**Acceptance:** all supported CI targets pass, every fixed P1/P2 has a named regression, sanitizer jobs run in CI, and no unresolved P1/P2 remains in the declared supported scope. This is evidence for stated scope, not a proof of absence of bugs.

### Gate 3 — Memory and runtime performance

**Purpose:** reach reproducible workload-specific CPU, memory, throughput, and tail-latency budgets before accepting optimizations.

**Files:** `benchmarks/`, `scripts/benchmark_open_loop_linux.py`, `benchmarks/http/windows/`, `docs/performance/`, `crates/llirc/src/rt/`, `crates/llirc/src/codegen/analysis.rs`.

- [ ] Upgrade benchmark metadata with exact source provenance using Gate 0. Retain every sample and report warm-up, variance, generator schedule lag, dropped arrivals, errors, and incomplete work.
- [ ] Add one-CPU open-loop workloads for JSON parse/encode at small, typical, and large sizes; SQLite reads and writes; TLS; large response streaming; fresh connections; keep-alive; and mixed fast/slow traffic.
- [ ] Compare LLIR against clearly identified Rust server implementations, Go `net/http`, Node `http`, and a named Python ASGI/stdlib server. Match payloads, connection behavior, timeouts, request validation, and CPU limits. Label custom fixtures accurately.
- [ ] Measure peak RSS, retained RSS after drain, allocation count or bytes/request where instrumentable, CPU/successful request, throughput, p50/p95/p99, error rates, and checksums.
- [ ] Profile hot paths and allocation sources before changing code. For each optimization, save a baseline/candidate report and accept only if correctness is unchanged and predeclared resource/latency thresholds improve.
- [ ] Re-evaluate the requested fourfold RAM reduction on named workloads. If the evidence does not support 4x, report the achieved ratios and identify which workload prevents the target.

**Acceptance:** each published claim has raw data, reproducible commands, source provenance, machine/runtime metadata, and a stated workload. LLIR is not called faster than Rust unless comparable results show that for the named workload and budget.

### Gate 4 — Security, web deployment, and operational readiness

**Purpose:** validate the W1–W5 application behind an actual TLS proxy and make deployment recovery reproducible.

**Files:** `examples/web_htmx_starter/`, `docs/WEB_DEPLOYMENT_OPERATIONS.md`, `scripts/staging_exercise.py`, a new TLS proxy staging harness/config, `crates/llirc/src/rt/rt_ws.c`, `rt_http_client.c`, `rt_net_sql.c`, `crates/llirc/tests/security_*`.

- [ ] Keep the new TLS 1.2 fail-closed behavior and add runtime fault injection for both missing `SSL_CTX_ctrl` and a control call that returns failure. Verify TLS client and `ServeTLS` both fail closed.
- [ ] Decide and document the SSRF policy for `LLIR_BLOCK_PRIVATE_NET`. Preserve localhost/private-network use cases explicitly. Web applications must not accept arbitrary user URLs without a separate allowlist or equivalent policy.
- [ ] Stage the web starter in an isolated environment behind a maintained proxy such as Nginx or Caddy. Bind the app to loopback and use synthetic secrets and disposable data.
- [ ] Enforce and test TLS, request-body size, header/read/write timeouts, connection limits, static-root traversal rejection, forwarded-header handling, security headers, request IDs, and access/error logs.
- [ ] Run slow/trickle clients, malformed requests, overload, mixed fast/work routes, and recovery. Record response order, status/error counts, p50/p95/p99, CPU, RSS, and log behavior.
- [ ] Exercise database backup, restore, secret rotation, binary/config rollback, health/readiness checks, and restart after failure. Keep a copy of the prior executable and config inside the isolated staging boundary.
- [ ] Have a second reviewer follow the operator guide from a clean staging environment. Record proxy/app versions and sanitized results.

**Acceptance:** staging passes the exact documented matrix, restore and rollback are demonstrated, the proxy config is versioned with secrets excluded, security review has no open P1/P2 for the declared web scope, and production approval remains a separate decision by the operator.

**External dependency:** current WSL lacks Nginx/Caddy/Docker and non-interactive `sudo`. Use a provided staging machine or make an approved local proxy binary available. Do not substitute a homemade proxy and call it production proxy evidence.

### Gate 5 — Android framework support decision

**Purpose:** establish repeatable support for declared Android devices and API levels, or keep Android experimental with explicit scope.

**Files:** `templates/android/`, `crates/llirc/tests/android_*`, `std/android.llir`, `std/android/audio.llir`, `docs/ANDROID_SUPPORT_DECISION.md`, `docs/ANDROID_LOCAL_NET_CONTRACT.md`, `docs/ANDROID_AUDIO_CONTRACT.md`.

- [ ] Rebuild with the current installed compiler and verify generated module ABI v2 in the APK before installing. Record APK hash, compiler path/version, NDK, Gradle, SDK, API level, and architecture.
- [ ] Define a support matrix with at least two physical devices and two API levels, including API 37+ when that behavior is in supported scope. Add architecture coverage only where hardware/builds can be repeated.
- [ ] On devices, test permission grant, deny, revoke, partial grant, app background/foreground, Activity recreation, process death, Wi-Fi loss, hotspot transition, and service shutdown.
- [ ] Use two physical devices to test local peer discovery, channel/group selection, PTT send/receive, reconnect, loss, and shutdown with recorded latency, dropped frames, CPU, memory, and battery.
- [ ] Retest accessibility and lifecycle behavior after process recreation. Keep host contract tests, emulator tests, and physical-device observations labeled separately.
- [ ] Decide supported versus experimental based on matrix completion. If critical hardware cases remain unavailable, keep Android experimental and publish the limitation.

**Acceptance:** a reproducible API/device matrix and two-device offline communication evidence exist for every claimed support tier, the packaged ABI is v2, and CI/build/release instructions work from a clean checkout.

**External dependency:** this environment previously had one API 36 device. A second physical device and API 37+ test target are required for the full gate.

### Gate 6 — Standard library, dependencies, and external modules

**Purpose:** make the standard library and native adapters stable enough for independent users and contributors.

**Files:** `std/`, `docs/ECOSYSTEM_AND_SEMVER_POLICY.md`, `docs/LLIR_DEPENDENCY_INVENTORY.md`, `examples/ffi_pinned_adapter/`, package manifest/lock code and tests.

- [ ] Inventory each shipped or optional library with exact version, license, supported platforms, linkage mode, security-update path, and maintenance owner.
- [ ] Add module contract tests for input bounds, error behavior, optional linking, and capability gating. Include Windows and Linux builds for each supported adapter.
- [ ] Test dependency resolution and lockfile verification from clean offline and online environments. Reject path escape, malformed revisions, and content drift.
- [ ] Document how a third party authors, pins, builds, and updates an adapter without depending on LLIR private implementation details.
- [ ] Publish semver/deprecation guarantees for stable modules and mark prototype modules clearly.

**Acceptance:** every dependency has an owner and license record, adapters can be independently built and tested within the supported matrix, and package lock behavior is deterministic.

### Gate 7 — Documentation, website, and installation experience

**Purpose:** keep product claims synchronized with verified behavior and make a clean installation and recovery understandable.

**Files:** `docs/CAPABILITY_MANIFEST.json`, `docs/LLIR_CAPABILITY_INVENTORY.md`, `website/`, `.agents/skills/llir/SKILL.md`, `scripts/build_llir_docs_bundle.py`, `scripts/check_docs_consistency.py`, CI.

- [ ] Generate capability inventory and website capability rows from the manifest. Remove phrase-only duplicated status text where generated rows can replace it.
- [ ] Add automated checks for local links, generated artifact freshness, status provenance, and performance report/source-revision consistency.
- [ ] Exercise install, upgrade, uninstall, cache recovery, PATH repair, and clean build instructions from clean Windows and Linux environments.
- [ ] Run accessibility checks for keyboard navigation, contrast, heading structure, and screen-reader labels. Test narrow desktop, common desktop, and mobile widths.
- [ ] Make every benchmark page link the harness, raw data, source revision/tree hash, and fixture description. Clearly label superseded and historical results.
- [ ] Review release/docs status together before each release and keep current results separate from historical reports.

**Acceptance:** docs are generated or checked from a defined source, clean install/recovery instructions pass, the website accessibility/responsive checks are recorded, and no stale capability or release status remains.

### Gate 8 — Repository and release boundaries

**Purpose:** establish useful ownership boundaries without splitting coupled code prematurely.

**Files:** `docs/ECOSYSTEM_AND_SEMVER_POLICY.md`, repository history and ignore rules, website workflow, CI and release automation.

- [ ] Keep compiler, syntax, runtime, standard library, and language reference together while they ship and test as one unit.
- [ ] Decide whether the website merits a separate repository only when it has an independent maintainer, deploy pipeline, issue ownership, and versioned interface to compiler docs.
- [ ] Keep Android template and contracts together until support scope and release ownership stabilize.
- [ ] Audit current and historical public repository contents for service binaries, databases, secrets, personal deployment scripts, and generated machine-local outputs before any split or release.
- [ ] For any approved split, write a file mapping, history strategy, license check, redirect/link update, CI plan, release ownership, and rollback path before moving files.

**Acceptance:** each repository has an owner and release cadence, its own clean-checkout CI, dependency/license inventory, and migration/rollback record. If these needs do not exist, the correct outcome is to keep components together and document why.

## Final 5/5 sign-off

- [ ] Every scorecard area has a named owner, current evidence link, supported scope, and no unaddressed gate that contradicts a 5/5 rating.
- [ ] A reviewer who did not implement the work checks the raw benchmark methodology, security findings, Android matrix, and deployment/rollback evidence.
- [ ] Windows and Linux formatting, strict Clippy, full workspace tests, C warning/sanitizer tests, docs checks, and relevant Android build/tests pass on the release candidate tree.
- [ ] Scores are updated only after evidence is present. Any area with missing hardware, operator, or reproducibility evidence stays below 5/5.
- [ ] Release decision, artifact hashes, source revision, and known limitations are recorded. This plan itself is not production approval.

## Handoff checklist for the next engineer

1. Read this plan, the scorecard, the maturity program, and the capability manifest.
2. Inspect `git status` and preserve all existing changes. Do not assume the worktree is clean.
3. Start with Gate 0 and Gate 1 documentation/provenance tasks, then take one independent implementation task at a time.
4. Before each C runtime edit, identify both runtime assembly modes and the tests that compile each path.
5. Keep host-only, emulator, physical-device, local-staging, and production evidence distinct.
6. Run the task-specific test first, then the full Windows suite. Run the matching Linux suite after C/runtime/platform changes.
7. Update the scorecard, maturity program, docs bundle, and release notes only with the evidence generated by that exact tree.
8. Keep external actions, commits, pushes, production deployment, and device purchases outside this plan unless separately authorized.

## Estimated sequencing

This is a dependency sequence rather than a promised date. Gate 0 is a short audit/documentation task. Gates 1, 6, and 7 can proceed in parallel after source ownership is assigned. Gate 2 requires repeated benchmark runs and profiling before any optimization claim. Gate 4 depends on access to a maintained proxy and an isolated staging environment. Gate 5 depends on physical devices and API-level coverage. Gate 8 follows the ownership decisions from Gates 6 and 7. Final sign-off follows all chosen supported-scope gates.

