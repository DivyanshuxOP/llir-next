# 4. Implementation roadmap from current tree to release

[Next release plan](../strategy/LLIR_NEXT.md) · [Language comparison](../strategy/COMPARISON.md) · [Open gates](../strategy/GATES.csv)

Use the [160-task CSV](../LLIR_ECOSYSTEM_BACKLOG.csv) for individual changes and the [32-gate CSV](../LLIR_EXECUTION_BACKLOG.csv) for release decisions. The [ecosystem plan](../LLIR_ECOSYSTEM_ROADMAP.md) defines internal dependencies. Related release IDs indicate which decisions consume the evidence. They do not make every extension a prerequisite for the compiler.

## First review meeting

1. Choose a release lead, a runtime owner, an operator and an independent reviewer. One person may own several areas. A change author cannot supply their own independent approval.
2. Freeze the source candidate. Keep the scratch directory, private state and unrelated benchmark edits outside the manifest. Explicitly identify whether local installer and CI changes are included. Record the actual source digest, compiler hashes and target matrix.
3. Validate both CSV headers, row widths, unique IDs, dependency existence and cycles. Run `python scripts/check_strategy.py` to validate the action queue against both ledgers. Preserve the prior text in a reviewed diff.
4. Separate outstanding work into local changes, lab work, hosted CI, operator actions and independent decisions. Book equipment and reviewers while implementation proceeds. Record what was requested and when to check again.
5. For every Review row, compare each clause of Acceptance evidence against the actual artifact. A task number alone is insufficient if another person cannot retrieve the run. Split mixed verdicts into proven and open clauses in Decision.

## Delivery order

These are recommended work sequences. Reforecast from completed changes every two weeks. The time windows in the existing roadmap assume two engineers plus reviewer and operator availability. Progress is controlled by evidence.

| Stage | Production IDs | Main work | Move forward when |
|---|---|---|---|
| 0. Reconstruct | A1, A2, A3, A4 | Inventory inputs, cold CI, operating envelope, measurement controls | A second person can rebuild and replay one fixture. Missing external evidence is explicitly scheduled. |
| 1. Correctness | B1, B2, B3, B4, B5, B6, B7, B8 | Language contracts, ownership, deterministic races, storage failures, security and installed CLI | Critical behavior has positive and negative evidence across supported targets. |
| 2. Efficiency | P1, P2, P3, P4 | Instrument, calibrate, measure, optimize and rerun | Raw measurements support each retained change. Rejected experiments are documented. |
| 3. Core distribution | C1, D3 | Signed candidate, clean install, upgrade, rollback, user documentation and pilot | Independent acceptance of the exact compiler packages. |
| 4. Authoring | D1, D2, X6 | Hidden evaluation, isolation, editor improvements and held-out repeat | Pinned protocol, complete attempts and safety review are available. Start isolation work during stage 1. |
| 5. Web | W1, W2, W3, W4, W5 | Framework parity, mixed traffic, real staging, restore and pilot | The operator approves the tested service envelope under guide 7. |
| 6. Optional product releases | X1, X2, X3, X4, X5, X7 | Discord, external adapter, desktop, mobile and research selection | Each surface has an explicit independent support decision. |

## Workstream playbooks

Each row covers suffixes 01 through 08 inclusive. Follow the CSV's individual Needs column before assigning a row. Begin with the existing implementation, reproduce its evidence and fill missing behavior. A successful component test does not automatically qualify its consumer.

| IDs | Sequence and deliverable | Evidence that determines the decision |
|---|---|---|
| REL01–08 | Isolate source → repeat hosted builds → package offline → verify identities → rehearse interruption and rollback → pilot → publish recovery record | Both supported systems, same candidate bytes, verified previous release and no publication from a failed matrix. |
| LANG01–08 | Freeze Enum, Match, arithmetic, byte and Result semantics. Expand dual-source, lowering and migration fixtures. Keep generics deferred under LANG08. | Stable values and diagnostics, older projects still build, explicit migration for any incompatible change. |
| MEM01–08 | Trace resource escapes → force allocation failures → specify close/cancel/queue behavior → run races → measure drain → tune scheduling | 100 deterministic repetitions per target, no stuck waiter, balanced ownership and separate retention metrics. |
| SEC01–08 | Assign boundaries → audit allowed and denied capabilities → review paths and updates → prove offline evaluation → independent review → response drill | Named maintainers and disclosure channel, redacted review, closed critical issues and replayable fixes. |
| QA01–08 | Map contracts → stabilize discovery and timeouts → compare modes → inject storage failure → replay nightly → verify independently → track flakes | No missing tests or silent skips. Seven scheduled nightly records and expiring quarantine entries. |
| PERF01–08 | Establish controls → attribute cost → correct the streaming measurement → profile JSON and HTTP → publish wins and losses | Comparable samples, budgets agreed before execution, no unsupported 100× claim. |
| CLI01–08 | Test arguments, streams, paths, data and clocks through the [log analyzer](../../examples/log_analyzer). Package outside the repository. | Deterministic outputs and exit codes, bounded memory on large input, declared dependencies only. |
| NET01–08 | Freeze parser limits → compare route handlers → test client and stream lifecycle → load sweep → TLS and shutdown → report envelope | Correct payloads and headers, finite queueing, safe retry behavior and no stranded sockets. |
| DB01–08 | Prove binding and ownership → exercise savepoints → migrate and downgrade → contention → fresh-host restore → query helper review | Integrity, sequence reconciliation and recovery objectives. A second driver stays deferred under DB08. |
| WEB01–08 | Check routers and rendering → sessions and permissions → schema validation → crash-safe jobs → [issue tracker](../../examples/issue_tracker) → compare against bare route | Full-page and fragment parity, denial cases, persisted effects, non-JS path and measured cost. |
| OPS01–08 | Collect full soak log → instrument → A3 test → isolated proxy → alert drill → recovery → limited pilot → peak-cycle review | Operator timeline, alert receipt, recovery evidence and signed expansion decision. |
| DESK01–08 | Baseline → scaling and focus → virtual lists → accessible catalog → optional charts → packaged notes and search → repeat baseline | Keyboard, assistive technology, visual comparisons, frame distributions and recovered edits on both systems. |
| AND01–08 | Verify installed ABI → lifecycle → permissions → two-device discovery and audio → state restoration → package → support table | Device and APK identity, two intended architectures, API 36 and 37+ coverage, interruption and battery records. |
| BOT01–08 | Mock reconnect → command registry and authorization → bounded REST → persisted state → authorized guild smoke → template → optional scope decision | Redacted session trace, no duplicate action and documented single-shard limits. Keep BOT08 extensions deferred. |
| GPU01–08 | CPU reference → missing-device fallback → transfer profile → buffer reuse → batching → SDL trace → optional inference decision → hardware matrix | Device/driver identity, precision, lifecycle and full end-to-end comparison. Explicitly defer unsupported integrations. |
| FFI01–08 | Confirm layout and handle lifetime → drain callbacks → library discovery → two clean machines → validate bindings → independent consumer → assign owner | Load failure is controlled. No callback outlives its library. Migration and removal work with pinned versions. |
| PKG01–08 | Resolve imports → frozen lock → offline cache → inspect feature footprint → workspaces → templates → version reversal → registry decision | Cold and warm behavior, transitive drift rejection and reproducible old-version restore. Keep PKG08 deferred. |
| DEV01–08 | Blind tasks → isolate execution → test scoring and restart → run evaluation → improve editor → repeat on held-out tasks | Distinct task variants, full attempt accounting and measured repair cost. Earlier editor patches cannot prove evaluation gains. |
| DOC01–08 | Map capabilities → sync surfaces → independent installation → accessibility testing → migration and gallery → check snippets → quarterly review | Fresh reader succeeds on both systems, every claim linked and inaccessible controls corrected or documented. |
| FUT01–08 | Revisit demand for Wasm, iOS, alternative codegen, self-hosting and compute. Record selection and closure separately. | Current ADR selects zero experiments. Request a scope decision for FUT08 if none is selected. Never invent a prototype comparison. |

## First three change sets

**A. Correctness and measurement.** Assign LANG02, PERF04 and PERF05 to the compiler/runtime owners. Freeze overflow behavior, add failing signed boundary cases, correct both finalization paths, verify across modes and replace assumed temporary bytes with measured values. Retain the old JSON unmodified. Deliver a contract test and a new evidence report.

**B. Installation and promotion.** Assign REL02–06 to the release lead. Re-run the interrupted source-to-archive rehearsal in a fresh directory with a real compiler. Include an embedded standard module, both source formats, one damaged archive, interrupted replacement and rollback. The local native stub tests establish installer behavior only. Run a failed OS matrix rehearsal with publication disabled and retain the full job graph.

**C. Service integrity.** Assign WEB06, DB06 and OPS01–06 to the service team. Reproduce a worker stop after claim, verify stale completion rejection, capture the complete churn result and rehearse the actual five-route mix. Interrupt a migration during a disposable restore and compare acknowledgements before seeking W5.

A and B can proceed independently until candidate freeze. C can run on synthetic data while the core pilot is scheduled. Rebuild and retest any consumer whose shared source changed.

## Tracking and completion

Keep the existing column names. In the ecosystem file use **Proposed → Active → Review → Verified**, or document **Blocked**, **Deferred** or **Excluded** with owner and reconsideration trigger. The production file uses **Planned → Active → Review → Passed**. Preserve stronger existing conditions. A reviewed exclusion can close a scope question but cannot satisfy a mandatory technical dependency.

At each review publish four counts per target: accepted applicable rows, pending review, open implementation, and externally dependent work. Report exclusions separately. Treat these as disjoint groups by placing each pending row in its first unresolved category. A release is ready only if its mandatory conditions pass, regardless of counts.

For handoff record the last known-good revision, candidate, changed files, failed or skipped commands, next reproducible action, external owner and due date. Link the actual output. Do not leave a locally cached executable as the only proof.

---

LLIR engineering handbook · [1](01-research-and-decisions.md) · [2](02-system-architecture.md) · [3](03-engineering-principles.md) · **4** · [5](05-testing-handbook.md) · [6](06-performance-and-reliability.md) · [7](07-release-and-operations.md) · [Documentation index](../README.md)
