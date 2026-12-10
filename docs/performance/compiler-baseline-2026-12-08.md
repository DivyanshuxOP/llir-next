# Initial Compiler Frontend Baseline

**Purpose:** smoke-check phase timing and a deterministic workload generator. This is not a release benchmark or an LLIR-versus-Rust result.

## Setup

- Compiler: LLIR package version `1.0.0`, built with Cargo's `--release` profile.
- Source: revision `2110c663d52f6c8a5ec00b1f70a61305ba016172`, working tree dirty (timing implementation and other local changes were not committed).
- Windows: Windows 11, Intel processor string `Intel64 Family 6 Model 154 Stepping 3, GenuineIntel`, 16 logical CPUs.
- Linux: Ubuntu 24.04 under WSL2, kernel `6.6.87.2-microsoft-standard-WSL2`, 16 logical CPUs; the processor model is not exposed by this WSL environment.
- One discarded warmup and three measured runs per workload. Three samples are too few for reliable tail estimates; p95 is retained in the raw files only for harness validation.
- Windows and WSL2 benchmark loops ran sequentially to avoid contention between them.
- The generator writes identical UTF-8/LF files on both platforms. Each workload uses `llirc check`, so native compile/link and runtime-cache phases correctly report zero.

## Median results

Times are microseconds; peak RSS is the arithmetic mean of three compiler-process peak RSS readings. `Analysis` aggregates setup, type inference, and symbol analysis. Subphase rows are shown separately to help locate cost.

| Platform | Workload | Source bytes | Tokens | Import/read | Lex | Parse | Analysis | Setup | Type inference | Symbol analysis | Lower/emit | Codegen total | Peak RSS |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| Windows 11 | tiny | 8 | 4 | 337 | 6 | 4 | 84 | 40 | 27 | 17 | 33 | 124 | 4.31 MiB |
| Windows 11 | 256 statements | 5,530 | 1,284 | 393 | 178 | 128 | 395 | 53 | 170 | 174 | 780 | 1,215 | 4.59 MiB |
| Windows 11 | 2,048 statements | 46,002 | 10,244 | 720 | 1,046 | 945 | 2,371 | 102 | 1,054 | 1,202 | 2,988 | 5,609 | 6.07 MiB |
| Windows 11 | 8 imports × 128 statements | 30,048 | 5,156 | 1,935 | 745 | 588 | 1,334 | 67 | 601 | 671 | 1,560 | 3,022 | 5.69 MiB |
| WSL2 | tiny | 8 | 4 | 670 | 2 | 1 | 2,729 | 2,036 | 421 | 465 | 1,212 | 4,390 | 2.38 MiB |
| WSL2 | 256 statements | 5,530 | 1,284 | 665 | 94 | 136 | 2,948 | 1,994 | 538 | 486 | 1,803 | 5,281 | 2.62 MiB |
| WSL2 | 2,048 statements | 46,002 | 10,244 | 2,611 | 982 | 1,227 | 12,505 | 6,582 | 3,423 | 2,500 | 7,508 | 22,146 | 3.98 MiB |
| WSL2 | 8 imports × 128 statements | 30,048 | 5,156 | 1,743 | 666 | 541 | 7,297 | 3,727 | 1,813 | 1,412 | 3,864 | 11,953 | 3.25 MiB |

## Interpretation and limitations

The phase fields are functioning and the input sizes, token counts, and generated C sizes match across operating systems. The WSL2 check-mode measurements show much higher codegen/setup time, even for the tiny fixture, while import/read and parsing do not show the same pattern. This is an unresolved measurement anomaly, not evidence that the compiler itself is intrinsically slower on Linux. The WSL run used a mounted Windows workspace and was not CPU-isolated; only three samples were collected.

Treat this as a reproducible instrumentation smoke baseline, not a tuning target or performance claim. Next, rerun from a native Linux filesystem with controlled CPU allocation, increase repetitions, and measure native compile/link and generated-program workloads. Keep the raw JSON as the source for individual samples and environment metadata.

Raw samples and environment metadata: [Windows JSON](compiler-baseline-windows.json) · [WSL2 JSON](compiler-baseline-linux.json). Reproduce with [`scripts/benchmark_compiler.py`](../../scripts/benchmark_compiler.py) as described in [Compiler Timing Output](compiler-timings.md).

## WSL2 executable-location follow-up

The first WSL2 result was anomalous, so the same Linux release binary was copied to `/tmp` and benchmarked there, then benchmarked again from the mounted `D:` path. Both runs used the same script, temporary `/tmp` workloads, two warmups, and seven measured runs. The binary SHA-256 matched at both locations (`567f6b205dbc8b45e329cc3cdf4a86f39ff64b6ac26c90b7c6ae3225c98d2f0b`). Values below are median codegen time in microseconds:

| Workload | Compiler in `/tmp` | Compiler on mounted `D:` | Mounted-path slowdown |
|---|---:|---:|---:|
| tiny | 38 | 3,457 | 90.97× |
| 256 statements | 503 | 3,990 | 7.93× |
| 2,048 statements | 4,091 | 10,431 | 2.55× |
| 8 imports × 128 statements | 2,340 | 7,834 | 3.35× |

This isolates executable location as a major factor in the earlier WSL2 timings; source files were generated under `/tmp` in both cases, and the executable bytes were identical. A plausible cause is demand paging or metadata latency while executing an ELF binary stored on the Windows-mounted filesystem. The result does not establish the exact kernel mechanism, but it invalidates the initial interpretation that these numbers measured Linux compiler performance. For WSL2 compiler measurements, place both the binary and benchmark workspace on the native Linux filesystem. Raw follow-up data: [native executable](compiler-baseline-wsl-native-linux.json) · [mounted executable](compiler-baseline-wsl-mounted-exe.json).
