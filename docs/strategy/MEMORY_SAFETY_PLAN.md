# LLIR memory safety and performance plan

**Decision proposed for L2** — Start with an opt-in compiler diagnostic for resource handles. Keep native C11, existing allocation strategies and runtime checks. Limit the first milestone to StrBuf. Expand only after the checker demonstrates useful findings, low false-positive rates and acceptable compiler costs.

## Reproduced gap

On Windows at 26f2bf9 with local changes, the debug compiler accepted both variants below with `check --cap=none`. In both cases `inspect --memory --json` reported two acquisitions, two releases and `unbalanced=false`. These were compile-only probes.

```llir
(Set a (SBNew))
(Set b (SBNew))
(SBFree a)
(SBFree a)
```

Change the last argument to `b` for the control. Assuming both acquisitions succeeded, the first program leaves b unreleased. The [current inspector](../../crates/llirc/src/cli_tools.rs) counts syntax across imports. The [runtime](../../crates/llirc/src/rt/rt_core.c) checks generations and returns zero on a stale free. The second release is a failed operation. This case does not demonstrate heap corruption. A saved `SBStr` result is a copy and remains usable after releasing the buffer within the copy's own lifetime.

## Implementation order

| Milestone | Change | Exit evidence |
|---|---|---|
| M0 · Semantics and baseline | Record each operation's success and failure result, release semantics, copies, aliases, reset boundary and thread affinity. Reconcile the [B4 table](../security/B4_OWNERSHIP_LIFETIME_TABLE_2026-12-19.md) with the actual FFI opcode `FFIClose`. Freeze the existing [stale-handle contract](l1_contracts.json) and collect baseline artifacts. | Reproducing fixtures for both variants in both syntaxes. Baseline compiler hashes, emitted C, diagnostics, CPU and memory measurements. |
| M1 · StrBuf | Add a read-only analysis module in the compiler. Run after name and type resolution, before C emission. Share one pass across CLI and editor. Start with straight-line functions and top-level code. | Detect repeated release and stale access through direct aliases. Do not flag a copied string. Emit acquisition, release and use locations. Preserve existing inspect JSON and default compile results. |
| M2 · Control flow | Introduce per-function basic blocks. Join branches, exclude terminated paths, model early return, break and continue. Iterate loops to a fixed point with bounded state. | Test release on one branch versus both, reassignment, zero iterations, loop-carried aliases and repeated allocation. Unknown paths cannot earn definite diagnostics. |
| M3 · Resource protocols | Extend one family at a time. Distinguish channel close from drop, mutex unlock from drop, fallible FFI open from valid library ownership, and symbol lifetime from library lifetime. | Positive, negative and failure-path tests for each family. Validate against runtime behavior and existing concurrency and FFI tests. |
| M4 · Boundaries | Summarize parameter use, return aliases, consumption, escape and unknown effects across calls and imports. Model recursive groups conservatively. Audit task captures, callback unregister/drain, Android ABI borrows, SDL close and scratch-to-request escapes. | Cross-function and cross-thread fixtures, cancellation and shutdown tests, sanitizer runs and manual review of unknown native edges. Document unsupported paths. |
| M5 · Adoption | Compare disabled, advisory and opt-in strict modes. Run the full examples and test corpus, review false positives and repeat held-out repair tasks. | Publish measured overhead and diagnostic outcomes. Keep findings advisory by default until a separate compatibility decision. |

## Analysis rules

- Use resolved binding identities. Associate each successful acquisition with an abstract resource identity. Bindings point to sets of identities. Assignment copies a handle reference and reassignment changes only that binding. Preserve the old resource if another binding still points to it.
- Distinguish acquisition failure, live, released and unknown states. Carry uncertainty at joins. Only update all aliases to definitely released when the identity is unique and release is known to succeed. Otherwise retain possible states. Refine on checked return values. A failed acquisition never creates a leak obligation.
- Track ownership obligations separately from handle validity. Returning a handle or passing it to a known consuming operation transfers the obligation. Unknown calls, containers, native callbacks and unmodeled integer transformations produce explicit coverage gaps. Never guess that an escape frees a resource.
- For loops, distinguish recent allocations from earlier instances at the same site. Merge older instances conservatively. Cap work per function and report incomplete coverage on exhaustion. Never silence an existing runtime check on that basis.
- Report definite repeated release, possible stale access and potentially unreleased local handles separately. An intentionally probed stale handle is legal under current semantics. Offer a manual explanation and preserve its observable result. Do not automatically insert frees, move releases or grant permissions.
- Keep schema-v1 memory counts stable. Expose findings through a separate proposed opt-in flag, with stable codes, severity, family, primary span, related spans, certainty and a suggested manual action. Diagnostics must agree across compact and readable syntax, imports, CLI and LSP.

## Performance experiment

Use the same clean source revision and toolchain with the pass enabled and disabled. Compare the disabled build to the pre-change compiler too. Freeze compiler flags, target, cache state, input hashes and machine power settings. Record cold builds separately. Existing [compiler A/B tooling](../../scripts/benchmark_compiler_ab.py) measures check phases. Extend the experiment to wall time, compiler high-water RSS, editor latency and end-to-end native builds.

| Metric | Proposed promotion rule |
|---|---|
| Generated program | Require identical emitted C and build options for accepted programs. Compare reproducible binaries or explain metadata-only differences and compare loadable sections. Investigate any change to instructions, data or linked dependencies. |
| Compiler speed | Two warmups, then at least 15 alternating pairs per workload on Windows and Linux. Target ≤10% increase in median check and clean build time per workload. Publish raw paired deltas, p95 and spread. Repeat noisy results. |
| Compiler memory and editor | Proposed limits of ≤15% increase in compiler peak RSS and ≤10% increase in p95 incremental diagnostics over at least 100 edits. Record absolute values too. Include an alias-heavy case and deeply branching control flow. |
| Runtime and executable size | Target zero added runtime instructions, allocations and executable payload bytes from analysis. Compare representative CLI, SQLite, web and desktop fixtures with identical outputs. Use repeated runs and an unchanged-build control to quantify timing and RSS noise. A measured difference within noise is inconclusive about exact equality. |
| Diagnostic quality | Every supported seeded defect must be detected at the expected certainty. Zero false definite findings on reviewed valid fixtures. Record possible findings, coverage gaps and analysis timeouts separately. |

On a budget miss, profile the pass, skip functions with no relevant effects where safe, cache unchanged summaries and repeat. Keep the pass opt-in if costs remain excessive. Roll back by disabling the pass. Treat any future copy elimination, allocation movement or guard removal as a separate proposal requiring independent correctness evidence.

## Release implications

Attach results to B1–B5, B7, P1–P4 and L3. Reuse the boundary fixtures for SEC07, FFI05, AND02 and DESK08. Static diagnostics cannot replace independent review, device testing, runtime isolation or leak measurements. Keep the [existing gates](GATES.csv) unchanged. This plan makes no language-wide safety claim.
