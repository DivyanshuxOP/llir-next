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

## Alternating paired benchmark — after `If` clone optimization (2 warmups + 15 pairs)

Moved append-only `acq_lines` onto `Analyzer`, added `AbstractState::join_in_place`, and cut `If` from two clones to one clone.

| Workload | Windows `check` med / p95 | Windows `--ownership` med / p95 | Win Δ | WSL `check` med / p95 | WSL `--ownership` med / p95 | WSL Δ |
|---|---:|---:|---:|---:|---:|---:|
| `alias_heavy_strbuf` (40×) | `16.60 / 22.98 ms` | `14.91 / 16.05 ms` | `-10.2%` | `2.48 / 2.87 ms` | `1.97 / 2.32 ms` | `-20.7%` |
| `branch_heavy_if` (30×) | `13.10 / 14.07 ms` | `13.19 / 15.61 ms` | **`+0.7%`** | `1.76 / 1.93 ms` | `1.81 / 2.06 ms` | **`+2.7%`** |
| `ffi_pinned_adapter` | `14.77 / 19.27 ms` | `13.77 / 16.07 ms` | `-6.8%` | `1.65 / 1.72 ms` | `1.17 / 1.29 ms` | `-28.8%` |

`branch_heavy_if` improved from `+11.6%` → **`+0.7%`** on Windows and from `+39.7%` → **`+2.7%`** on WSL Ubuntu 24.04 — all three workloads are now well inside the proposed `≤10%` check-time target on both platforms.

## Remaining gates before any default-on decision

1. Measure compiler peak RSS and incremental LSP latency (≥100 edits) on release builds.
2. Keep `llirc inspect --ownership` opt-in/advisory until a separate compatibility decision.
