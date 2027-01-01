# LLIR next release and language strategy

Decision memo · 21 December 2026 · baseline `ab954ae` plus local experiments

**Make it cheaper to get a correct, reviewable native program from an agent.** A maintainer should be able to inspect the readable version, see which resources it touches, reproduce a failure and roll back the exact build. Measure cost per **accepted task**. A shorter wrong solution saves nothing.

[Three-language scorecard](COMPARISON.md) · [Rattle internals](RATTLE_INTERNALS.md) · [Action queue](GATES.csv) · [Release tracker](../LLIR_EXECUTION_BACKLOG.csv) · [Engineering tracker](../LLIR_ECOSYSTEM_BACKLOG.csv)

## How to use this plan

The queue links 21 Proposed items to their release decisions. X5 is the only Planned decision among 32. The other 31 are in Review. Of 160 engineering rows, 138 are in Review and LANG08 is Excluded. Review means evidence is ready for assessment. Each release still requires its own acceptance decision.

D2 and DEV04 met the [frozen v2 benchmark](../audit/d2-antigravity-v2-skill-full.md) target. LLIR passed 88/90 attempts and solved 30/30 tasks in at least two trials each. LLH passed 87/90 and solved 29/30. All five compiler failures passed [separate targeted retests](../audit/d2-antigravity-v2-five-retest.md) with the updated skill and a newer CLI. The full score remains 175/180. DEV08 still requires a fresh held-out set and matched control.

The near-term deliverable is an **unsigned internal evaluation build**. Signing remains deferred by owner decision. Preserve the checksums, native inventory, license and provenance work. The existing C1 promotion rule still requires signatures. Keep REL05 and C1 open and hold all dependent promotions. Run disposable rehearsals meanwhile. Never label a rehearsal as the seven-day release pilot. Replacing bytes invalidates digest-specific evidence.

In the queue, Needs lists prerequisite engineering tasks. Related release gates lists decisions that consume the evidence. Overlap refers to L1–L5 below and identifies opportunities to share work. It adds no prerequisites. Review rows can still have unmet dependencies, including AND04 after AND03 and DEV05–07 after DEV04. Recheck these before relying on them.

Refresh the action queue whenever a tracker changes. Run `python scripts/check_strategy.py` from the repository root to detect stale mappings, missing gates and dependency cycles.

## First ten working days

Proposed timeboxes start when work begins. External waits extend them. Roles describe responsibility and do not imply anyone has agreed to review.

| When | Owner | Deliverable and decision |
|---|---|---|
| Day 1 | Release lead | A1–A4. Enumerate tracked and local candidate inputs, separate scratch and private material, pin lockfile and compiler hashes. Compare the two earlier green CI revisions to the chosen tree. Rebuild twice on clean Windows and native Ubuntu before reusing results. Record skips and obtain one independent benchmark replay. |
| Days 1–2 | Quality lead | Freeze D1 and a hidden split before anyone tunes prompts. Audit the [D2 runner](../../scripts/run_d2_eval.py) with the [evaluation protocol](COMPARISON.md#evaluation-protocol). Reserve independent reviewers, two rebuild machines and pilot users in parallel. No API spend or pilot outreach is authorized by this plan. |
| Days 2–4 | Compiler and runtime | Recheck B1–B8 boundaries and P1–P4 measurements. Start with contract fixtures below. Reproduce any suspected arithmetic or ownership defect on the chosen revision. Keep the baseline frozen and put repairs on a separate candidate. |
| Days 3–5 | Operator | Prepare isolated NET06 and OPS04–06 drills. Freeze A3 route proportions, real receiver and rollback owner. Use the existing staging work as rehearsal evidence only. |
| Days 5–7 | Security and interop | Record the owner's RC2 waiver for SEC07. Automated security checks still apply. Deliver the FFI05 offline bundle and capture independent results. |
| Days 8–10 | Tooling and release | Review the D2 compiler failures involving reserved names and collection declarations. Freeze a disjoint DEV08 evaluation and matched control before measuring repair cost. |

## Language work tied to release evidence

Follow the [memory safety and performance plan](MEMORY_SAFETY_PLAN.md) for the next L2 iteration, starting with StrBuf identity tracking and an unchanged-code comparison.

The initial implementations are in 08df6ed, 4548c5d, 2cf46ba and 8d943dc. A Windows recheck at 26f2bf9 with local changes passed nine tests across the L1/L2, L3, LSP and M5 CLI suites. The remaining work below extends that baseline.

- L1 has [three contract records](l1_contracts.json) and [dual-format tests](../../crates/llirc/tests/l1_l2_strategy_tests.rs).
- L2 reports direct and transitive effects and unknown native edges. Static handle counts cannot distinguish releasing one handle twice from correctly releasing two handles. Track identities through branches and callback handoffs before making stronger claims.
- L3 has [shared diagnostic codes and manual next actions](../../crates/llirc/tests/l3_diagnostics_tests.rs). Held-out repair cost remains unmeasured.
- L4 local installer checks were reported in the handoff. Skipped signature tests and same-host FFI rehearsals leave independent release evidence open.

The following acceptance targets remain in force. Keep the C11 backend, both syntaxes, existing capability defaults and runtime checks. Start with tests and reports. Do not add syntax until fixtures prove a need.

| Work | Implementation sequence | Acceptance and stop rule |
|---|---|---|
| L1 · Observable contracts · B1 B2 B3 D1 | Create a fixture record with ID, inputs, capability budget, precondition, possible results, observable effects and error code. Start with ByteAt at end of input, stale StrBuf after free, and Result propagation on division by zero. Map each to existing semantics before setting expectations. Generate paired compact/readable fixtures and compare normalized trees and spans. | Check empty, valid, boundary and invalid cases in both formats. Compare fast, default, thin and emitted C where supported. Preserve destination on failed conversion. Minimize any disagreement. Keep contracts in fixtures if authors cannot read them or if the checker changes semantics. |
| L2 · Effects and lifetimes · B4 B5 B7 SEC07 FFI05 AND02 DESK08 | Extend existing memory inspection with per-function direct and imported effects, call sites and unknown native edges. Trace owned, borrowed, promoted and released values. Include callback lifetime, thread handoff and cleanup for each handle. | Fixtures cover recursive imports, denied capabilities, stale use, double release, reset, callback after shutdown and cancellation. Run sanitizers on supported targets. Unknown effects stay explicit. Never infer permission, remove guards or present test success as a proof. |
| L3 · Repair feedback · B3 B8 D2 DEV04 DEV08 X6 | Align CLI JSON, LSP and both source spans. Give one stable code, failing obligation, relevant source location and safe next action. Start with existing Result, arity and capability diagnostics. Test stale workspace edits, import renames and rejected fixes. | Replay the same broken fixture across CLI and editor. Keep a change only with fewer failures or lower median repair cost and no accuracy or safety regression on held-out tasks. Keep privilege changes manual. |
| L4 · Shipping · B6 C1 D3 X2 REL05 REL07 REL08 | Tie compatibility tests, lock hashes, native ABI, licenses, install and rollback instructions to one candidate. Test previous-version data, corrupted archives and missing optional libraries. | Preserve user data on upgrade and uninstall. Refuse wrong metadata. Reject changes that require optional runtimes for a minimal CLI. Record binary and cold-start deltas before enabling any default. |
| L5 · Optional proof study · X7 FUT07 FUT08 | Keep the existing zero-experiment decision. If reopened, compare a tiny bounded integer subset with an independent reference evaluator. Specify overflow, evaluation order, errors and trusted lowering steps first. | Require two consumers, owner, cost ceiling and separate approval. Choose at most one platform experiment including GPU07. Stop if assumptions exceed the claim or shipping cost exceeds the agreed cap. Differential tests cannot certify C or machine code. |

## Release lanes after the first review

1. **Core** — B6, B7, B8, P2 and D3 feed C1. Resolve independent findings and test both clean targets. Once signing resumes, verify final bytes before REL07. Two independent users install, build, upgrade and roll back over seven days across both targets. No unresolved P1/P2 pilot defects. REL08 requires separate publication approval.
2. **Web** — W1–W4 and the [approved A3 profile](../release/A3_PILOT_LOAD_PROFILE_TEMPLATE.md) govern W5. Use two workers, 16 clients and independent load generation. Freeze JSON, form, SQLite, static and health proportions before measuring. Run 100 requests/s steady then 150 for 30 minutes with ≤256 MiB data. Require scheduled p50/p95/p99 ≤5/20/50 ms, peak RSS ≤32 MiB, CPU ≤0.5 ms per successful request, zero wrong responses, overload 503s <0.1% and account for every drop and late start. Verify post-drain RSS within 5% of first stable hour and no continuing growth. Restore on a fresh host within 10 minutes with ≤15 minutes of data loss. Reconcile all acknowledged writes. W5 needs C1, D2, D3 and W4. Require OPS07 before opt-in traffic and OPS08 before expansion. Drain and revert on failed readiness or data divergence.
3. **Extensions** — X1 retains its separate authorized Gateway, reconnect, duplicate suppression and shutdown checks. X2 needs offline migration and external adoption. X3 needs packaged interactive traces. X4 precedes X5. X6 consumes D2 and X2. X7 waits for X3 and X6. See the queue for individual actions. An extension failure limits its own support unless it exposes a shared runtime defect.
4. **Ongoing review** — Revisit the queue weekly. For each item attach source and binary digests, host and tool versions, command, raw output, negative cases, deviations, reviewer and date. Promote only after every prerequisite and acceptance clause is checked. If a dependency changes, reopen affected results. Keep the last accepted package available for rollback.

## Evidence that changes priorities

- The [fixed-route soak](../performance/oracle-churn-2026-12-20-FINAL.md) recorded no net RSS or FD growth and p99 73.724 ms. The [TLS probes](../release/REMAINING_GATE_EXECUTION.md) lacked the static route and shared the generator host. Neither qualifies A3. Separate scheduling lag from server work before changing defaults.
- The [desktop report](../performance/DESK08_QUALIFICATION_2026-12-20.md) measured hidden Windows p95/p99 of 11.4/13.3 ms, with +4.05 MiB median RSS change. Repeat with per-minute trends on the intended editable app. The dashboard and headless SQLite probe exercise different paths.
- Both reported Android devices are API 36. Confirm the second architecture and API 37+ hardware before claiming X5. Keep lifecycle and state tests independent of the audio field trial.
- Friend reports cover OpenCL matrix multiplication. Keep v1 means separate from v2 warm medians. The supplied RTX 3050 v2 run reached 2.179× at 1024 with a slower warm median than cold. Keep defaults unchanged. No inference claim follows. The [CPU probe](../../scripts/probe_onnx_inference.py) supplies no GPU07 deployment evidence.

## Review record

Use [the testing handbook](../engineering/05-testing-handbook.md) and [release checklist](../engineering/07-release-and-operations.md). Record each proposed change as retain, revise or stop, with the measured outcome and a rollback commit. The scorecard guides investigation and cannot override a failed release test.
