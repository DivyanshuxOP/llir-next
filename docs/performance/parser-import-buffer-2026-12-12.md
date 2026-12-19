# Parser import-buffer optimization — 2026-12-12

## Change

`parse_with_imports_rec` now returns its parsed program and span tree directly when the source has no top-level imports. Previously, even import-free sources allocated new top-level expression and span vectors and moved every entry into them. Sources that do contain imports keep the existing expansion and ordering behavior.

The benchmark harness now measures `parse_with_imports`, including spans and recursive import expansion, for a generated 2 MB input and three repository inputs: the web starter, Discord bot, and Discord stdlib. The A/B scripts report each fixture and include `examples/` and `std/` in their temporary projects.

## Allocation results

Five interleaved baseline/candidate runs were collected on Windows and WSL2. Allocation values below are WSL2 medians and match the Windows deltas. Values are requested allocation bytes per parse; peak live requested bytes did not materially change.

| Fixture | Before | After | Reduction |
|---|---:|---:|---:|
| Generated 2 MB forms | 35,819,372 B | 31,101,069 B | 4,718,303 B (13.2%) |
| Web starter + imports | 1,630,783 B | 1,619,030 B | 11,753 B (0.7%) |
| Discord bot + imports | 1,812,876 B | 1,794,457 B | 18,419 B (1.0%) |
| Discord stdlib | 1,536,340 B | 1,518,197 B | 18,143 B (1.2%) |

Allocation call counts fell by 28, 38, 14, and 12 respectively. Peak live allocation stayed level for each fixture, so this change reduces allocation churn and total requested bytes but does not demonstrate a peak-memory reduction.

## Timing results

Five interleaved release-mode pairs gave these median changes:

| Fixture | Windows | WSL2, benchmark project under `/tmp` |
|---|---:|---:|
| Generated 2 MB forms | −4.1% | −12.4% |
| Web starter + imports | −2.8% | −7.1% |
| Discord bot + imports | +4.1% | −8.6% |
| Discord stdlib | −7.2% | −9.5% |

Windows samples were noisy and WSL2 has a small host CPU, so the mixed Discord bot result prevents a general speed claim. The WSL2 A/B harness copies the fixture project to `/tmp` before timing; copying from the mounted Windows tree is outside the measured parse runs.

## Timing and limits

The direct WSL2 benchmark against the mounted checkout includes mounted-drive metadata and file access costs, so it is not used as a native-Linux timing baseline. The interleaved A/B comparison uses temporary Linux-local projects.

The benchmark runs compiled and parsed all four inputs on Windows and WSL2. `cargo fmt --all -- --check` passed. The full workspace test suite was not run for this change.
