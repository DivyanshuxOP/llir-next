# LLIR ecosystem roadmap

[Next release plan](strategy/LLIR_NEXT.md) · [Language comparison](strategy/COMPARISON.md) · [Open gates](strategy/GATES.csv)

**Recommended first release** — Ship a verified native compiler and CLI package for Windows and Linux x86_64. Qualify the single-node web stack separately. Develop desktop as the next complete application experience. Keep device, bot, compute and research releases independent so one unavailable platform cannot stall the rest.

[Sortable engineering backlog](LLIR_ECOSYSTEM_BACKLOG.csv) · [Existing release tracker](LLIR_EXECUTION_BACKLOG.csv) · [Production gates](LLIR_PRODUCTION_GAMEPLAN.md) · [Product direction](LLIR_PRODUCT_ROADMAP.md) · [Maturity rubric](LLIR_5_OF_5_PROGRAM.md)

## What is already built

The current release tracker records **30 Review, 2 Planned, 0 Passed**. Earlier evidence below describes the indicated revisions. Review means some evidence exists. The old tracker remains authoritative for its 32 decisions. The 160 rows below break down unfinished work and proposed extensions. They overlap those decisions and should never be added together as 192 independent features. Reuse verified work by linking matching evidence, including the exact revision. Never reimplement a working feature simply to close a row.

| Existing evidence | Remaining decision |
|---|---|
| Windows and WSL suites recorded, BOM fix and installed CLI exercise, Windows archive rehearsal | Reconcile follow-ups, two cold CI runs per host, strict generated C and independent signed-package pilot |
| Enum, Variant, Match, StrBuf, ByteAt, Chr and FSumInts present | Stabilize their edge behavior, interoperability and upgrade contracts |
| 64 MiB integer fixture reports 165.23 to 5.06 MiB peak, about 32.7×. Standalone C source reportedly shrank 569 to 238 KiB | Reproduce with matched controls. Distinguish heap, total peak, generated source, native binary and archive bytes |
| Five web suites and disposable 40-write/40-read exercise recorded | Mixed-route load, actual TLS proxy, fresh-host restore, rollback and independent approval |
| Desktop packaging 2/2, mock Discord 10/10, Android host suites 19/19 | Interactive frame trace, authorized live guild, verified installed ABI v2 and two physical devices |
| 30 task fixtures pass reference checks | Current local D2 prompt discloses expected output and grading executes generated binaries directly. Fix both before spending API budget or interpreting scores |

## Delivery sequence

These are planning windows for two full-time engineers with part-time operator and independent reviewer support. The first year prioritizes release and complete sample applications. Later windows are options, with no promised completion date for all 160 tasks. Assign actual people and dates after two weeks of measured throughput. Limit each engineer to one active implementation, reserve one day per week for review and regressions and move unfinished prerequisites forward before expanding scope.

| Earliest window | Engineer A | Engineer B | Exit decision |
|---|---|---|---|
| Days 1–5 | REL01, LANG01, inventory missing release inputs | OPS01, SEC01, MEM01, collect service evidence | Exact candidate, known gaps, named owners and booked external resources |
| Weeks 2–4 | Clean CI, installed CLI, compiler parity and docs | Failure injection, capability checks, resource counters | Reproducible baseline and release-blocker list |
| Weeks 5–8 | Package verification, installer rollback, test matrix | Concurrency, isolation, storage and networking limits | Core candidate ready for independent review |
| Weeks 9–12 | Seven-day compiler pilot, CLI reference app | Service staging, database recovery, measured load | Separate decisions on C1 and web pilot readiness |
| Months 4–6 | Desktop traces, focus, layout and data app | Web contracts, operator drill and opt-in pilot | Demonstrable desktop app and W5 decision if all prerequisites pass |
| Months 7–9 | Package locks, FFI consumer and editor work | Android hardware or Discord integration depending on access | One verified external consumer and one platform decision |
| Months 10–12 | Evaluate authoring and close documentation gaps | Compute profiling and remaining device/integration qualification | Review measured adoption and select next investment |
| Months 13–18+ | Finish selected extensions and migration support | Maintain stable targets and time-box one approved experiment | Retain only demonstrated improvements with owners |

**First ten working days.** Day 1 freeze public inputs and record the candidate diff. Day 2 reproduce builds on clean runners. Day 3 compile the standalone capability matrix. Day 4 install archives outside the repository. Day 5 agree baseline measurements and record any lost soak evidence. Day 6 reproduce the highest-risk ownership failure. Day 7 run storage and cancellation cases. Day 8 audit grading isolation and revise evaluation specs. Day 9 rehearse a failed upgrade. Day 10 review defects, estimate remaining work in engineer-days and schedule independent checks. If evidence is incomplete, keep the relevant gate open.

## Release decisions and success measures

| Decision | Evidence required in addition to existing gates | Stop condition |
|---|---|---|
| Core C1 | REL07, QA07, SEC07, DOC05, signed archives and compatible CLI samples | Any open in-scope P1/P2, missing artifact identity or unrecoverable upgrade |
| Web W5 | C1, D2, D3, W1–W4, OPS07 and scoped operator approval before pilot, OPS08 before widening | Incorrect response, lost write, failed readiness, access violation or repeated budget breach |
| Desktop X3 | DESK08, install and removal, editor and data recovery walkthrough | Unusable input, lost edits, missing fallback or unexplained memory growth |
| Discord X1 and native packages X2 | BOT06 and FFI07 respectively, each reviewed independently | Unapproved remote side effects, duplicate actions or incompatible dependency |
| Android X4/X5 | AND08 with installed identity, physical coverage and measured limits | Stale ABI, lifecycle failure or missing required hardware |
| Editor X6 and experiments X7 | DEV08 for evaluated tooling. FUT07 before choosing a research investment | Leaked answers, invalid isolation or unfunded maintenance |

**Performance protocol.** Freeze build flags, workload hashes, source and binary digests, quotas, generator placement, toolchains and environment. Start with A/A calibration, two warmups and ten balanced pairs per target. Validate outputs first. Report distributions, raw samples and paired 95% intervals. Repeat noisy runs on isolated hosts. Block reproducible critical regressions above 5% and never average away a failing platform. Time, memory, cost per successful task and source tokens stay separate. The 100× proposal concerns temporary bytes on one equivalent workload. A zero counter alone cannot establish a ratio or universal speedup.

**Web budget.** Use the [approved pilot profile](release/A3_PILOT_LOAD_PROFILE_TEMPLATE.md). The two-client loopback churn run can measure endurance. It cannot establish mixed-route capacity. Require 24 hours of evidence, post-drain retained RSS within 5% of first stable hour and no continuing growth. If the log lacks historical samples, repeat with flushed timestamped output and durable interval records. Freeze route proportions before testing JSON, forms, SQLite, static content and health. Use 16 clients, two workers, up to 256 MiB of data, 100 requests/s steady and 150 requests/s for 30 minutes. Require p50/p95/p99 at most 5/20/50 ms, peak RSS at most 32 MiB, CPU at most 0.5 ms per request, zero incorrect responses and under 0.1% overload 503s. Report dropped and late requests independently.

**Recovery.** On a fresh isolated host restore a synthetic database with known write sequence. Measure at most 15 minutes of data loss and 10 minutes to restored service. Verify integrity and reconcile acknowledged writes. Stop expansion immediately on correctness failure or after two consecutive five-minute windows beyond approved limits. Drain the single writer, preserve evidence, revert binary and config, verify compatible schema, restore in isolation if needed and reopen only after probes pass.

**Proposed additional budgets.** For desktop, declare a reference machine and 60 Hz scene before tuning. Target p95 frame time at most 16.7 ms and p99 at most 33.3 ms during active interaction, plus no continuing handle growth after idle. For mobile, agree latency, loss, battery and memory ceilings per hardware tier before the trial. For compute, freeze error tolerances and compare full elapsed time including transfers. No unset budget can earn a pass.

## How to use the backlog

Each section lists a suggested lead, a repository entry point and related original gate IDs. Related gates identify where evidence belongs. Only the **Needs** column defines dependencies among new tasks. A dash means no internal predecessor. Check external requirements separately. P0 protects release or evidence integrity, P1 completes the primary product, P2 expands optional modules and P3 requires an investment decision. Priorities do not override prerequisites.

Each row begins as Proposed. Move through Active, Review and Verified, or record Blocked or Deferred with reason and review date. Attach a reproducer, smallest change, negative test, target matrix, revision, raw result and independent decision. For new public features also require docs, runnable example, opt-in footprint comparison and rollback. A valid negative experiment can close a research row without shipping its prototype.

**External dependencies.** Schedule clean CI hosts, independent review and a staging operator early. Reserve two physical Android devices including API 37+ and the intended architecture coverage. Obtain separate authorization for live guild actions, model spend and traffic changes. Never place credentials, service data or private logs in the tracker. D2 needs a pinned endpoint and approved cost cap. Device shortages leave mobile experimental. Staging shortages leave W5 pending. Neither justifies bypassing the gate.

## 1. Release engineering

Release lead · [.github/workflows/ci.yml](../.github/workflows/ci.yml) · Related gates C1

| ID | Priority | Needs | Deliverable | Acceptance evidence |
|---|---|---|---|---|
| REL01 | P0 | - | Reconcile candidate with A1 inventory | List changes since 9fbf723 including standalone net fix and local scripts. Rebuild manifest from reviewed inputs and resolve every missing file |
| REL02 | P0 | REL01 | Replay A2 on clean runners | Two cache-free green runs per OS with locked dependencies, tool versions, skips and logs attached |
| REL03 | P0 | REL02 | Test installed compiler outside checkout | Both formats import std modules in Unicode paths on clean Windows and Linux. Missing tools give actionable errors |
| REL04 | P0 | REL02 | Separate build from promotion | Fail one OS job deliberately in rehearsal. Neither archive becomes public |
| REL05 | P0 | REL04 | Bind package identity to source | Verify signatures, dependency bill, license files and hashes. Modified archive and mismatched metadata fail before install |
| REL06 | P0 | REL03 REL05 | Exercise installer lifecycle | Interrupt install and upgrade, roll back and uninstall. User data and unrelated PATH entries survive |
| REL07 | P0 | REL06 SEC07 QA07 | Pilot the exact release bytes | Two independent users across both targets install, build and roll back over seven days. No unresolved P1 or P2 |
| REL08 | P1 | REL07 DOC05 | Publish support and recovery record | Reviewer checks versions, exclusions, previous download and incident owner against the tested digests before separate publication approval |

## 2. Language and compiler

Compiler lead · [crates/llirc/src/codegen](../crates/llirc/src/codegen) · Related gates B1 B2 B3

| ID | Priority | Needs | Deliverable | Acceptance evidence |
|---|---|---|---|---|
| LANG01 | P0 | - | Freeze Enum and Match semantics | Nested variants, missing arms, duplicate tags and payload type errors have fixtures in both syntaxes |
| LANG02 | P0 | - | Specify numeric operations | Boundary integer overflow, division, float conversion and negative values agree across fast and release builds |
| LANG03 | P1 | - | Define string and byte behavior | ByteAt, Chr and StrBuf agree on empty input, UTF-8, invalid indices and lifetime after reset |
| LANG04 | P1 | - | Stabilize Result propagation | Nested Try and ignored errors produce consistent values or diagnostic IDs with exact spans |
| LANG05 | P1 | LANG01 LANG03 | Extend dual-source conversion | Round-trip comments, escapes, BOM, imports and nested patterns. Failed conversion preserves destination |
| LANG06 | P1 | LANG02 LANG04 | Trace native lowering | Map generated C failures to original source lines across imports. Compare thin and standalone results |
| LANG07 | P1 | LANG05 LANG06 | Test compatible upgrades | Run previous supported examples against new compiler. Every breaking change has migration guidance and version decision |
| LANG08 | P3 | LANG07 | Propose generics only from repeated code | Document three real duplication cases, inference rules and code-size budget. Reject proposal if existing forms suffice |

## 3. Memory and concurrency

Runtime lead · [crates/llirc/src/rt/rt_threads.c](../crates/llirc/src/rt/rt_threads.c) · Related gates B4 B5

| ID | Priority | Needs | Deliverable | Acceptance evidence |
|---|---|---|---|---|
| MEM01 | P0 | - | Audit escaping values | Trace arena to task, request to worker and foreign to owned transfers. Each edge has a lifetime test |
| MEM02 | P0 | MEM01 | Inject allocation failures by site | For every exercised allocation fail once and assert defined error, stable output and released partial state |
| MEM03 | P0 | - | Specify channel closure | Blocked senders and receivers wake on close. Buffered values drain in order and double close is defined |
| MEM04 | P0 | MEM03 | Add cancellation deadlines | Nested tasks stop within documented grace interval and release resources even when cancelled during I/O |
| MEM05 | P0 | MEM03 | Bound queue pressure | At capacity, reject or backpressure producers without unbounded memory or starving control tasks |
| MEM06 | P0 | MEM04 MEM05 | Rehearse deterministic races | Use barriers for enqueue versus shutdown and borrow versus release. Run 100 repetitions on each target with watchdogs |
| MEM07 | P0 | MEM02 MEM06 | Measure post-burst retention | Track live bytes, slab capacity, RSS and handles separately. Repeated drain cycles reach a stable plateau |
| MEM08 | P1 | MEM07 PERF01 | Tune scheduling only on evidence | Compare one and multiple workers under mixed jobs. Keep changes only with repeatable tail or CPU benefit and unchanged ordering |

## 4. Security and containment

Security lead · [docs/security](../docs/security) · Related gates B7

| ID | Priority | Needs | Deliverable | Acceptance evidence |
|---|---|---|---|---|
| SEC01 | P0 | - | Assign trust boundaries | List owners, disclosure contact and update path for compiler inputs, native libraries, services and generated programs |
| SEC02 | P0 | SEC01 | Prove capability separation | Exercise every permission alone and denied. Standalone net links without permitting filesystem, process or database operations |
| SEC03 | P0 | SEC02 | Verify filesystem boundaries | Temporary fixtures cover symlinks, Windows junctions, temporary files and denied writes. No writes outside test root |
| SEC04 | P0 | SEC01 | Review dependency provenance | Record pinned or system version policy, licenses and maintainers. Rehearse an urgent library update |
| SEC05 | P0 | SEC01 | Define untrusted evaluation isolation | Use disposable offline workers with no secrets, read-only toolchain, bounded CPU, memory, output, processes and time |
| SEC06 | P0 | SEC05 | Validate evaluator isolation | A harmless fixture cannot read host markers, inherit API credentials, access external network or leave child processes |
| SEC07 | P0 | SEC03 SEC04 MEM06 | Obtain independent review | Review enabled and denied cases, package inputs and FFI ownership. Close high-severity issues and retain regression evidence |
| SEC08 | P1 | SEC07 | Practice security response | Rehearse private report triage, affected-version identification, patched build and user guidance with a synthetic issue |

## 5. Testing and fault injection

Quality lead · [crates/llirc/tests](../crates/llirc/tests) · Related gates B5 B6

| ID | Priority | Needs | Deliverable | Acceptance evidence |
|---|---|---|---|---|
| QA01 | P0 | - | Index stable contracts | Every documented form maps to executable positive and boundary cases. Missing mappings fail CI |
| QA02 | P0 | - | Harden llirc test discovery | Stable test order, Unicode paths, filters, empty suites and failing exit codes covered in text and JSON |
| QA03 | P0 | QA02 | Bound test execution | Hung tests terminate with named diagnostics. Temporary state is isolated per case and parallel runs agree |
| QA04 | P0 | QA01 LANG05 | Compare compiler modes | Run same corpus through both syntaxes, fast, optimized and standalone C. Compare outputs and diagnostic categories |
| QA05 | P0 | - | Inject storage failures | Simulate full disk, short write, interrupted rename and failed flush. Existing output remains recoverable |
| QA06 | P0 | QA03 QA04 | Run nightly corpus replay | Seven consecutive scheduled runs with seeds, sanitizer logs, minimized failures and no unexplained crash or hang |
| QA07 | P0 | QA05 QA06 MEM06 | Reproduce release checks independently | Fresh worker repeats strict C11, sanitizer jobs, concurrency stress and package smoke. No unreviewed skips |
| QA08 | P1 | QA07 | Set flake policy | Every intermittent failure gets a reproducer, owner and expiry. Gate cannot pass by rerunning until green |

## 6. Compiler and runtime efficiency

Performance lead · [scripts/benchmark_runtime_f1.py](../scripts/benchmark_runtime_f1.py) · Related gates A4 P1 P2 P3 P4

| ID | Priority | Needs | Deliverable | Acceptance evidence |
|---|---|---|---|---|
| PERF01 | P0 | - | Calibrate benchmark controls | Independent replay on both systems. Record hashes, flags, CPU constraints, empty control and no-change variance |
| PERF02 | P1 | PERF01 SEC02 | Profile standalone C footprint | Separate generated source bytes, native archive size and executable size across none, net, SQLite and UI profiles |
| PERF03 | P0 | PERF02 | Reduce cold build time | Profile C parse versus lowering on 1k_real and large files. Accept lean header only at 20% cold win with parity |
| PERF04 | P0 | PERF01 | Recheck streaming FSumInts | Verify signed boundaries, malformed tokens, partial reads and 64 KiB splits against oracle. Report 64 MiB peak and heap separately |
| PERF05 | P1 | PERF04 | Test 100× temporary-byte hypothesis | Measure materializing versus streaming with identical semantics. Require at most 1% temporary bytes and validated counters. Report zero below resolution honestly |
| PERF06 | P1 | PERF01 | Reduce JSON and split allocations | Measure bytes copied and allocation count. Target 25% fewer allocations with unchanged malformed-input behavior |
| PERF07 | P1 | PERF01 NET05 | Test named HTTP savings | Compare same offered load and route mix. Target 15% less CPU per success and 20% lower peak RSS within tail budget |
| PERF08 | P2 | PERF03 PERF05 PERF06 PERF07 | Publish measurement ledger | Retain negative results, raw samples, intervals, OS differences and decisions. Reject claims unsupported by measurements |

## 7. CLI and standard library

Library lead · [std/cli/args.llir](../std/cli/args.llir) · Related gates B8

| ID | Priority | Needs | Deliverable | Acceptance evidence |
|---|---|---|---|---|
| CLI01 | P1 | - | Define argument parsing | Repeated flags, missing values, positional separator and Unicode paths produce stable values or usage errors |
| CLI02 | P1 | - | Standardize process output | Golden tests separate stdout, stderr and exit codes. Pipes work without terminal colors |
| CLI03 | P1 | CLI02 | Add bounded streaming I/O | Large redirected input processes incrementally. Broken pipes and cancellation terminate cleanly |
| CLI04 | P1 | CLI01 | Normalize paths and config | Document precedence of flags, environment, project and defaults. Test Windows drives and Linux relative roots |
| CLI05 | P1 | - | Cover structured data helpers | JSON, CSV and regex modules reject malformed or excessive input predictably. Round-trip representative valid data |
| CLI06 | P1 | - | Define time and environment APIs | Use monotonic time for elapsed measurements. Missing optional variables and denied access are distinguishable |
| CLI07 | P1 | CLI03 CLI04 CLI05 | Build a reference log analyzer | Filter large JSON lines, aggregate counts and emit deterministic output from both formats without loading whole file |
| CLI08 | P1 | CLI07 REL03 | Distribute the CLI sample | Install outside checkout, process golden inputs offline and compare memory, startup and executable size to baseline |

## 8. HTTP and real-time networking

Network lead · [crates/llirc/src/rt/rt_net_sql.c](../crates/llirc/src/rt/rt_net_sql.c) · Related gates W2 P2

| ID | Priority | Needs | Deliverable | Acceptance evidence |
|---|---|---|---|---|
| NET01 | P0 | - | Specify server limits | Document header, body, connection, idle and request budgets. Limit violations return defined outcomes and release slots |
| NET02 | P0 | NET01 | Test dispatch parity | Compare event and worker handlers with fast path on and off. Headers, IDs and bodies agree for mixed routes |
| NET03 | P1 | - | Manage client connections | Exercise reuse, timeout, cancellation and retry budgets. Non-idempotent writes are never silently repeated |
| NET04 | P1 | NET01 | Harden stream lifecycle | SSE reconnect, slow consumers, fragmented WebSocket messages and close frames release buffers within bounds |
| NET05 | P0 | NET02 MEM05 | Measure saturation curves | Compare fresh and persistent connections at fixed arrival rates on both platforms. Report queue depth and recovery after overload |
| NET06 | P1 | NET03 | Verify TLS operations | Staging verifies hostname validation, renewal and clear failure on invalid trust configuration. Capture sanitized evidence |
| NET07 | P0 | NET04 NET05 | Drain without losing work | During shutdown stop admission, finish accepted writes and close stalled clients by deadline. Verify durable counts |
| NET08 | P1 | NET06 NET07 | Publish operating envelope | Report tested concurrency and body sizes, timeouts, CPU, latency and memory for each supported serving mode |

## 9. SQLite and persistence

Data lead · [std/sqlite.llir](../std/sqlite.llir) · Related gates W4

| ID | Priority | Needs | Deliverable | Acceptance evidence |
|---|---|---|---|---|
| DB01 | P1 | - | Define connection ownership | Repeated open, reuse, failure and close tests show stable descriptors and no cross-worker misuse |
| DB02 | P0 | DB01 | Expose typed parameter binding | Nulls, Unicode, large integers and binary values round-trip. User data stays separate from SQL text |
| DB03 | P0 | DB02 | Wrap transactions and savepoints | Nested failure rolls back only intended changes. Cancelled transaction releases locks |
| DB04 | P1 | DB03 | Add versioned migrations | Apply twice, interrupt midway and restart. Old binary reads additive schema through rollback window |
| DB05 | P0 | DB03 | Bound contention | Concurrent read and write mix reports busy time, retries and checkpoint cost without duplicate commits |
| DB06 | P0 | DB04 DB05 | Prove restore on fresh host | Use synthetic writes and online snapshot. Verify integrity, schema, rows and acknowledged sequence against timed recovery limits |
| DB07 | P2 | DB02 | Prototype typed query helpers | Compare three real starter queries against bound SQL. Keep only if fewer errors without hidden allocations or query changes |
| DB08 | P3 | DB06 FFI05 | Evaluate second database adapter | Require two users, owner and compatibility plan. Compare transactions and packaging before accepting a new driver |

## 10. SSR, HTMX and API framework

Web lead · [std/web](../std/web) · Related gates W1 W2 W3 W4 W5

| ID | Priority | Needs | Deliverable | Acceptance evidence |
|---|---|---|---|---|
| WEB01 | P1 | - | Stabilize current starter contracts | Golden page, form, redirect, JSON, static and error fixtures pass with JavaScript enabled and disabled |
| WEB02 | P1 | WEB01 | Design router composition | Typed parameters, nested groups, conflicts and middleware ordering tested including short-circuit cleanup |
| WEB03 | P1 | WEB01 | Define component rendering | Escaped text and attributes by default. Trusted markup requires explicit API. HTMX fragments match full page content |
| WEB04 | P1 | WEB02 | Build session adapter | Test login, logout, rotation, expiry, CSRF and authorization denial with synthetic identities and established providers |
| WEB05 | P1 | WEB02 | Generate API contracts | Validate request sizes and types. Generated OpenAPI describes actual response codes and validation errors |
| WEB06 | P1 | DB03 MEM04 | Connect durable background jobs | Persist job IDs and retry budgets. Restart during processing leaves one durable effect per logical operation |
| WEB07 | P1 | WEB03 WEB04 WEB05 DB04 | Ship an issue tracker reference app | Use SSR and HTMX, migrations, sessions and JSON API. Verify keyboard-only flow and concurrent edits |
| WEB08 | P1 | WEB07 NET05 | Measure and version framework | Compare bare and equivalent framework routes. Require at most 5% throughput loss and p99 increase with unused modules absent |

## 11. Observability and recovery

Operator · [scripts/staging_exercise.py](../scripts/staging_exercise.py) · Related gates A3 P2 W2 W3 W4 W5

| ID | Priority | Needs | Deliverable | Acceptance evidence |
|---|---|---|---|---|
| OPS01 | P0 | - | Capture churn evidence | Record server and harness digests, complete duration, success count, final summary, RSS and descriptor history. Missing intervals remain unknown |
| OPS02 | P0 | - | Add bounded telemetry | Use std/log and std/metrics with request IDs, bounded labels, queue depth, latency, errors and backup age. Verify no secrets in samples |
| OPS03 | P0 | OPS02 NET05 | Run A3 steady and burst trials | Replay frozen mixed workload against exact candidate. Record every budget below with generator headroom |
| OPS04 | P0 | NET06 OPS02 | Exercise real proxy staging | Use authorized isolated routing. Verify forwarded headers, certificate rotation, readiness, secret rotation and restart with external probes |
| OPS05 | P0 | OPS02 | Validate alert delivery | Simulate service unready and overdue backup. Named operator receives and resolves each alarm with timestamps |
| OPS06 | P0 | DB06 OPS04 | Test cutover and rollback | Drain single writer, switch binary, fail readiness and revert. Reconcile acknowledged writes before reopening |
| OPS07 | P0 | OPS01 OPS03 OPS05 OPS06 REL07 | Approve limited service pilot | Independent reviewer checks soak, A3, TLS, recovery and exact artifact before any opt-in traffic |
| OPS08 | P1 | OPS07 | Operate a full peak cycle | Record incident log, resource drift and recovery. Expand only after explicit service approval and repeat monthly restore drill |

## 12. Desktop UI and SDL3

Desktop lead · [std/ui.llir](../std/ui.llir) · Related gates X3

| ID | Priority | Needs | Deliverable | Acceptance evidence |
|---|---|---|---|---|
| DESK01 | P1 | - | Record interactive baseline | Trace 30 minutes of typing, scrolling, resizing and idle on Windows and Linux. Capture p95, p99, CPU, RSS and handles |
| DESK02 | P1 | DESK01 | Specify layout and scaling | Rows, columns, constraints and clipping pass small-window and high-DPI snapshots without hidden actions |
| DESK03 | P1 | DESK02 | Define widget state and focus | Stable IDs preserve edits across redraw. Tab order, shortcuts, selection, paste and input method composition work |
| DESK04 | P1 | DESK02 | Virtualize large lists | Scroll 100k rows with draw calls proportional to visible rows. Selection survives recycling and filtering |
| DESK05 | P1 | DESK03 | Build accessible component catalog | Demonstrate themes, labels, dialogs, focus and contrast. Verify assistive technology paths or declare unsupported gaps |
| DESK06 | P2 | DESK04 | Add optional motion and charts | Plot sampled metrics with reduced motion preference. Paused view stops frame churn and releases temporary buffers |
| DESK07 | P1 | DESK04 DESK05 DB03 | Package a notes and search app | Combine local SQLite, file dialogs, autosave and crash recovery. Retain edits across update and interrupted save |
| DESK08 | P1 | DESK07 REL06 | Qualify desktop release | Repeat baseline on packaged app with GPU and fallback. Verify missing-library guidance, no leaks and frame budgets |

## 13. Android application framework

Mobile lead · [templates/android](../templates/android) · Related gates X4 X5

| ID | Priority | Needs | Deliverable | Acceptance evidence |
|---|---|---|---|---|
| AND01 | P2 | - | Prove ABI v2 on hardware | Rebuild compiler, generated C, JNI and APK. Match installed digest and device-reported ABI after clean install |
| AND02 | P2 | AND01 | Stress lifecycle | Rotate, background, recreate and kill process during active work. No stale callbacks or leaked handles |
| AND03 | P2 | AND02 | Test permissions and storage | Grant, deny and revoke on each intended API including 37+. Verify recovery and persistence after restart |
| AND04 | P2 | AND03 | Qualify offline discovery | Two physical devices discover, select, disconnect and rejoin without stale peers. Record resolution failures |
| AND05 | P2 | AND04 | Measure push-to-talk | Transmit both ways with interruptions and packet loss. Report end-to-end delay, loss, battery, memory and audio shutdown |
| AND06 | P2 | AND02 | Design reusable screen state | Prototype navigation, retained state and incremental redraw. Compare bridge traffic and restore behavior to existing template |
| AND07 | P2 | AND05 AND06 | Package a field demo | Fresh install and upgrade across two intended architectures and API levels. Validate notification, background and recovery behavior |
| AND08 | P2 | AND07 | Decide supported subset | List exact devices, versions, known gaps and owner. Retain experimental label for every unverified combination |

## 14. Discord integrations

Integration lead · [std/discord.llir](../std/discord.llir) · Related gates X1

| ID | Priority | Needs | Deliverable | Acceptance evidence |
|---|---|---|---|---|
| BOT01 | P2 | - | Extend mock Gateway suite | Heartbeat timeout, reconnect, resume, duplicate events and invalid session transitions have deterministic traces |
| BOT02 | P2 | - | Define command registry | Validate duplicate names, typed options and handler errors offline. Registration diff is previewable before authorization |
| BOT03 | P2 | BOT02 | Add event routing and policy | Test least intents, unauthorized commands, mention defaults and event filtering with synthetic accounts |
| BOT04 | P2 | BOT01 | Centralize REST scheduling | Honor retry deadlines and global limits. Test bounded queues and no duplicate writes after uncertain completion |
| BOT05 | P2 | BOT03 DB03 | Persist minimal bot state | Restore event cursor and idempotency records after crash. Exclude credentials and private message content |
| BOT06 | P2 | BOT04 BOT05 | Run authorized private smoke | In a designated test guild verify connect, command, response, reconnect and shutdown. Retain redacted outcomes |
| BOT07 | P2 | BOT06 REL06 | Package bot template | Fresh install uses documented intents and fails closed without required configuration. Operator can revert version |
| BOT08 | P3 | BOT07 | Assess plugins, sharding and voice independently | Require measured need, ownership and lifecycle plan per extension. Keep optional modules outside single-shard defaults |

## 15. GPU compute and graphics

Compute lead · [crates/llirc/src/rt/rt_gpu.c](../crates/llirc/src/rt/rt_gpu.c) · Related gates X7

| ID | Priority | Needs | Deliverable | Acceptance evidence |
|---|---|---|---|---|
| GPU01 | P2 | - | Build CPU reference suite | Vector and matrix operations compare against fixed reference with preregistered precision tolerances and shape checks |
| GPU02 | P2 | GPU01 | Verify fallback | Missing OpenCL, unsupported device and initialization failure run documented CPU behavior with clear diagnostics |
| GPU03 | P2 | GPU02 | Profile transfer and dispatch | Measure warmup, copies, kernel execution and full wall time across sizes. Report CPU crossover by device |
| GPU04 | P2 | GPU03 MEM01 | Prototype reusable buffers | Repeated operations avoid redundant copies. Allocation failure and device loss release all buffers |
| GPU05 | P2 | GPU04 | Measure batching and SIMD | Compare scalar, SIMD and GPU with identical inputs. Keep faster path only within numeric tolerances |
| GPU06 | P2 | DESK01 | Profile SDL rendering separately | Track draw calls, atlas rebuilds, texture memory and frame pacing in dashboard. Check screenshot equivalence |
| GPU07 | P3 | GPU03 FFI05 FUT01 | Trial optional inference adapter | Use an established runtime and small licensed fixture only after demand review. Record cold start, memory, output parity and link cost |
| GPU08 | P3 | GPU05 GPU06 | Publish device support table | Identify tested drivers, fallback, precision and performance ranges. Exclude unsupported combinations from claims |

## 16. Native integrations

Interop lead · [examples/ffi_pinned_adapter](../examples/ffi_pinned_adapter) · Related gates X2

| ID | Priority | Needs | Deliverable | Acceptance evidence |
|---|---|---|---|---|
| FFI01 | P1 | - | Specify ABI layout | Record width, alignment, string ownership and calling convention. C and LLIR fixtures agree on every field |
| FFI02 | P1 | FFI01 MEM01 | Verify borrow and release | Concurrent calls, double release and stale handles cannot access released resources under sanitizers |
| FFI03 | P2 | FFI02 | Define callback boundaries | Foreign callbacks dispatch onto documented thread and stop before unloading. Cancellation drains outstanding work |
| FFI04 | P1 | FFI01 SEC02 | Test library discovery | Missing, incompatible and disabled library produce stable diagnostics. Unused integrations require no native dependency |
| FFI05 | P0 | FFI03 FFI04 | Rebuild pinned adapter independently | Two clean machines verify lock and ABI, rebuild offline after fetch and run migration against prior release |
| FFI06 | P2 | FFI05 | Generate binding metadata | Validate one header subset against handwritten bindings. Unsupported layouts require explicit adapter |
| FFI07 | P2 | FFI05 | Run external consumer pilot | Independent project loads adapter, handles failure and upgrades from previous version using only public instructions |
| FFI08 | P2 | FFI07 SEC04 | Accept maintained module | Assign upstream update owner and version policy. Verify license, package delta and removal path before support |

## 17. Packages and distribution

Package lead · [crates/llirc/src/manifest.rs](../crates/llirc/src/manifest.rs) · Related gates X2 C1

| ID | Priority | Needs | Deliverable | Acceptance evidence |
|---|---|---|---|---|
| PKG01 | P1 | - | Document resolver behavior | Cover relative imports, duplicate names, cycles and deterministic ordering in llir.toml and llir.lock |
| PKG02 | P1 | PKG01 | Validate reproducible locks | Change direct and transitive inputs. Frozen mode fails with precise mismatch and never rewrites lock silently |
| PKG03 | P1 | PKG02 | Provide offline dependency cache | Empty cache gives missing-item list. Warm offline rebuild checks digests and rejects partial artifacts |
| PKG04 | P1 | PKG02 PERF02 | Separate optional features | Minimal app has no unused SDL, GPU or database links. Emit feature and binary-size report per package |
| PKG05 | P1 | PKG03 | Support local workspaces | Build two apps sharing a module. Test changed dependency propagation and conflicting versions |
| PKG06 | P2 | PKG04 CLI07 WEB01 DESK01 | Ship verified starter templates | Generate CLI, web and desktop projects from versioned templates. Refuse overwrite and test clean build for each |
| PKG07 | P2 | PKG05 FFI07 | Exercise ecosystem migration | Upgrade an independent consumer across compatible and breaking changes. Document pinning and reversal |
| PKG08 | P3 | PKG07 | Decide registry investment | Require multiple independent maintainers, moderation and recovery plans. Prefer pinned sources until operating cost is justified |

## 18. Editor and agent authoring

Tooling lead · [crates/llirc/src/lsp.rs](../crates/llirc/src/lsp.rs) · Related gates D1 D2 X6

| ID | Priority | Needs | Deliverable | Acceptance evidence |
|---|---|---|---|---|
| DEV01 | P0 | - | Remove oracle leakage from D2 | Replace expected-output prompts with behavioral specs. Hidden variants reject constant answers and pass reference implementations |
| DEV02 | P0 | SEC06 | Separate API from execution | Keep credentials in caller only. Run compilation and execution inside validated disposable workers, never directly on developer host |
| DEV03 | P0 | DEV01 DEV02 | Validate scoring and resume | Synthetic failures cover timeouts, malformed replies and interrupted logs. Reject duplicate IDs or mismatched model, prompt or corpus |
| DEV04 | P1 | DEV03 | Run blinded evaluation after approval | Pin model, budget and tools. Record 30 tasks × two formats × three trials, first pass, repairs, tokens, time and safety outcomes |
| DEV05 | P1 | DEV04 | Fix cross-import navigation | Compare std and relative definition jumps, rename conflicts and stale diagnostics against CLI in both formats |
| DEV06 | P1 | DEV04 | Add safe diagnostic actions | Prioritize measured failures. Test arity, unused Result and capability hints. Never silently grant permissions |
| DEV07 | P1 | DEV04 LANG05 | Preview dual syntax and refresh | Unsaved edits update preview without rewriting files. Debounced rebuild ignores stale output and survives conversion failure |
| DEV08 | P1 | DEV05 DEV06 DEV07 | Repeat held-out evaluation | Report solved tasks in two of three trials per format, median repair cost and failures by group. Target 27 of 30 per format and zero accepted unsafe answers |

## 19. Documentation and onboarding

Docs lead · [docs/CAPABILITY_MANIFEST.json](../docs/CAPABILITY_MANIFEST.json) · Related gates D3

| ID | Priority | Needs | Deliverable | Acceptance evidence |
|---|---|---|---|---|
| DOC01 | P0 | - | Expand capability inventory | Map each public framework to source, example, owner, API status, platform coverage and separate operating approval |
| DOC02 | P1 | DOC01 | Synchronize all published surfaces | CI flags inconsistent capability statements in site, docs, offline bundle, examples and agent skill |
| DOC03 | P0 | REL03 | Test installation journeys | New reader installs, compiles both syntaxes and resolves missing compiler or dependency from instructions alone |
| DOC04 | P1 | DOC02 | Complete accessibility walkthrough | Record keyboard navigation, focus, zoom, contrast and narrow layouts. Fix inaccessible controls and retest |
| DOC05 | P1 | DOC03 DOC04 | Publish migration and recovery guides | Second reader upgrades, rolls back and uninstalls from the documented commands. Every limitation links to evidence |
| DOC06 | P1 | DOC01 | Build example gallery | For each supported framework include minimal app, full example, capabilities, outputs, clean teardown and OS matrix |
| DOC07 | P1 | DOC06 | Continuously run snippets | Compile executable samples in both formats and check links. Explicitly mark hardware-dependent and illustrative snippets |
| DOC08 | P2 | DOC05 DOC07 | Review claims quarterly | Archive stale measurements. Require current revision and environment for claims and flag missing owners |

## 20. Research and platform decisions

Architecture lead · [docs/release/X6_X7_FOLLOW_ON_BRIEF_2026-12-19.md](../docs/release/X6_X7_FOLLOW_ON_BRIEF_2026-12-19.md) · Related gates X7

| ID | Priority | Needs | Deliverable | Acceptance evidence |
|---|---|---|---|---|
| FUT01 | P3 | - | Rank proposals from real requests | Require two consumers, accountable maintainer, measurable gap, package budget and reversible experiment for any funded prototype |
| FUT02 | P3 | FUT01 | Assess Wasm portability | Map runtime dependencies, linear memory, imports and browser event requirements. Estimate minimal module and parity corpus |
| FUT03 | P3 | FUT01 | Assess iOS feasibility | Identify Apple tooling, physical lab, lifecycle, distribution and ownership gaps. Record go or defer decision |
| FUT04 | P3 | FUT01 PERF03 | Assess alternate code generation | Use current phase timings to compare expected gain with C11 maintenance and compatibility cost |
| FUT05 | P3 | FUT01 LANG07 | Scope self-hosting research | Map parser and AST requirements against current Enum and Match. Require bootstrap reproducibility before migration |
| FUT06 | P3 | FUT01 GPU03 | Assess rendering and inference demand | Separate 2D rendering, 3D and inference workloads. Require full application measurements and CPU fallback costs |
| FUT07 | P3 | FUT02 FUT03 FUT04 FUT05 FUT06 | Select at most one experiment | Score value, hardware access, staffing and ongoing support. Set time limit and reject all if evidence is insufficient |
| FUT08 | P3 | FUT07 | Close the experiment | Publish comparison, distribution test, parity gaps and remove or retain decision. No default integration without separate release review |
