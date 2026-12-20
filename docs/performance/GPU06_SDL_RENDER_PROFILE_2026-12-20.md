# `GPU06` — SDL3 & Native Desktop Rendering Profile (`2026-12-20`)

Measured with [benchmark_m4_desktop.py](../../scripts/benchmark_m4_desktop.py) on Windows 11 x64 (`target/release/llirc.exe`, `clang` + `lld`, `runtime_cache_hit: true`).

## Results

| Metric | Candidate A (Native Win32) | Candidate B (SDL3) |
|---|---:|---:|
| Binary size | **`59,392 B` (`58.0 KiB`)** | **`69,632 B` (`68.0 KiB`)** |
| Generated C bytes | `20,790 B` | `24,358 B` |
| Compile wall time | `2,696.04 ms` | `872.24 ms` |
| Compiler peak RSS | `6.51 MB` | `6.63 MB` |
| Runtime probe exit | — | **`0`** (`233.33 ms`, `5.70 MB` peak RSS) |
| Runtime probe stdout | — | `SDL3_UNAVAILABLE: failed to load SDL3 shared library` |

## Findings & Explicit Gap
- Both desktop candidates compile cleanly with `runtime_cache_hit: true` and compact binaries (**58–68 KiB**).
- Missing `SDL3.dll` fails gracefully with exit `0` and an actionable diagnostic (`SDL3_UNAVAILABLE: failed to load SDL3 shared library`).
- **Remaining gap**: Measuring live SDL3 draw calls, atlas rebuilds, texture memory, and frame pacing requires installing `SDL3.dll` on the host.
