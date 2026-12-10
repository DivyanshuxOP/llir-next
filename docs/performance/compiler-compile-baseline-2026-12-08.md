# Native Compile and Link Baseline — 2026-12-08

## Method

The deterministic compiler corpus was run in `compile` mode using the release compiler, with one discarded warmup and five measured compiles per workload. Each sample compiles the generated source and links it with LLIR's cached runtime objects/archive. Runtime cache was a hit for every measured sample. The native toolchain and executable location are recorded in the paired JSON files. Peak RSS is the mean of five compiler-process high-water readings; binary size is the mean of five output sizes.

| Platform / toolchain | Workload | Source bytes | Generated C bytes | Codegen median | Runtime cache median | Compile + link median | Compiler peak RSS | Binary size |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| Windows 11 / clang + lld | tiny | 8 | 13,742 | 0.13 ms | 3.40 ms | 223.84 ms | 5.23 MiB | 51,712 B |
| Windows 11 / clang + lld | 256 statements | 5,530 | 29,504 | 1.23 ms | 3.28 ms | 215.88 ms | 5.48 MiB | 51,712 B |
| Windows 11 / clang + lld | 2,048 statements | 46,002 | 141,656 | 5.56 ms | 3.23 ms | 239.91 ms | 6.49 MiB | 51,712 B |
| Windows 11 / clang + lld | 8 imports × 128 statements | 30,048 | 92,734 | 3.04 ms | 3.29 ms | 224.30 ms | 6.15 MiB | 51,712 B |
| WSL2 / gcc + gold | tiny | 8 | 13,742 | 0.04 ms | 0.93 ms | 583.48 ms | 3.00 MiB | 10,568 B |
| WSL2 / gcc + gold | 256 statements | 5,530 | 29,504 | 0.54 ms | 0.88 ms | 632.34 ms | 3.25 MiB | 10,568 B |
| WSL2 / gcc + gold | 2,048 statements | 46,002 | 141,656 | 4.02 ms | 0.90 ms | 695.44 ms | 4.60 MiB | 10,568 B |
| WSL2 / gcc + gold | 8 imports × 128 statements | 30,048 | 92,734 | 2.25 ms | 0.94 ms | 756.20 ms | 3.88 MiB | 10,568 B |

## Interpretation

For these small compile fixtures, C compile/link dominates LLIR's frontend and runtime-cache preparation on both platforms. The result makes native toolchain startup and linking the next measurement target; it does not show that the emitted application is slow at runtime. Windows and WSL2 use different compilers, linkers, binary formats, and host environments, so compare each platform against its own future baseline rather than treating these rows as a direct compiler contest.

The timing field currently measures the compiler driver's combined compile-and-link subprocess. This report does not separate C compilation from linking. Next, measure those stages independently while preserving the selected driver, flags, runtime libraries, diagnostics, and output behavior; keep the combined baseline for comparison.

## Limitations

- Four synthetic fixtures, one warmup, five measured runs; no native Linux host or CPU pinning.
- This is compiler invocation cost, not generated-program startup/throughput or application RSS.
- The cache was warm for all measured samples; cold runtime-cache build cost is not included in this report.
- No Go, Rust, Node, or Python comparison is included.

Raw samples: [Windows](compiler-compile-baseline-windows.json) · [WSL2 native filesystem](compiler-compile-baseline-linux.json). Reproduce with [`scripts/benchmark_compiler.py`](../../scripts/benchmark_compiler.py) using `--mode compile`.
