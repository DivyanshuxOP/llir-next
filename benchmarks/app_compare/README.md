# LLIR and Rust comparison apps

Each directory has the same small task implemented as `main.llir` and `main.rs`. The Rust versions use only the standard library.

| App | Workload |
|---|---|
| `empty_control` | Print `"ok"` to establish empty-runtime baseline RAM and startup cost |
| `primes` | Count primes below 20,000 by trial division |
| `collatz` | Count total Collatz steps for inputs from 1 through 9,999 |
| `word_count` | Count bytes and ASCII words in a shared text file |
| `reverse_words` | Print fixture words in reverse order |
| `sales_total` | Multiply quantities by prices and sum a simple comma-delimited numeric file |
| `unit_convert` | Convert an integer kilometer argument to whole miles using the same fixed ratio |

Run from the repository root:

```sh
cargo build --release -p llirc
python scripts/benchmark_apps.py --runs 9
```

The runner creates identical inputs for both apps, verifies every run against a known output, and reports median process wall time and executable size. It warms both executables and alternates run order. LLIR uses its default release optimization and Rust uses `rustc -O -C strip=symbols`. Timings include startup, file reads and output where applicable. Small startup differences are noisy. The apps implement the same fixture contracts and can use different internal algorithms or library routines. File fixtures are valid ASCII and sales rows have no quoting or headers.

On Windows the runner also reports the median peak working set and total process CPU cycles in millions. Cycles are sampled from the OS and are not CPU utilization percentages or elapsed time. Use `--runs 15` to reproduce the resource comparison.
