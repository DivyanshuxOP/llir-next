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

`branch_heavy_if` improved from `+11.6%` → **`+0.7%`** on Windows and from `+39.7%` → **`+2.7%`** on WSL Ubuntu 24.04 — these differences describe two distinct commands. Only a matched comparison can estimate incremental check cost.

## Release compiler experiment at 780c98a

**Keep analysis opt-in.** The matched check and memory medians met the proposed limits on these fixtures. Five of six editor comparisons exceeded the proposed 10% p95 increase. The largest absolute p95 increase was 0.288 ms. This is a reason to investigate scheduling and reuse before enabling analysis on each edit. It does not establish a visible slowdown in a full editor.

[Harness](../../scripts/benchmark_ownership_release.py) · [Windows raw measurements](m5-ownership-windows.json) · [WSL raw measurements](m5-ownership-wsl.json)

The harness exports committed HEAD into temporary storage and builds one release executable per platform. Both modes run the same check and LSP diagnostics. The experimental mode additionally analyzes the parsed program and retains the result through a compiler optimization barrier. It discards findings before formatting. This estimates analysis cost without publishing ownership warnings. Production behavior remains unchanged.

| Host and fixture | Check median change | Median peak memory change | Edit p95 off → on, ms | Edit p95 change |
|---|---:|---:|---:|---:|
| WINDOWS alias40 | +0.88% | +1.34% | 0.659 → 0.782 | +18.71% |
| WINDOWS branch30 | +6.85% | +1.73% | 0.602 → 0.890 | +47.82% |
| WINDOWS ffi | +3.84% | +0.91% | 1.116 → 1.298 | +16.34% |
| WSL alias40 | +4.93% | +0.00% | 0.299 → 0.412 | +37.80% |
| WSL branch30 | +5.21% | +0.00% | 0.351 → 0.479 | +36.37% |
| WSL ffi | -0.97% | +3.57% | 0.321 → 0.294 | -8.34% |

The two synthetic sources use 40 alias pairs and 30 sequential branches with distinct buffers. The third uses the pinned FFI example. Historical fixture equivalence is unconfirmed. Checks include launch overhead and GNU time on Linux. Each mode has two warmups and 15 alternating measurements. Memory is Windows peak working set or Linux maximum RSS. For each fixture, four persistent server sessions run off/on/on/off. Each discards the open and ten edits before measuring 100 full-document changes through receipt of diagnostics. The p95 uses nearest rank over 200 changes per mode. These small local samples include Python and pipe latency. Repeat on larger documents and independent machines before generalizing.

Run `python scripts/benchmark_ownership_release.py --out REPORT.json` from a trusted checkout with Cargo dependencies cached and GNU time installed on Linux. Use a fresh output path. The benchmark compiles the committed snapshot and ignores local compiler edits.

## Remaining adoption work

1. Compare on-save analysis and caching of unchanged function summaries. Verify invalidation after edits to callees, imports, return paths and recursive groups. Suppress stale diagnostics.
2. Repeat with published ownership findings, realistic documents, unchanged-build controls and native build measurements. Preserve the original 10% editor budget until explicitly revised.
3. Keep compatibility review separate. The experiment measures hypothetical integration and provides no formal memory-safety guarantee.

## M6 follow-up using the shipping LSP at 6d792fe

**Retain opt-in ownership diagnostics.** Five of eight comparisons exceeded the proposed 10% p95 budget. Every enabled p95 was below 0.65 ms. The measurements include local stdio and Python overhead. Small differences and apparent speedups need repeated independent runs.

[Windows samples](m6-lsp-windows.json) · [WSL samples](m6-lsp-wsl.json)

| Host | Workload | Off p95 ms | On p95 ms | Change | Budget |
|---|---|---:|---:|---:|---|
| WINDOWS | alias40 | 0.4306 | 0.4884 | +13.42% | Miss |
| WINDOWS | branch30 | 0.4115 | 0.5825 | +41.56% | Miss |
| WINDOWS | ffi | 0.5803 | 0.6441 | +10.99% | Miss |
| WINDOWS | functions40 | 0.6446 | 0.5883 | -8.73% | Pass |
| WSL | alias40 | 0.2889 | 0.3212 | +11.17% | Miss |
| WSL | branch30 | 0.2252 | 0.3889 | +72.70% | Miss |
| WSL | ffi | 0.3016 | 0.2676 | -11.29% | Pass |
| WSL | functions40 | 0.4068 | 0.3960 | -2.65% | Pass |

Run `python scripts/benchmark_ownership_release.py --live-lsp --out REPORT.json` on each host. This mode builds the unmodified committed snapshot. The baseline unsets LLIR_LSP_OWNERSHIP and the candidate sets it to 1. Each workload has four sessions in off/on/on/off order, with ten warmups and 100 measured full-document changes per session. Timing includes the published diagnostic response. All 3,200 measured responses matched the expected URI, diagnostic source and code list. The FFI example produces a possible leak warning when enabled. The 40-function fixture alternates between introducing and fixing a double release in one function. These checks do not validate diagnostic ranges or GUI rendering.

The alias and branch fixtures change a final top-level integer on every edit. The [cache](../../crates/llirc/src/ownership.rs) hashes the complete top-level sequence, invalidating that entry even when the edit leaves earlier handle operations unchanged. The next experiment should compare reuse of unchanged statement prefixes against cold analysis, including changes to callee effects and line positions. Verify finding equivalence before accepting a performance change. This follow-up measures editor latency only.
