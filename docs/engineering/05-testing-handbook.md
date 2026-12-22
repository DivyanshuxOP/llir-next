# 5. Software testing handbook

[Next release plan](../strategy/LLIR_NEXT.md) · [Language comparison](../strategy/COMPARISON.md) · [Open gates](../strategy/GATES.csv)

**Goal.** For every supported behavior, demonstrate a correct success, a defined failure and recovery without damage. This guide lists test entry points and proposed additions. A file in the repository is evidence of a test design, not proof the candidate passed.

## Set up and collect a trustworthy run

Use a clean working copy and a fresh build directory per OS. From the repository root record the revision, local modifications, OS and CPU, Rust and C versions, flags, enabled features, fixture hashes, test seed, time limits and available native libraries. Use the [CI job definitions](../../.github/workflows/ci.yml) as the dependency list. Use the Windows LLVM-MinGW path for Windows-specific checks. Label WSL results separately from native Linux hosted runs.

Run the common checks below individually, recording the exit status of each. Substitute `python3` on Linux if needed. A successful command selecting zero tests is a failed rehearsal. Capture ignored tests and platform-specific skips. Do not keep running dependent checks after a broken build.

```sh
git rev-parse HEAD
git status --short
rustc -Vv
cargo -V
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked -- --test-threads=4
cargo build --release --locked --bin llirc
python scripts/check_docs_consistency.py
python scripts/build_llir_docs_bundle.py --check
python scripts/test_docs_consistency.py
```

### Focused reproductions

```sh
cargo test -p llir-syntax --locked --test convert_tests
cargo test -p llir-syntax --locked --test parser_tests test_parser_and_formatter_fuzz_corpus_no_panic
cargo test -p llirc --locked --test cli_e2e_tests test_cli_fsum_ints_streaming_and_cap_gate
cargo test -p llirc --locked --test storage_fault_tests
cargo test -p llirc --locked --test sqlite_tx_tests
cargo test -p llirc --locked --test web_framework_e2e_tests
cargo test -p llirc --locked --test concurrency_sync_tests --test runtime_thread_concurrency_tests
cargo test -p llirc --locked --test security_audit_tests test_v10_request_array_oom_returns_error_without_crashing_server
cargo test -p llirc --locked --test android_abi_tests abi_v2_bytes_handles_lifecycle_and_sanitizers
python scripts/test_installer_lifecycle.py
python scripts/test_release_pair.py
python scripts/test_churn_soak.py
```

The last three scripts belong to the local follow-up work. Include them in the candidate before making CI depend on them. The installer test uses native stubs. The hosted promotion path is mocked in the Linux rehearsal. The churn checker uses synthetic logs. Each needs its own real-world follow-up.

## Select tests by failure mode

| Test type | How to construct the case | Pass condition |
|---|---|---|
| Unit | Isolate one signature, parser rule, conversion or status transition. Use table-driven inputs. | Exact return value or typed error, including span when public. |
| Boundary and equivalence classes | Partition valid, invalid, absent and extreme values. For limit N use N−1, N and N+1. | Defined action at each threshold with no partial write. |
| Golden or snapshot | Freeze a tiny program, diagnostics JSON, generated API schema or UI scene. Normalize only documented volatile fields. | Reviewed semantic changes only. Never accept a wholesale snapshot update to silence failures. |
| Property-based | Generate bounded trees or valid strings from a recorded seed. Shrink a failing case to the smallest reproducer. | Formatting is idempotent and lossless supported conversions preserve meaning. |
| Metamorphic | Vary whitespace, comments, safe local names, stream chunk sizes or connection reuse while preserving inputs. | Expected output and effects remain stable. Compare spans after adjusting for deliberate transformations. |
| Differential | Execute the same defined program in both syntaxes, default and fast builds, and independently compiled standalone C. Include an independent reference for arithmetic. | Exit, values, errors and effects agree. Shared implementation errors remain possible, so agreement alone is insufficient. |
| Contract | Run one interface through multiple implementations, such as CPU/GPU or native/foreign types. | Same lifetime, representation and errors within declared numeric tolerance. |
| Integration | Combine router, worker, transaction and response. Inject a failure between each pair. | One durable result or explicit failure with no stranded state. |
| End-to-end | Begin with an archive in a clean user profile. Install, build a sample, use it, restart, upgrade and roll back. | Public instructions work outside the source tree. Existing user data survives. |
| Regression | Preserve the smallest input that broke a prior revision. Run it before and after the fix. | Baseline fails for the intended reason. Candidate passes and sibling paths agree. |
| Fault injection | Force allocation failure, partial write, full disk, failed flush or rename using a disposable fixture. | Stable error, closed handles and original bytes preserved. |
| Race and cancellation | Coordinate tasks at a barrier immediately before ownership transfer. Release them in both orders. | No double close, stale use, deadlock or lost accepted item. All waiters finish by deadline. |
| Fuzz and robustness | Start with valid and malformed project samples. Bound input, recursion, memory and time. Retain seed, toolchain and minimized failing data. | No unexplained crash, hang or sanitizer report. Replay the regression independently. |
| Mutation testing | In a scratch test build deliberately reverse one expected boundary condition or remove a cleanup check. | The corresponding test fails for the correct reason. Investigate surviving changes before citing coverage. |
| Accessibility and visual | Exercise keyboard-only use, focus return, zoom, text scaling, contrast and non-color cues. Capture reference screenshots at fixed DPI. | Complete main tasks with visible focus and readable controls. Record assistive technology, OS and manual findings. |
| Load, stress, soak and recovery | Use the distinct protocols in [guide 6](06-performance-and-reliability.md). | Meet the named load budget, shed excess demand predictably and recover to baseline. |
| User acceptance | Ask a second person to install, diagnose a missing dependency and roll back from the guide alone. | Record elapsed time, failed steps and an explicit decision. Author assistance invalidates independent usability evidence. |

## Concrete scenarios to add or verify

### T1. Cross-format compiler parity

The [Csmith research by Yang, Chen, Eide and Regehr](https://www.flux.utah.edu/paper/yang-pldi11) gives a useful precedent for randomized compiler testing. For LLIR, start with a deliberately small generator for deterministic integer expressions, branches and bounded loops. Avoid ambiguous behavior, uncontrolled time, random values and unspecified ordering in this corpus. Run malformed syntax and arithmetic error cases in a separate corpus with explicit expected diagnostics. Save generated source alongside its seed so a future generator change cannot prevent reproduction.

Use a fixture with an imported function, Enum payload, exhaustive Match and propagated Result. Add a Unicode comment and optional leading BOM. Compare the AST after normalization allowed by the [conversion protocol](../SOURCE_CONVERSION_PROTOCOL.md). Run both formats through the compiler. Remove one arm and compare the diagnostic class and exact location in each source separately. Place a sentinel file at the conversion destination and deny overwrite. Compare its digest before and after. Keep data under the test directory.

### T2. Request and task ownership

Force a handler to transfer a string to a worker and pause the worker until the request's original arena is reset. Test normal completion, disconnect and queue rejection with a timeout. Assert the expected value or cancellation, no stale access and no increase in live handles after drain. Exercise channel close twice, two blocked receivers, a blocked producer and a full queue. Report individual iterations, including timing failures. Ten local repetitions are a smoke threshold. MEM06 needs 100 per target.

### T3. Transaction and job recovery

Create a temporary database with a known starting sequence. Race two workers for one pending job. Terminate the winner after claim, inside completion and after commit in three independent runs. Restart and verify the [state model](03-engineering-principles.md). Repeat with a stale worker, a missing job ID and a reused key for a different job. Query the actual job, attempts, effect and business rows. A returned success flag alone cannot prove exactly one effect. Preserve snapshots before and after each interruption.

### T4. Browser and API

Run both starters with synthetic users. Exercise full HTML and fragment requests, disabled JavaScript, missing and expired sessions, role denial, valid and invalid CSRF tokens, UTF-8 input, oversized forms and static file responses. Compare response code, required headers, escaped text and durable row delta. A denied request must leave zero new business rows. Rotate the session, replay the old session and prove it no longer authorizes a write. Redact cookies and credentials from captured evidence.

### T5. Installer and packaging

Use a clean path containing spaces and non-ASCII characters. Preserve a user file and a second dummy executable elsewhere on PATH. Interrupt before replacement on empty and occupied destinations. Force a bad version check, retry, install the real candidate, compile an imported example, then restore the previous archive. Attempt mismatched removal before matching removal. Verify executable digest, persistent PATH, user file, exit codes and leftover temporary files. Repeat via Windows PowerShell 5.1, PowerShell 7 and native Linux.

### T6. Desktop, Android, Discord and GPU

| Surface | Required lab sequence | Evidence |
|---|---|---|
| Desktop | Type while resizing, change focus, scroll 100,000 rows, change scale, exit during save and recover. Test GPU and software paths. | Interaction trace, keyboard walkthrough, visual diffs and recovered document hash. Use [WCAG 2.2](https://www.w3.org/TR/WCAG22/) directly for web content and as a reference for native controls alongside platform testing. |
| Android | Prove installed ABI, rotate and recreate, deny and revoke permissions, interrupt audio and rediscover peers on two physical devices. | Build IDs, lifecycle log, permissions, delay, loss, memory and battery. Follow the Android [lifecycle](https://developer.android.com/guide/components/activities/activity-lifecycle) and [permission model](https://developer.android.com/training/permissions/requesting). |
| Discord | Mock retries, reconnect and replay first. Use only an authorized private guild for live confirmation. | Redacted command ID, one response, reconnect outcome, shutdown and no unintended side effect. |
| GPU | Compare deterministic CPU and GPU results at small, odd and large dimensions. Repeat with device unavailable and initialization failure. | Driver and precision, absolute and relative tolerances, error distribution, fallback result and released resources. |

## Instrumentation and scheduling

Use [AddressSanitizer](https://clang.llvm.org/docs/AddressSanitizer.html) for exercised memory errors and [UBSan](https://clang.llvm.org/docs/UndefinedBehaviorSanitizer.html) for undefined operations in native C. Instrument the runtime and generated code together. An uninstrumented cached library can hide errors. Use a separate supported Linux [ThreadSanitizer](https://clang.llvm.org/docs/ThreadSanitizer.html) build for races. Confirm tool activation with an isolated known-failing test fixture before treating a silent log as evidence. Record unsupported platform combinations. For continuous input generation, distinguish a fixed regression corpus from [coverage-guided fuzzing](https://llvm.org/docs/LibFuzzer.html).

| Cadence | Required work | Failure response |
|---|---|---|
| Each patch | Narrow reproducer, neighboring success and failure, formatter, lints, changed documentation | Fix before requesting approval. |
| Merge candidate | Locked Windows/Linux workspace, strict C, package smoke, contract and feature matrix | Hold affected target. Record exact failing test and build. |
| Nightly, proposed where absent | Bounded fuzzing, fault injection, sanitizer runs, repeated races, memory and packaging checks | Keep seven consecutive results for B6. Preserve each failed run. |
| Release candidate | Independent cold builds, application journeys, hardware, matched load, soak, recovery and operator acceptance for selected scope | Require separate target decisions. Never count a missing lab as a pass. |

**Failure handling.** Preserve the first failure and seed. Determine whether it is product, test, environment or unknown. Record owner, impact, reproducer and expiry. Follow the [flake policy](../performance/MEASUREMENT_LEDGER_2026-12-20.md) with a maximum 14-day quarantine. A quarantine cannot waive an in-scope severe defect. Finish with the original test, adjacent tests, affected matrix and a reviewer-signed evidence link.

---

LLIR engineering handbook · [1](01-research-and-decisions.md) · [2](02-system-architecture.md) · [3](03-engineering-principles.md) · [4](04-implementation-roadmap.md) · **5** · [6](06-performance-and-reliability.md) · [7](07-release-and-operations.md) · [Documentation index](../README.md)
