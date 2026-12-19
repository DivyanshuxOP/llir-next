# LLIR 5/5 Maturity Program

**Purpose:** move each scorecard area from a subjective estimate toward a repeatable, evidence-backed 5/5.  
**Rule:** raise a rating only when its acceptance evidence is checked in or independently observed. A higher score never means universal correctness or a guarantee for every workload.

## Definition of 5/5

For this program, 5/5 means the capability has a stable, documented contract, automated regression coverage on supported platforms, reproducible evidence, no known high-severity blocker in its declared scope, and an owner for maintenance. Platform-specific or operator-owned gates remain explicit. A capability can reach 5/5 for its supported scope while another experimental target remains below 5/5.

## Scorecard gates

| Area | Current score | Evidence required for 5/5 | Main work |
|---|---:|---|---|
| Compiler and language foundation | 3 | Versioned language/reference specification; compatibility tests for every documented form; minimized parser fuzz corpus; stable diagnostics and import semantics; release migration policy; Windows/Linux builds from clean checkout | Freeze semantics, make tests traceable to spec sections, then fuzz parser/type/lowering boundaries and publish compatibility guarantees. |
| Correctness and regression testing | 4 | Required CI passes from clean checkouts on Windows and Linux; deterministic race/shutdown tests; sanitizer coverage for generated C; fault-injection coverage for allocation/I/O failures; no unresolved P1/P2 issues within declared supported scope | Close ABI, concurrency, generated-C, and error-path cases, then require independent review for release changes. |
| Runtime memory behavior | 3 | Fixed representative workloads and baseline metadata; peak RSS, retained heap, allocations/request, and leak evidence; the agreed 4x reduction goal on named workloads without correctness regressions; bounded duration-limited stress evidence on supported service workloads | Add allocation/RSS instrumentation and representative mixed traffic. Compare LLIR and Rust/Go baselines with identical work and limits. |
| Runtime performance | 3 | Reproducible open-loop and closed-loop results for named CLI, JSON, HTTP, SQLite, TLS, and mixed traffic workloads; correctness checksums; p50/p95/p99, throughput, CPU/op, RSS; results at one-CPU and normal budgets; acceptance thresholds set before each run | Build Linux open-loop harness first, then repeat Windows and Linux comparisons using maintained equivalent frameworks. Optimize only after per-route profiling. |
| Security and containment | 3 | Threat models for compiler, FFI, runtime, web, and package inputs; no open high-severity findings; fuzzing and adversarial suites in CI; dependency update and disclosure policy; documented deployment boundary and operator checklist | Close parser/runtime/ABI review items, add malformed-input and failure-injection tests, and obtain independent security review before production claims. |
| Web framework | 3 | Stable API and compatibility policy; full route/form/session/streaming/asset/error/observability coverage; load and memory budgets; real TLS/reverse-proxy staging; backup/restore and rollback exercise; operator docs validated by a second person | Add the missing framework contracts, run representative open-loop and slow-client tests, then complete staging checks. |
| Android framework | 2 | Supported-device/API matrix; physical-device build/install; lifecycle/recreation and permission allow/deny/revoke tests; two-device offline discovery and PTT audio; API 37+ local-network permission tests; measured latency, battery, and memory; documented support policy | One API 36 arm64 device was probed, but the cached APK reported ABI v1. Keep experimental until repeatable two-device and API 37+ evidence exists. |
| Standard library and external ecosystem | 3 | Semver and deprecation policy; dependency inventory with license/version/update owner; optional-link behavior verified; API contract tests per module; documented package discovery, locking, and reproducible builds; at least one maintained external module example | Policy and pinned FFI adapter example are present. Expand compatibility tests and maintenance ownership for modules and integrations. |
| Documentation and website | 4 | Single capability source of truth; automated consistency/link checks; every benchmark linked to its raw data and revision; install and recovery instructions exercised from clean environments; accessibility and responsive-site checks | `docs/CAPABILITY_MANIFEST.json` and CI consistency checks exist. Add exact source revisions to benchmark artifacts, clean-environment recovery checks, and accessibility/responsive checks. |
| Project/repository boundaries | 3 | Ownership and release boundaries documented; independent tests/builds for any split project; no private service state or secrets in public history; migration/rollback plan; GitHub repositories and release automation exist only for components with stable interfaces and separate maintenance needs | Boundary and hygiene policies are documented. Keep coupled compiler/runtime/stdlib together until independent ownership and release needs justify a split. |

## Work order

### Gate 0 — Make the scorecard reliable

- [x] Define rating semantics and keep scores evidence-based.
- [x] Correct stale web and Android status claims found in the 2026-12-18 review.
- [x] Create a machine-readable capability manifest shared by the docs inventory and website.
- [x] Add CI checks for key status drift, local website links, and generated bundle freshness.
- [x] Add a machine-readable feature manifest and validate benchmark provenance against exact source revisions and raw result files.
- [ ] Separate current verification results from historical release reports.

### Gate 1 — Close correctness and ABI lifetime gaps

- [x] Add atomic admission/drain and a handle borrow/release contract to ABI v2.
- [x] Add regression cases for close-deferred destruction and shutdown waiting on a live borrow.
- [x] Test null payloads, no-destructor handles, table exhaustion, generation retirement, allocation failures, and repeated lifecycle transitions under deterministic barriers.
- [x] Test Windows strict C and Linux ASan/UBSan against the same generated ABI fixtures.
- [x] Get a separate reviewer to approve the final ABI contract and generated header.

### Gate 2 — Build useful performance evidence before tuning

- [x] Add a Linux open-loop mixed HTTP comparison with separate pinned server/load-generator CPUs, fixed offered rate, request validation, and per-sample JSON output.
- [x] Keep the one-CPU server budget separate from the load-generator budget.
- [x] Include warm-up, 10 scored rounds, latency percentiles, errors, drops, CPU, RSS, kernel, and runtime settings. Exact source revision is still missing from raw JSON.
- [x] Compare checked-in Rust, Go, Node, and Python fixtures. Document each fixture and its limits in [the report](performance/open-loop-linux-2026-12-18.md).
- [ ] Add one-CPU memory and CPU-per-successful-request reports for JSON, SQLite, TLS, large responses, and mixed traffic.
- [ ] Profile hot functions and memory allocation before changing code. Preserve A/B result artifacts, including negative results.

### Gate 3 — Production web and security

- [x] Complete a threat-model review for imports, compiler inputs, FFI, process execution, filesystem root, HTTP/TLS, package manifests, and dependencies.
- [x] Add bounded fuzzing and fault-injection CI jobs for parser, JSON, HTTP framing, ABI handles, file operations, and shutdown.
- [ ] Exercise the W1–W5 starter behind a real TLS reverse proxy with size/time limits, rooted assets, backups, restore, and rollback.
- [ ] Verify response ordering, mixed traffic, tail latency, resource recovery, and logs under overload.
- [ ] Keep production approval separate from local CI success. Record real staging evidence without secrets.

### Gate 4 — Stable ecosystem and repository shape

- [x] Define stdlib semver, deprecation, dependency-update, license, and package-lock policies.
- [x] Add a small third-party native library example with pinned version, optional linking, a typed LLIR wrapper, and platform CI.
- [x] Keep compiler, syntax, runtime, and stdlib in the existing repository while their release units remain coupled.
- [x] Evaluate the website for a standalone repository after independent CI, asset URLs, deployment ownership, and release cadence are established.
- [x] Consider an Android repository only after its API support policy and device matrix stabilize.
- [x] Audit the public Git history and ignore rules for service ports, binaries, databases, API tokens, environment files, and generated benchmark outputs before publishing any split.

### Gate 5 — Android support decision

- [ ] Add physical-device coverage for at least two Android versions and architectures that the project intends to support.
- [ ] Validate permission grant, denial, revocation, background/foreground transitions, and process recreation.
- [ ] Complete two-device Wi-Fi peer discovery, group selection, PTT send/receive, loss/reconnect, and shutdown tests with measured latency and battery.
- [ ] Decide explicitly whether Android becomes supported or remains experimental. A 5/5 score requires a support matrix and a repeatable release path.

## Current start point

The 2026-12-18 evidence includes Windows and WSL workspace test passes, ABI-focused tests with Linux sanitizers, capability-manifest consistency checks, a ten-round Linux open-loop HTTP comparison, and one API 36 physical-device probe. The Android APK probe reported ABI v1 from the cached compiler output, so it does not verify the current ABI v2 package path. Remaining blockers include broader memory/performance workloads and benchmark revision metadata, TLS reverse-proxy staging with overload and rollback checks, and two-device/API 37+ Android coverage. Do not change a score until its listed evidence is recorded.
