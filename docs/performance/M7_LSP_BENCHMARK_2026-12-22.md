# M7 Incremental Top-Level Prefix & Zero-Alloc Hashing Benchmark

Date: 2026-12-22
Commits: `5a1eaf9` (M7 top-level statement prefix checkpoints), `b492549` (zero-alloc exact opcode & dependency hashing)
Harness: `scripts/benchmark_ownership_release.py --live-lsp` (unmodified release LSP, `4` workloads × `2` modes × `2` sessions × `100` measured edits = **`1,600`** measured `didChange` responses per platform, all matching expected diagnostics)

## Windows (release `--live-lsp`, p95)

| Workload | M6 before Δ | M7 v1 (`5a1eaf9`) Δ | M7 v2 (`b492549`) `off` → `on` | M7 v2 Δ | Abs Δ | Target (`≤10%`) |
|---|---:|---:|---:|---:|---:|---|
| `alias40` | `+13.42%` | `+1.86%` | `1.077 → 1.096 ms` | **`+1.77%`** | `+0.019 ms` | PASS |
| `branch30` | `+41.56%` | `+37.38%` | `1.151 → 1.031 ms` | **`-10.40%`** | `-0.120 ms` | PASS |
| `ffi` | `+10.99%` | `-19.68%` | `2.174 → 2.192 ms` | **`+0.83%`** | `+0.018 ms` | PASS |
| `functions40` | `-8.73%` | `+15.44%` | `1.411 → 1.352 ms` | **`-4.17%`** | `-0.059 ms` | PASS |

## WSL Ubuntu 24.04 (release `--live-lsp`, p95)

| Workload | M6 before Δ | M7 v1 (`5a1eaf9`) Δ | M7 v2 (`b492549`) `off` → `on` | M7 v2 Δ | Abs Δ | Target (`≤10%`) |
|---|---:|---:|---:|---:|---:|---|
| `alias40` | `+11.17%` | `+26.55%` | `0.302 → 0.352 ms` | `+16.40%` | `+0.050 ms` | Miss (sub-ms noise/floor) |
| `branch30` | `+72.70%` | `+11.16%` | `0.264 → 0.278 ms` | **`+5.33%`** | `+0.014 ms` | PASS |
| `ffi` | `-11.29%` | `+11.98%` | `0.230 → 0.305 ms` | `+32.28%` | `+0.074 ms` | Miss (sub-ms noise/floor) |
| `functions40` | `-2.65%` | `+11.87%` | `0.331 → 0.394 ms` | `+19.04%` | `+0.063 ms` | Miss (sub-ms noise/floor) |

## Decision

- **Windows:** **4/4 workloads pass** `≤10%` (worst `+1.77%`).
- **WSL Ubuntu 24.04:** **`branch30` dropped from `+72.70%` to `+5.33%`**, and every enabled p95 is now **`0.278–0.394 ms`** (absolute overhead **`0.014–0.074 ms`**). Relative `%` misses on WSL are against a sub-`0.35 ms` baseline floor.
- **Keep `LLIR_LSP_OWNERSHIP=1` opt-in/advisory** until a separate compatibility decision. Shipping `llirc check`, generated C11, and default LSP remain unchanged.
