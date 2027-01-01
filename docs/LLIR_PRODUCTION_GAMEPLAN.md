# LLIR production roadmap and execution backlog

[Next release plan](strategy/LLIR_NEXT.md) · [Language comparison](strategy/COMPARISON.md) · [Open gates](strategy/GATES.csv)

**Decision proposed for the next release** — Qualify the Windows and Linux x86_64 compiler, installed CLI and standard modules first. Qualify the single-node web starter independently on a named host. Keep Discord, desktop, GPU and Android decisions separate. A failed shared runtime check blocks every consumer using that path.

The first useful release should let someone install LLIR on a blank machine, edit either syntax, ship a file-processing CLI, and upgrade or revert it without a source checkout. The second should let an operator run and recover a SQLite-backed web service under a documented load. Preserve C11, the two source formats and optional native adapters through both releases.

Use this document for sequencing, the [CSV](LLIR_EXECUTION_BACKLOG.csv) to assign work, the [product roadmap](LLIR_PRODUCT_ROADMAP.md) for M1–M8 scope and the [maturity program](LLIR_5_OF_5_PROGRAM.md) for scoring. This plan changes no support status. Existing stricter gates still apply. All dates relative to kickoff, staffing, new budgets and targets are planning assumptions.

## What the evidence changes

| Observation | Next decision |
|---|---|
| The [handoff](superpowers/plans/2026-12-18-llir-5-of-5-handoff.md) records Windows and WSL passes. The local tree at planning time has extensive changes beyond b2266a8, including runtime modules, tests and scripts. | Reconstruct a complete candidate from reviewed inputs. A checkout of that commit alone cannot stand in for this tree. |
| [CI](../.github/workflows/ci.yml) already runs locked tests, selected sanitizer cases and archive smoke tests. The Windows archive smoke compiles a print statement. | Test actual imports and both syntaxes outside the repository. Exercise packaging before tagging and verify the same bytes reach users. |
| The [newer HTTP report](performance/open-loop-linux-2026-12-19-resp-header.md) includes source and compiler hashes on a dirty tree. LLIR served 4,500 validated requests at 300 offered requests/s, p99 2.143 ms and peak 2,816 KiB on that WSL fixture. | Reuse schema 2. Reproduce from a clean revision and find sustained capacity on the deployment target. Short fixed-rate results cannot establish it. |
| [F9](performance/f9-task-corpus-2026-12-18.md) lists three tasks. The product gate requires at least 30. | Add 27 distinct tasks and measure actual task completion separately from source length. |
| The [manifest](CAPABILITY_MANIFEST.json) lists W1–W5 as supported. The [web phase](LLIR_WEB_FRAMEWORK_PHASE.md) and [readiness matrix](RELEASE_READINESS_MATRIX.md) leave release evidence open. | Distinguish API availability, packaged verification and live operating approval on the site and in release notes. |
| The [Android decision](ANDROID_SUPPORT_DECISION.md) and handoff distinguish the device probe from ABI v2 validation. | Invalidate stale outputs, prove the installed module identity, then spend time on multi-device coverage. |

## Sequence and capacity

Assume two full-time engineers, one on compiler/release and one on runtime/services, with scheduled independent review and operator time. Roles below identify responsibility, not assigned people. Limit each engineer to one active implementation plus review. Reserve every fifth day for regressions and evidence. Reforecast after week 2 using completed tickets. With one engineer, serialize the two columns and keep the gates. Book staging and device access in week 1.

| Window | Compiler and release | Runtime and services | Decision |
|---|---|---|---|
| Days 1–5 | Inventory, isolate candidate, reproduce CI | Freeze fixtures and service limits, identify operators | Can another person build and measure it? |
| Weeks 2–4 | Language matrix, diagnostics, installed CLI | Ownership, failure paths, measurement controls | Freeze contracts and baseline |
| Weeks 5–8 | Compatibility, packaging, task corpus | Soak, containment, first optimization trials | Cut core candidate if all core gates pass |
| Weeks 9–12 | Core pilot, editor and agent evaluation | Web contracts, load, restore and TLS staging | Separate core release and web candidate decisions |
| Weeks 13–16 | Upgrade support, docs and feedback | Web pilot and optional Discord smoke | Approve only observed operating envelopes |
| Months 5–6 | External module and desktop application | Second optimization cycle and Android device lab | Promote each proven integration separately |
| Months 7–12 | Editor and ecosystem expansion | Android decision, rendering and backend experiments | Fund extensions based on adoption and evidence |

**First five days.** Day 1 assign owners and reviewers, list public inputs and freeze scope. Day 2 build from an isolated snapshot and log missing files. Day 3 run the installed import probe and add a failing regression for any gap. Day 4 capture paired controls and agree limits before tuning. Day 5 have a second person reproduce the build and one benchmark, publish the internal gap list and schedule the first review. If reproduction fails, fix that before optimization.

## Work packages

Each row is an assignable outcome. Split implementation into a reproducer, smallest fix and independent verification. Keep existing passing implementations when the evidence satisfies the row. Dependencies refer to completed rows. A dash means ready to start. Record results in the tracker. Core requires C1, web requires W5 and extensions require their own decision.

| ID | Window | Owner | Needs | Work and location | Acceptance evidence |
|---|---|---|---|---|---|
| A1 | W1 | Release | - | Inventory tracked, modified and untracked inputs. Review ignore rules, history, licensing and distribution allowlist. Exclude private state, credentials, build caches and local databases. | Reviewed file manifest, clean isolated source revision, lockfile and source digest. No missing includes or private inputs. |
| A2 | W1 | Release | A1 | Replay .github/workflows/ci.yml on fresh Windows and native Ubuntu runners. Record OS, compiler, linker, SDK, optional libraries, skipped cases and exact commands. | Both locked builds and suites green twice from empty caches. Explain every skip and require the jobs on release changes. |
| A3 | W1 | Operator | - | Select pilot host, expected peak rate, route mix, concurrency, data size, CPU, RSS ceiling, response deadlines and recovery objectives. Reserve proxy and test accounts. | Written load profile and named responder, rollback owner and reviewer. Unset limits block web qualification. |
| A4 | W2 | Performance | A2 | Extend scripts/benchmark_apps.py, benchmark_compiler_f1.py and benchmark_runtime_f1.py with the provenance fields used in benchmark_open_loop_linux.py. | One validator rejects missing hashes, wrong output, unlabelled dirty builds and incomplete samples. Independent replay of one fixture per family. |
| B1 | W2 | Language | A2 | Map every stable form in LLIR_V1_LANGUAGE_REFERENCE.md to LANGUAGE_COMPATIBILITY_MATRIX.md. Cover scope, numeric boundaries, imports, shadowing, evaluation order, errors and capability checks. | Every supported form has positive, negative where applicable and boundary fixtures with expected values or diagnostic codes. CI detects unmapped additions. |
| B2 | W3 | Language | B1 | In crates/llir-syntax exercise parse, format, convert and reparse for both formats. Compare normalized trees, comments per conversion protocol, paths, UTF-8 spans and no-clobber behavior. | Idempotent formatting, equivalent results on supported round trips, explicit refusal of lossy cases and unchanged destination on error. |
| B3 | W4 | Compiler | B2 | Compare check, run, fast, release, thin and standalone C outputs across representative imports, Result propagation, loops, closures where supported and optional modules. Test lsp.rs against CLI diagnostics. | Same stdout, exit status and documented diagnostics. Generated C passes strict warnings on each declared toolchain. Retain minimized differential failures. |
| B4 | W2–4 | Runtime | A2 | Map scratch, arena, promoted values, task captures, FFI borrows and releases in crates/llirc/src/rt and codegen. Check ownership before metadata reads. Synchronize runtime headers and implementations. | Lifetime table and tests for reset, escaping values, failed allocation, stale handles, double release and shutdown. No sanitizer findings on exercised paths. |
| B5 | W4–5 | Runtime | B4 | Inject allocation, short I/O, disk-full, cancellation and disconnect failures. Use barriers to reproduce queue saturation, shutdown during work and repeated start/stop. | Bounded completion, correct error, no lost acknowledged writes, all handles accounted for. Repeat race cases 100 times per platform with watchdogs. |
| B6 | W5 | Quality | B3,B5 | Extend fuzz/ and crates/llirc/tests with bounded parser, formatter, lowering and runtime input corpora. Run short deterministic replay on PRs and longer scheduled sanitizer jobs. | Minimize and retain each failure, log seeds and duration. Seven consecutive nightly runs with no unresolved crash, hang or sanitizer error in scope. |
| B7 | W5–6 | Security | B3,B5 | Document trust boundaries for build inputs, imports, FFI, filesystem, process, network and package paths. Test denied and allowed operations. Review dependency inventory and disclosure process. | Independent review, named update owner per dependency, no unresolved high-impact finding. Document OS isolation required for untrusted programs. |
| B8 | W4–6 | Release | B3 | Package a real CLI using std/cli, files, JSON, errors and locked imports. Exercise spaces, non-ASCII paths, offline rebuild, incompatible lock, missing dependency, read-only input and interrupted output. | Install outside checkout with clean PATH plus declared tools, compile both formats, match golden output and exit codes, preserve old output on failure. Verify unused dependencies stay absent. |
| P1 | W4–5 | Performance | A4,B4 | Add opt-in allocation, copy, slab, retained capacity, queue depth and worker counters. Measure empty program and idle service controls. | Counters reconcile with known fixtures. Record overhead with counters off and on. Use uninstrumented builds for headline time. |
| P2 | W5–7 | Performance | P1,B5 | Run the matrix below with scripts/stress_http_churn.py and paired harnesses. Include idle, ramp, steady state, burst, recovery and shutdown. | Raw samples, checksums, peak and retained memory, capacity curves, 24-hour soak and regression verdict per target. Stop at the first correctness failure. |
| P3 | W6–8 | Compiler | P1,B3 | Profile check and build phases. Trial import reuse keyed by content, flags, target and compiler only if parsing dominates. Test transitive edits, deletes, cycles and stale cache recovery. | Compare cold and warm timings and memory. Reject stale results. Retain implementation only under the experiment rules below. |
| P4 | W7–12 | Runtime | P2 | Trial streaming reductions, buffer reuse, lazy slabs and bounded idle trimming one at a time. Profile worker handoff before tuning fast paths. | Publish paired wins and losses per fixture. Require parity on error handling, ordering and lifetime. Revert neutral complexity. |
| C1 | W8–10 | Release | B6,B7,B8,P2,D3 | Build immutable candidate, inventory dependencies and licenses, generate provenance, checksums and signatures. Test download verification, corrupted archive rejection, fresh install, upgrade, downgrade and uninstall on both targets. | Independent operator completes core pilot and release checklist below. Only promote tested bytes. Any merged optimization must rerun affected gates. |
| D1 | W5–8 | Tooling | B2 | Expand scripts/f9_task_corpus.py to five tasks each in CLI, conversion, debugging, data, concurrency and web. Include existing three, hidden assertions and paired broken inputs. | 30 versioned tasks. Each has reference output, test oracle, time limit, capability budget and expected failure location. |
| D2 | W9–10 | Quality | D1,B3 | Compare compact and readable sources on the same tasks with pinned model, prompt, tools, independent fresh sessions and three trials each. Track repair turns, tokens, elapsed time and unsafe output. | 180 attempts including failures. Report first-pass and repaired success by group, cost per solved task and examples. Proposed floor 27/30 tasks solved in at least two trials per format and zero accepted unsafe solutions. |
| D3 | W7–8 | Docs | B8 | Align docs/CAPABILITY_MANIFEST.json, LLIR_CAPABILITY_INVENTORY.md, website, offline bundle and skill. Test keyboard navigation, contrast, narrow screens and all install, repair and removal instructions. | Clean docs checks plus independent walkthrough on both systems. State experimental limits and link raw benchmark records. |
| W1 | W6–8 | Web | B5 | Map std/web and both starters to W1–W5 contracts. Cover escaping, form limits, CSRF, cookies, session expiry, cache rules, static roots, SQLite contention, streaming cancellation and non-JS fallback. | End-to-end route matrix covers success, invalid input and recovery. Unsupported features explicitly excluded. No sensitive values in errors or logs. |
| W2 | W9–10 | Runtime | W1,P2,A3 | Match bare and framework routes, then run JSON, form, SQLite, static, proxy TLS and mixed load. Exercise slow clients, saturated queues, disconnects and graceful drain. | Record minimal unused-import cost, starter size and working set. Pass web budgets below. All acknowledged writes reconcile after restart. |
| W3 | W10–11 | Operator | W2,B7 | Repeat scripts/staging_exercise.py on disposable data, then exercise real proxy TLS, trusted forwarding, certificate renewal, secret rotation, readiness failure and process restart on isolated staging. | Redacted external probes, certificate and header checks, log samples, alerts and recovery timeline reviewed by a second person. |
| W4 | W11–12 | Operator | W3 | Snapshot database, restore to a fresh host, verify schema, row counts and checksums. Test backward-compatible migration, failed upgrade and previous binary against restored data. | Timed restore meets approved data-loss and downtime limits. List every write since snapshot and replay or reconcile it before reopening. |
| W5 | W13–16 | Release | C1,D2,D3,W4 | Close LLIR_WEB_FRAMEWORK_PHASE.md and web rows of RELEASE_READINESS_MATRIX.md on exact candidate. Pilot with opt-in traffic and rollback procedure below. | Operator and reviewer sign the tested host, workload, limits and release digest. Update service guide and publish only supported scope. |
| X1 | W13–16 | Integrations | C1,B7 | Exercise std/discord.llir with mock rate limits, reconnect, resume, duplicate events and shutdown. Arrange authorized private test-guild smoke separately. | Redacted live REST and single-shard Gateway evidence, least intents, bounded retries, no duplicate action. Keep live support pending without access. |
| X2 | M5 | Library | C1 | Use examples/ffi_pinned_adapter and one independent consumer to verify locked resolution, offline cache, ABI changes, error ownership, optional linking and deprecation notices. | Rebuild on two clean machines, reject mismatched pins, demonstrate previous-version migration. Defer registry until multiple maintainers need distribution. |
| X3 | M5–6 | Desktop | C1 | Extend examples/m5_desktop.llir and scripts/package_app.py with an editable data app. Test keyboard, focus, scaling, clipboard, missing SDL, GPU fallback, save and recovery. | Clean packaged launch on Windows and Linux, 30-minute interaction trace, frame p95/p99, startup, RSS and resource cleanup within preregistered budgets. |
| X4 | M5–6 | Android | B4,B7 | Rebuild compiler, generated C, JNI and APK from clean inputs. Check runtime ABI v2 identity against APK digest using scripts/verify_android_a9.py plus device logs. Exercise lifecycle and permission changes. | Fresh install, relaunch, recreation, revoke, background and shutdown pass. Any ABI mismatch stops testing and invalidates cached evidence. |
| X5 | M7–9 | Android | X4 | Cover API 36 and 37+ and two intended architectures on physical hardware. Exercise two-device offline discovery, selection, PTT both ways, packet loss, reconnect and process death. | Record device/build IDs, latency, battery, memory and permission results against frozen limits. Update ANDROID_SUPPORT_DECISION.md with supported subset or retain experimental status. |
| X6 | M7–9 | Tooling | D2,X2 | Build editor improvements from the five most frequent task failures. Start with diagnostics, navigation and safe fixes. Repeat blinded tasks and interview pilot users. | Fewer failed tasks or lower median repair cost with no accuracy loss. Record migrations and remove ineffective features. |
| X7 | M10–12 | Architecture | X3,X6 | Rank browser/Wasm, iOS, additional backend and GPU work by recurring user demand, measured bottleneck, maintainer capacity and packaging cost. Prototype at most one in isolation. | Require two real consumers, one owner, parity suite, size and speed comparison, distribution path and written stop decision before integration. |

**Scheduling detail.** X1 also needs an authorized test guild. X4 can proceed without web deployment if separate staffing exists. Optional experiments never delay a passing release unless their code enters the candidate. If a prerequisite slips, move dependent work with it.

## Efficiency program

The [runtime plan](RUNTIME_EFFICIENCY_PLAN.md) reports a Windows word-count change from 7.14 to 0.06 MiB **incremental** peak working set, about 119× using rounded figures. Total peak fell from 12.04 to 4.96 MiB (2.43×), elapsed time from 16.38 to 6.94 ms (2.36×). A small difference between two noisy peaks can inflate the ratio. Preserve this optimization and retest it before quoting it.

**100× experiment.** Freeze a second fixture before running. Use a 64 MiB delimited integer input, fixed seed, checksum and malformed, empty, overflow and boundary variants. Compare materialize-then-sum against a single-pass reduction with identical numeric and error semantics. Count temporary heap bytes including arena backing allocations, excluding identical input and final result. Target candidate bytes at most 1% of baseline. Also report whole-process peak, CPU, elapsed time and bytes copied. If baseline is zero or below instrument resolution, report absolute counts only. If candidate measures zero, report the measurement limit and avoid division by zero. Never multiply unrelated gains. Missing this stretch goal leaves an experiment open.

| Workload | First improvement target | Decision guard |
|---|---|---|
| Small CLI, imported starter, large dependency graph | 20% lower median warm check time on the large graph | Cold build, peak RSS, binary size and diagnostics protected |
| Word count, split/sum and JSON encode/decode | Reconfirm at least 50% lower incremental word-count peak vs materializing control. Cut hotspot allocations 25%. Pursue 4× lower transient memory on a named fixture for maturity review. | Preserve exact results, errors and total process peak. Keep the 4× memory score open until agreed metric is demonstrated. |
| HTTP with response headers, mixed fast and worker routes | 15% lower CPU/success on one frozen workload and 20% lower mixed peak RSS vs own baseline | No throughput loss or drops at approved rate. p95 and p99 within 5%. No blocking work on inline path. |
| Framework vs bare route, same response | At most 5% throughput loss and 5% p99 increase | Unused imports leave minimal server unchanged. Measure incremental RSS and bytes separately. |
| SQLite writes and reads, TLS, static and slow clients | Sustain 1.5× expected peak for 30 minutes within approved budget | No wrong responses. Overload above capacity gives bounded rejection, no silent loss and recovery to normal limits within five minutes. |

### Measurement and rejection rules

1. Record source tree, binary and fixture hashes, exact build flags, toolchains, OS, CPU affinity, RAM, power settings, client placement, seed and commands. Freeze before/after pairs per platform. Include the previous release and a no-change A/A control. Keep competitor results separate.
2. Run cold and warm separately. Start with two warmups and ten alternating, order-balanced pairs per configuration, 15 for word count. Use one CPU and normal allocation, fresh and persistent connections, open-loop offered demand and closed-loop concurrency. Check that the generator has spare capacity.
3. Validate counts, status, bodies, request IDs, output hashes and durable effects. Report offered, completed, late, failed and dropped separately. Include per-run median, p95, p99, CPU per success, peak RSS, post-drain retained bytes and confidence intervals across pairs. Require at least 10,000 requests per scored latency configuration.
4. For lower-is-better metrics compute paired candidate/baseline ratios. Use a paired bootstrap 95% interval on the median ratio. Require the upper bound to meet the target for a claimed win. Reverse the ratio for throughput loss checks or directly require candidate throughput at least 95% of control where a 5% loss is allowed. If noise crosses a decision boundary, repeat on an isolated runner. Keep inconclusive changes out of defaults.
5. Block any reproducible critical regression above 5%, unexpected capability, incorrect result, crash or unbounded growth. For the soak, sample every 10 seconds for 24 hours with hourly bursts. Compare equal-load post-drain windows after warmup. Require peak below the frozen ceiling, final-hour median retained bytes within 5% of first stable hour and no continuing upward trend. Investigate allocator retention separately from live allocations.
6. Store raw JSON, environment, summary, negative results and reviewer decision under a versioned evidence location. Link from docs/performance. Rebaseline only on an approved release or documented hardware change. Never silently replace the control.

## Release and recovery procedure

### Reproduce the source checks

Run from a clean candidate on both supported hosts using the prerequisites in CI. Use python3 where appropriate. Stop on each failure. These commands cover the common checks. Also run platform-specific sanitizer, strict C, installer and archive jobs in the workflow.

```sh
python scripts/build_llir_docs_bundle.py --check
python scripts/check_docs_consistency.py
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked -- --test-threads=4
cargo build --release --locked --bin llirc
```

### Release checklist

- [ ] Assign one accountable person and one independent reviewer per gate. Record release version under the [compatibility policy](ECOSYSTEM_AND_SEMVER_POLICY.md), source digest, artifact hashes, supported modules, exclusions, migration notes and previous known-good version.
- [ ] Rehearse packaging without publishing. Separate build, verify and promotion in CI. Bind approval to immutable artifacts from both OS jobs so a partial matrix cannot publish. Verify signature and checksums from a clean client. Keep previous installers available.
- [ ] Close all in-scope P1/P2 defects. Treat silent miscompilation, data loss, boundary violations and startup failure as immediate stops. Treat reproducible supported-workload crashes, serious regressions and broken upgrades as release blockers. Give lesser defects a named owner, workaround and due date.
- [ ] For core, have two pilot users on different operating systems install, compile, run and roll back the CLI without maintainer intervention. Observe for seven days. Confirm problem reports include version, target, minimal input and sanitized logs.
- [ ] For web, approve numeric p99, error, resource, recovery time and data-loss limits in A3. Expose request volume, status, latency, queue depth, active workers, RSS, SQLite busy time, restart count and backup age. Verify alerts reach the assigned responder.
- [ ] Pilot on a separate staging copy first. For a single writable SQLite service, drain and switch one writer at a time. Start with an opt-in cohort, observe one peak cycle, then expand after review. Keep schema changes additive through the rollback window.
- [ ] Stop immediately on wrong output, access violation, data mismatch or failed readiness. Stop expansion after two consecutive five-minute windows outside the approved service limits. Drain, preserve logs and database, revert binary and configuration, verify schema compatibility and run read/write probes. If incompatible, restore to isolated storage and reconcile new writes before switching. Record actual recovery time and lost writes.
- [ ] Record approve, hold or exclude per surface. Update [rollout guide](SERVICE_ROLLOUT_GUIDE.md), readiness matrix, release notes, docs and site together. Reopen evidence affected by any source, dependency, flag, packaging or environment change.

### Operating rhythm

Daily during pilot, review defects, incidents and budget breaches. Weekly, review the critical path and one measured experiment. Monthly, repeat clean installs, review dependencies and triage user reports. Each quarter, rehearse restore and rollback and reconsider support for unmaintained platforms. For an incident, preserve a minimal reproducer, add a failing regression test, fix on the affected supported line, repeat affected gates and issue a verified replacement.

**Tracker conventions.** The CSV starts with planned work only. Assign names and dates at kickoff. Use Planned, Active, Blocked, Review, Passed or Excluded. Exclusion requires a public scope change and cannot satisfy a required dependency. A passed row needs an evidence link, tested revision, reviewer, date and result. Keep operator secrets and private logs outside the repository. A score changes only after review against the full maturity rubric.
