# LLIR, Rattle and Rust decision scorecard

[Next release plan](LLIR_NEXT.md) · [Pinned Rattle source trace](RATTLE_INTERNALS.md)

## Ratings for a specific decision

Which design helps a small team turn agent output into maintainable Windows and Linux native utilities? Scores judge the documented mechanisms available for that job. They are ordinal engineering assessments. A 1 means little direct coverage in the reviewed path, 2 means partial coverage, 3 means useful with material gaps, 4 means strong targeted support and 5 means a defining, well-developed mechanism. A 5 carries no assurance of defect freedom. No aggregate winner or speed ranking is justified.

| Criterion | LLIR | Rattle | Rust | Reason for the difference |
|---|---:|---:|---:|---|
| Compact agent source with a reversible human view | 5 | 1 | 1 | LLIR supplies paired syntax, conversion and fixtures. Neither comparator documents this paired workflow in the paths reviewed. Token superiority across languages remains unmeasured. |
| Static prevention of lifetime mistakes | 2 | 4 | 5 | LLIR combines explicit conventions and runtime checks. Rattle checks obligations within its supported model. Safe Rust enforces ownership and borrowing during compilation. Unsafe code requires additional reasoning. |
| Functional contracts and verified lowering | 1 | 5 | 1 | Rattle has first-class contracts and a verified backend under stated assumptions. Ordinary LLIR and Rust builds provide no analogous whole-program theorem. |
| Actionable compiler feedback | 3 | 3 | 5 | LLIR has JSON diagnostics and LSP fixes awaiting held-out validation. Rattle provides proof diagnostics and incremental checking. Rust publishes structured spans, children and suggestion applicability. |
| Cross-platform shipping for this target pair | 3 | 1 | 5 | LLIR has two-host rehearsals with release work outstanding. The reviewed verified Rattle backend targets Linux x86-64. Rust documents tiered targets, Cargo locking and source vendoring. |

**Decision** — Use Rust as the delivery and ownership reference, Rattle as the specification reference and LLIR’s paired authoring workflow as the product hypothesis. The strongest argument against LLIR is the cost of maintaining two syntaxes and a C runtime if shorter source fails to improve accepted-task cost. Test that hypothesis before expanding the language.

### Keep, adapt and avoid

| Origin | Keep or adapt | Anti-feature for LLIR | Test that decides |
|---|---|---|---|
| Rattle | Separate specification, implementation and evidence. Mark unverified native calls. | A mandatory proof toolchain for ordinary edits or an unqualified verified badge. | Inject a deliberately wrong lowering and a false native assumption. The first must fail a differential case and the second must remain visible as untrusted. |
| Rust | Show borrow origin and invalidation together. Classify safe automated fixes. Bundle locked dependency sources for offline use. | Copying a full lifetime syntax or importing an unrestricted build-hook ecosystem before measuring need. | Replay stale handle and alias cases, reject permission escalation, then rebuild with networking disabled on two clean machines. |
| LLIR | Reversible syntax, explicit budgets, narrow optional adapters and a portable C target. | Scoring token count alone, treating capability checks as isolation, or calling a fallback GPU acceleration. | Compare both trees and effects, require disposable isolation, and report the actual backend for every timed call. |

## Evaluation protocol

**Known result.** The [D1 corpus](../performance/d1-task-corpus-30-2026-12-19.json) reports 935 compact versus 1,252 readable tokens on 30 references with o200k_base. This measures source length only. There are no matched Rust or Rattle task results here.

1. **Repair the measurement first.** The [runner](../../scripts/run_d2_eval.py) dry run scheduled 180 attempts, tested both formats and passed its capability, wrong-output and environment checks. A separate Windows rerun of `python scripts/run_d2_eval.py --verify-all-oracles` passed 30 compact and 30 converted references and rejected 30 broken fixtures. The local release compiler SHA-256 was `42F1950EAFFF637AF218F0D9CEA4486098091CEB4CB3C67FDFD2BEE30E8F6E10`. These checks used local fixtures only. The grader still checks stripped stdout and exit status. For DEV01, add hidden changed inputs, reject constant-output mutants and independently check required effects. For DEV03, reject duplicate IDs and mismatched model, prompt or corpus identities before resuming. The current resume loop keys records by attempt ID alone. Test rejected, malformed, timed-out and unsafe cases. Preserve meaningful whitespace. Record coverage gaps for fixed-output tasks.
2. **Contain execution.** Revalidate DEV02 before DEV04. The existing subprocess environment filter and working directory cannot isolate generated code. Split credentialed requests from compilation and execution. Use fresh disposable workers with no credentials, host mounts or network, explicit tools, bounded time, CPU, memory and output. Verify cleanup and failure capture. Stop on any containment failure.
3. **Freeze the original D2 question.** Pin candidate, model snapshot, tokenizer, prompts, task/variant hashes, tool versions, limits and price schedule. Obtain endpoint and spend approval. Randomize paired runs with the same seed and three independent fresh sessions per task and format. Log each request and repair separately. Preserve failures, refusals and timeouts. Resume only an identical manifest. The 180 initial attempts exclude repair calls.
4. **Publish decision metrics.** A task counts when at least two of three trials pass the hidden checks for that format. Proposed floor is 27/30 for each format and zero accepted unsafe outputs. Report initial and repaired success, counts by category, elapsed time, median repair turns, all billed tokens and total spend divided by solved tasks per arm, including failed attempts in spend. Mark zero solves undefined. Report paired task differences and uncertainty by resampling tasks. Do not count correlated trials as independent tasks.
5. **Test improvements separately.** Use baseline failures to choose up to five fixes. DEV08 receives a disjoint matched 30-task set and another 180 initial attempts. Compare to the frozen baseline on that same held-out set using another 180 if no comparable control exists. Preapprove that separate cost. Require no safety or correctness regression. Publish negative outcomes.
6. **Optional cross-language study.** Start offline with pure arithmetic, parsing, bounded vectors, enum dispatch and error propagation on a common Linux x86-64 target. Establish runnable independent oracles first. Keep LLIR compact, LLH, Rust and Rattle as four arms on identical tasks, three trials each. For N matched tasks budget 12N initial attempts in a separate study. Publish unsupported-task counts and reasons beside matched scores. Track additional contracts, proofs and scaffolding tokens, verified versus unproved builds, and trusted dependencies. Compare build and execution time only on correct equivalent outputs using the same hardware, cold and warm caches, flags, repetitions, peak memory and binary dependency accounting. Keep proof-check time separate. A failed Rattle build yields missing measurements. Never substitute a guessed score.

## Source basis

- LLIR [conversion protocol](../SOURCE_CONVERSION_PROTOCOL.md), [ownership audit](../security/B4_OWNERSHIP_LIFETIME_TABLE_2026-12-19.md), [CLI](../../crates/llirc/src/cli_tools.rs) and [editor](../../crates/llirc/src/lsp.rs).
- Rattle [README](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/README.md) and [threat model](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/docs/THREAT_MODEL.md). The project labels this a research preview with known holes.
- Rust [ownership](https://doc.rust-lang.org/book/ch04-01-what-is-ownership.html), [unsafe boundaries](https://doc.rust-lang.org/book/ch20-01-unsafe-rust.html), [compiler JSON](https://doc.rust-lang.org/rustc/json.html), [target tiers](https://doc.rust-lang.org/rustc/platform-support.html) and [Cargo vendoring](https://doc.rust-lang.org/cargo/commands/cargo-vendor.html).
