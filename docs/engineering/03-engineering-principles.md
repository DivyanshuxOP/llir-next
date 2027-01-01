# 3. Engineering principles applied to LLIR

[Next release plan](../strategy/LLIR_NEXT.md) · [Language comparison](../strategy/COMPARISON.md) · [Open gates](../strategy/GATES.csv)

The unit of delivery is a behavior that another person can reproduce and reverse. Use the table to decide what belongs in a change. The examples below describe how to extend existing code. They are not fixes already applied by this handbook.

## Principles and review questions

| Principle | Where it matters | What the reviewer should ask for |
|---|---|---|
| Single responsibility | Syntax, semantic validation, lowering, runtime, application policy | A change to an HTTP retry policy should not edit the parser. Show which layer owns the decision. |
| Information hiding | SQLite, SDL, JNI and FFI adapters | Keep raw handles and platform peculiarities inside the adapter. Demonstrate a caller that only needs a documented result. |
| One source of truth | Opcode signatures, capability rules, docs | Identify the authoritative table. Cross-check generated outputs or test independent tables for drift. Avoid copying policy into the editor. |
| Substitutability | Fast vs worker route, CPU vs GPU, thin vs standalone | Freeze externally observable results, error classes and ordering. Run the same fixture against both paths. |
| Dependency inversion | Time, file writes, HTTP clients and task dispatch | Use a small fake at the existing boundary to force a timeout or failure. Avoid a new hierarchy for a single implementation. |
| Explicit ownership | Arenas, deferred work and callbacks | Name the last valid use of a borrowed value and the one operation responsible for release on each path. |
| Least privilege | Compiler, installers, examples and model evaluation | Start with the smallest capability set. Pair an allowed test with a denied test. Separately demonstrate OS isolation for untrusted native code. |
| Atomicity and idempotence | Output files, installations and transaction completion | Interrupt before and after commit. Either the old state survives or the complete new state is recoverable. Retrying cannot duplicate a durable effect. |
| Bounded work | Parser limits, queues, network buffers and diagnostics | Define maximum input, wait time, retained bytes and overload response. Test below, at and above the limit. |
| Simplicity and measured optimization | Compiler caches, event-loop allowlists and runtime modules | Supply a profile, matched baseline, fallback and removal condition. A neutral optimization with additional failure modes should be dropped. |
| Compatibility | Both source forms, CLI output and ABI | Version public contracts. Keep a fixture from an older supported version and a tested migration for intentional changes. |
| Defense in depth | Web sessions and process launch | Use the application to authenticate and authorize, the runtime to enforce bounds and the OS to limit consequences. Test each independently. |

## Change procedure

1. **Observe.** Save the smallest failing source or trace, exact invocation, expected behavior, actual behavior, revision and target. Remove private data.
2. **Specify.** State what can change, what must remain stable, how errors appear and what happens to partially constructed output. Resolve ambiguous language behavior in the [language reference](../LLIR_V1_LANGUAGE_REFERENCE.md) and [compatibility matrix](../LANGUAGE_COMPATIBILITY_MATRIX.md).
3. **Test first.** Add a regression that fails for the expected reason on the baseline. Confirm it does not pass because a dependency is missing or a test filter matched nothing.
4. **Implement narrowly.** Keep semantic changes separate from formatting, unrelated cleanup, optimization and platform expansion. Start with the simplest correct implementation.
5. **Exercise alternate paths.** Run the nearest unit case, a full application, a denied or failed case and cross-mode parity. Apply the [test selection rules](05-testing-handbook.md).
6. **Review independently.** Give the reviewer commands, expected results, raw artifacts and the most important assumption to challenge. Include how to undo the change and which evidence it invalidates.
7. **Record.** Update the source of truth, example, migration note, test mapping and evidence link in one reviewable change. Keep credentials and local-only paths out of public reports.

## Worked example A — streaming integer sum

**Observed path.** The [CLI fixture](../../crates/llirc/tests/cli_e2e_tests.rs) named `test_cli_fsum_ints_streaming_and_cap_gate` covers ordinary data, malformed input, empty and missing files and capability denial. The [runtime](../../crates/llirc/src/rt/rt_fs.c) parses a magnitude into an unsigned accumulator, finalizing a number on a separator or end of file. An unsigned accumulation limit alone does not prove the signed conversion, negation or sum is representable. Treat this as a code-review finding awaiting reproduction.

**Proposed contract.** Accept signed decimal inputs in the signed 64-bit range. Keep the current separator set and define whether a leading plus is legal before changing it. Return an explicit error on the first out-of-range token or intermediate sum. An eventual in-range sum cannot recover from an earlier overflow. Use the same error at both token endpoints. Verify that LLIR's exposed result represents the entire promised range before adopting that contract.

**Implementation sequence.**

1. Freeze a reference parser using independent, wider arithmetic. Check token and running-total ranges after each operation. Do not use the production C logic as the oracle.
2. Track sign separately. Set the allowed magnitude from the sign before extending the decimal value. Check the next digit before multiplying by ten.
3. Use one finalization helper for separators and EOF. Handle the minimum negative value without first constructing an unrepresentable positive signed value. Check remaining headroom before signed addition.
4. Keep state across the 65,536-byte buffer boundary, preserve read errors and ensure the file closes once on every exit. Keep the FS capability and root checks intact.
5. Validate default, fast and standalone output on both platforms. Run the generated C under undefined-behavior instrumentation. Reopen the performance claim only after equivalence passes.

| Input or transformation | Expected outcome under proposed contract |
|---|---|
| Empty or separators only | Zero |
| `9223372036854775807` and `-9223372036854775808` separately | Exact boundary values |
| One beyond each signed bound | Overflow result with and without final newline |
| `9223372036854775807,1,-1` | Intermediate overflow |
| `-9223372036854775808,-1` | Intermediate underflow reported as overflow |
| Minus sign as last byte of buffer, first digit in next buffer | Same value as an unsplit token |
| Lone minus, embedded letter or injected read failure | Defined failure with no partial success and no leaked descriptor |

## Worked example B — durable web jobs

The [job module](../../std/web/jobs.llir) changes a pending job to running in a transaction. Completion inserts a unique effect key and updates job state. The observed completion path does not check the second update's affected row count before commit. A test of two calls with the same key does not settle what happens after a crash or a mismatched job ID.

**Proposed state model**

```mermaid
stateDiagram-v2
  [*] --> Pending
  Pending --> Running: successful claim
  Running --> Done: validated completion and commit
  Running --> Pending: recoverable failure or expired lease
  Running --> Dead: retry budget exhausted
  Done --> [*]
  Dead --> [*]
```

- Add a versioned migration for a claim identifier and expiry. Allocate them atomically on claim. Only the active claimant can complete or fail the job. Document time source and recovery after clock changes.
- A competing claim either obtains a different eligible job or receives an explicit no-work or retry result. Distinguish empty queues from database errors.
- In one transaction, validate current job state, verify effect ownership, write or confirm the effect and update the matching job. Check every operation and affected row count. Roll back mismatches before returning.
- Simulate process death after claim, before commit and after commit before reply. An expired lease can return work to the queue while stale completions are rejected. A committed retry returns the previous result.
- For email, Discord or another remote effect, use a durable outbound queue and provider-supported deduplication. If acknowledgement is ambiguous, reconcile explicitly. Local transactions alone cannot guarantee exactly-once remote delivery.
- Roll out additive schema first. Preserve old-reader compatibility, prevent mixed workers with incompatible claim rules and validate rollback on a disposable copy.

## Decision record template

Copy into the change description for a new public interface, dependency, storage format or default.

```text
Decision and affected task IDs
Owner, independent reviewer, date and status
User-visible behavior before and after
Alternatives and common evaluation criteria
State transitions, ownership and resource ceilings
Compatibility, data migration and rollback point
Failing baseline case and independent oracle
Test matrix, raw evidence and untested combinations
Adoption threshold, removal condition and review date
```

Review existing [ecosystem decisions](../ECOSYSTEM_ADRS_2026-12-20.md) before reopening a deferred feature. An exclusion needs a recorded trigger for reconsideration and cannot substitute for a required prerequisite.

---

LLIR engineering handbook · [1](01-research-and-decisions.md) · [2](02-system-architecture.md) · **3** · [4](04-implementation-roadmap.md) · [5](05-testing-handbook.md) · [6](06-performance-and-reliability.md) · [7](07-release-and-operations.md) · [Documentation index](../README.md)
