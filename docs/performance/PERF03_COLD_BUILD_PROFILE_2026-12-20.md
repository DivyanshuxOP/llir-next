# `PERF03` — Cold Build Phase Profile (`2026-12-20`)

Measured using [profile_cold_build.py](../../scripts/profile_cold_build.py) (3-run median per target, Windows x64, `target/release/llirc.exe`, `clang -O2 -std=c11`).

## Results

| Target | `--cap` | Emitted C (B) | Binary (B) | LLIR Emit (ms) | `clang -O2 -c` (ms) | Link (ms) | Total (ms) | `emit %` | `cc -O2 %` | `link %` |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `minimal` | `none` | 238,960 | 403,456 | 6.60 | 1,040.61 | 77.54 | 1,124.75 | 0.6% | 92.5% | 6.9% |
| `log_analyzer` | `fs` | 287,140 | 424,960 | 7.15 | 1,180.71 | 77.48 | 1,265.34 | 0.6% | 93.3% | 6.1% |
| `notes_app` | `fs,sqlite` | 518,898 | 537,088 | 8.44 | 1,897.34 | 76.27 | 1,982.05 | 0.4% | 95.7% | 3.8% |
| `issue_tracker` | `fs,net,sqlite,env` | 577,698 | 570,880 | 10.96 | 2,235.34 | 76.93 | 2,323.23 | 0.5% | 96.2% | 3.3% |

## Conclusion
- LLIR frontend/lowering/C-emit accounts for only **0.4%–0.6%** of cold build time (`6.6–11.0 ms`).
- **`clang -O2 -c`** accounts for **92.5%–96.2%** (`1.04–2.24 s`), dominated by compiling the embedded C runtime on every build.
- A lean `runtime_fwd.h` header alone **cannot** achieve the 20% cold-build win criterion and is therefore **rejected** per `PERF03` acceptance rules.
- **Recommended next optimization**: Content-addressed precompiled runtime object cache (`rt_<caps>_<hash>.o`) keyed by compiler version, capability flags, and optimization level — projected to cut cold app rebuilds from ~`2.3 s` to ~`0.2 s` (~10×+).
