# M9 Large-Project Report: 95% CIs, 10K–50K Scaling & Peak RSS

Date: 2026-12-22
Revision: `93ada2f` (`master`, local unpushed)
Decision: **Keep `LLIR_LSP_OWNERSHIP=1` opt-in and advisory.**

## 1. Release `--live-lsp` 95% Confidence Intervals (`1,600` responses per platform)

Measured with `scripts/benchmark_ownership_release.py --live-lsp` (`4` workloads × `2` modes × `2` sessions × `100` edits; `n=200` samples per mode per workload).

### Windows

| Workload | `off` mean [95% CI] | `on` mean [95% CI] | Mean Δ | `off` → `on` p95 | p95 Δ |
|---|---:|---:|---:|---:|---:|
| `alias40` | `0.411 [0.401, 0.420] ms` | `0.465 [0.457, 0.472] ms` | `+13.14%` | `0.525 → 0.560 ms` | **`+6.82%`** |
| `branch30` | `0.358 [0.349, 0.367] ms` | `0.467 [0.460, 0.474] ms` | `+30.45%` | `0.452 → 0.557 ms` | `+23.37%` |
| `ffi` | `0.477 [0.469, 0.485] ms` | `0.484 [0.478, 0.490] ms` | `+1.47%` | `0.591 → 0.579 ms` | **`-1.98%`** |
| `functions40` | `0.463 [0.458, 0.469] ms` | `0.545 [0.537, 0.554] ms` | `+17.71%` | `0.543 → 0.645 ms` | `+18.64%` |

### WSL Ubuntu 24.04

| Workload | `off` mean [95% CI] | `on` mean [95% CI] | Mean Δ | `off` → `on` p95 | p95 Δ |
|---|---:|---:|---:|---:|---:|
| `alias40` | `0.281 [0.270, 0.291] ms` | `0.320 [0.309, 0.330] ms` | `+13.88%` | `0.436 → 0.467 ms` | **`+7.09%`** |
| `branch30` | `0.223 [0.217, 0.229] ms` | `0.339 [0.327, 0.351] ms` | `+52.02%` | `0.301 → 0.498 ms` | `+65.49%` |
| `ffi` | `0.207 [0.201, 0.214] ms` | `0.218 [0.212, 0.223] ms` | `+5.31%` | `0.311 → 0.297 ms` | **`-4.54%`** |
| `functions40` | `0.299 [0.290, 0.308] ms` | `0.359 [0.332, 0.385] ms` | `+20.07%` | `0.393 → 0.474 ms` | `+20.70%` |

## 2. 10K / 25K / 50K Adaptive Checkpoint Scaling (`--release`)

| Statements (`n`) | Adaptive `stride` | Checkpoints (`≤128`) | Reused | Recomputed | Windows cold → warm | WSL cold → warm |
|---:|---:|---:|---:|---:|---:|---:|
| `10,000` | `79` | `126` | `9,954` | `47` | `180.3 → 6.8 ms` (`26.6×`) | `128.1 → 3.5 ms` (`36.5×`) |
| `25,000` | `196` | `127` | `24,892` | `109` | `379.0 → 10.1 ms` (`37.6×`) | `358.4 → 9.1 ms` (`39.2×`) |
| `50,000` | `391` | `127` | `49,657` | `344` | `654.3 → 19.8 ms` (`33.1×`) | `565.1 → 13.0 ms` (`43.5×`) |

## 3. Peak RSS Finding (WSL Ubuntu 24.04, 10,000 statements × 50 edits)

Measured with `/usr/bin/time -f "%M"` on the release `llirc lsp` binary:

| Mode | Peak RSS |
|---|---:|
| `LLIR_LSP_OWNERSHIP=0` (default) | **`12.65 MiB`** |
| `LLIR_LSP_OWNERSHIP=1` (opt-in) | **`107.48 MiB`** (`+94.83 MiB`) |

**Root cause:** Each of the `126` retained `TopStmtCheckpoint` snapshots clones the entire cumulative `AbstractState` (`bindings`, `resources`, `acq_lines`), including thousands of already-`Released` handles from earlier statements — resulting in `O(checkpoints × N)` retained map memory even with bounded checkpoint count.

## 4. Still open before any default-on decision

1. **M10 memory fix:** Replace cumulative full-state snapshots with structural sharing (`Rc` / persistent maps) or byte-budgeted checkpoint retention + pruning dead/released handles no longer referenced in the tail.
2. **30-minute sustained editor memory soak** (not yet run).
3. Keep `LLIR_LSP_OWNERSHIP=1` opt-in/advisory.
