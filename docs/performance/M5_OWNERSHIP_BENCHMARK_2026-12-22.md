# M5 Ownership Analyzer Benchmark & Adoption Report

Date: 2026-12-22
Revision: `e7af784` (`master`, local unpushed)
Plan: [MEMORY_SAFETY_PLAN.md](../strategy/MEMORY_SAFETY_PLAN.md)
Implementation: [ownership.rs](../../crates/llirc/src/ownership.rs), [cli_tools.rs](../../crates/llirc/src/cli_tools.rs), [m1_m2_ownership_tests.rs](../../crates/llirc/tests/m1_m2_ownership_tests.rs)

## Decision

**Keep `llirc inspect --ownership` opt-in and advisory by default.**

- Zero runtime impact: `ownership.rs` is never invoked by `llirc check`, `llirc emit`, or native builds, so generated C11, runtime allocations, and executable payloads are unchanged by construction.
- Quality is strong on the 24-file `examples/` corpus (`0` false definite findings, `1` real advisory leak catch on `examples/ffi_pinned_adapter/main.llir`).
- On `branch_heavy_if` (30 sequential `If` nodes), cloning `AbstractState` twice per `If` caused `+11.6%` median delta on Windows and `+39.7%` on WSL Ubuntu 24.04 relative to `llirc check`, exceeding the proposed `≤10%` check-time target on that synthetic stress workload.

## Alternating paired benchmark (2 warmups + 15 pairs)

Debug `llirc` binary comparing `llirc check` (pass disabled) vs `llirc inspect --ownership --json` (pass enabled, advisory mode). Note that `inspect --ownership` does not run C emission, so negative deltas reflect skipping codegen on smaller straight-line files while positive deltas expose `AbstractState` cloning overhead on branch-heavy inputs.

| Workload | Windows `check` med / p95 | Windows `--ownership` med / p95 | Win Δ | WSL `check` med / p95 | WSL `--ownership` med / p95 | WSL Δ |
|---|---:|---:|---:|---:|---:|---:|
| `alias_heavy_strbuf` (40×) | `9.36 / 18.74 ms` | `8.40 / 10.71 ms` | `-10.3%` | `3.19 / 3.45 ms` | `2.46 / 2.73 ms` | `-22.9%` |
| `branch_heavy_if` (30×) | `16.03 / 17.07 ms` | `17.89 / 18.97 ms` | **`+11.6%`** | `2.38 / 2.58 ms` | `3.32 / 3.48 ms` | **`+39.7%`** |
| `ffi_pinned_adapter` | `16.54 / 17.18 ms` | `15.29 / 15.93 ms` | `-7.6%` | `2.05 / 2.22 ms` | `1.42 / 1.50 ms` | `-31.1%` |

## Full `examples/` corpus sweep (Windows, 24 `.llir` files)

- `files=24`, `ok=24`, `errors=0`, `coverage_incomplete=0`
- `total_ms=688.1`, `median_ms=26.2`, `max_ms=82.0`
- `definite=0`, `possible=1`
- Real advisory finding: `examples/ffi_pinned_adapter/main.llir` (`safe_add`, `ff0`, `[E_OWN_LEAK / possible]`, line 4) — early `Try` returns on `ffi_sym` / `ffi_call0` skip `(Call ffi_close h)`.

## Next optimization before considering default-on

1. Replace full `AbstractState` cloning on `If` branches with delta/undo logging or copy-on-write maps (`im`/persistent map or rollback journal) and re-run `branch_heavy_if`.
2. Measure compiler peak RSS and incremental LSP latency (≥100 edits) on release builds before any promotion decision.
3. Keep `llirc inspect --ownership` opt-in/advisory until a separate compatibility decision.
