# M10 Memory-Budgeted Ownership Checkpointing Report

Date: 2026-12-22
Implementation: [ownership.rs](../../crates/llirc/src/ownership.rs) (`MAX_CHECKPOINT_BUDGET_BYTES = 3 MiB` per document, thinning older checkpoints while preserving full state including released handles inside every retained snapshot).
Decision: **Keep `LLIR_LSP_OWNERSHIP=1` opt-in and advisory.**

## 10K-statement Peak RSS (`WSL Ubuntu 24.04`, `--release`, 50 edits, `/usr/bin/time -f "%M"`)

| Revision | `LLIR_LSP_OWNERSHIP=0` | `LLIR_LSP_OWNERSHIP=1` | Added RSS | Multiplier | Target (`≤20 MiB`) |
|---|---:|---:|---:|---:|---|
| M9 (`93ada2f`) | `12.65 MiB` | `107.48 MiB` | `+94.83 MiB` | `8.50×` | MISS |
| **M10** | **`12.75 MiB`** | **`16.99 MiB`** | **`+4.24 MiB`** | **`1.33×`** | **PASS (`-3.01 MiB` headroom)** |

**Total peak RSS reduction:** `107.48 → 16.99 MiB` (**`-90.49 MiB` / `-84.2%`**) with zero deleted released handles, zero lost diagnostics, and zero runtime/C11 changes.

## Scaling Verification (`--release`, Win + WSL)

| Statements (`n`) | Checkpoints | Est. Bytes (`≤3 MiB`) | Reused | Recomputed | Windows cold → warm | WSL cold → warm |
|---:|---:|---:|---:|---:|---:|---:|
| `5,000` | `3` | — | — | — | `27.3 → 0.86 ms` (`31.8×`) | `44.9 → 1.53 ms` (`29.4×`) |
| `10,000` | `2` | `2.27 MiB` | `9,954` | `47` | `53.3 → 1.73 ms` (`30.9×`) | `79.6 → 3.16 ms` (`25.2×`) |
| `25,000` | `1` | `2.85 MiB` | `24,892` | `109` | `142.2 → 5.06 ms` (`28.1×`) | `167.2 → 7.80 ms` (`21.4×`) |
| `50,000` | `0` | `0 B` | `0` | `50,001` | `354.9 → 326.1 ms` (safe fallback) | `375.5 → 611.7 ms` (safe fallback) |

All **13/13** ownership tests pass on both platforms (`m1_m2` `4/4`, `m6` `4/4`, `m8` `2/2`, `m9` `3/3`; `cargo fmt` + `clippy --all-targets -- -D warnings` clean on Windows).

## Still open
- 30-minute sustained editor memory soak (not yet run).
- Identifier interning / structural sharing if 50K+ single-snapshot caching is ever needed.
- Ownership analysis remains **opt-in and advisory** (`LLIR_LSP_OWNERSHIP=1` / `llirc inspect --ownership`).
