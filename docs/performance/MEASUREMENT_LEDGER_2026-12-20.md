# LLIR Measurement Ledger & Flake Policy (`PERF05`, `PERF08`, `QA08`)

**Date:** 2026-12-20  
**Validator:** `scripts/benchmark_provenance.py` (`schema_version >= 2`, `self-test` 5/5)

## Validated Benchmark Records

| Work Package | Artifact | Key Measured Result |
|---|---|---|
| `A4` Apps vs Rust | [`a4-apps-smoke-2026-12-19.json`](a4-apps-smoke-2026-12-19.json) | `empty_control`: LLIR **`50.5 KiB`** vs Rust `293.5 KiB`; `word_count` incremental peak **`0.05 MiB`** vs Rust `0.06 MiB` |
| `A4` Compiler F1 | [`a4-compiler-f1-2026-12-19.json`](a4-compiler-f1-2026-12-19.json) | `1k_real` lex `0.009 ms`, parse `0.039 ms`, codegen `0.219 ms`, peak `5.15 MiB`; `>16 MiB` rejected in `6.5 ms` |
| `A4` Runtime F1 | [`a4-runtime-f1-2026-12-19.json`](a4-runtime-f1-2026-12-19.json) | 7/7 workloads `0` err/timeout (`keepalive_ping_100` p50 `0.089 ms`, `sqlite_keepalive_50` p50 `0.538 ms`) |
| `P3` Compiler Profile (5 samples) | [`p3-compiler-profile-2026-12-19.json`](p3-compiler-profile-2026-12-19.json) | `imports_tree` parse `0.053 ms` (0.4% of wall) — skipped speculative import cache |
| `P4` / `PERF05` 64 MiB Streaming Sum | [`p4-stream-sum-64m-2026-12-19.json`](p4-stream-sum-64m-2026-12-19.json) | Materialize: `268,437,752` B temp heap, `165.23 MiB` peak RSS. **LLIR `FSumInts`**: **`0` B temp heap** (`<1%` target met), **`5.06 MiB` peak RSS (32.7× lower)**, `158.38 ms` vs `163.18 ms` C11 oracle |
| `D1` 30-Task Token Corpus | [`d1-task-corpus-30-2026-12-19.json`](d1-task-corpus-30-2026-12-19.json) | `30/30` pass; `o200k_base` `.llir` **`935`** vs `.llh` `1,252` (**25.3% fewer tokens**) |
| `PERF02` Standalone `-c` Matrix | `task-8609` (Win `clang`) & `task-8644` (WSL `gcc`) | `9/9` PASS under `-O2 -std=c11 -Wall -Wextra -Werror` (`none` `239 KiB` **-58.0%**, `gpu` `269 KiB` **-52.7%**, `all` `570 KiB`) |
| `OPS01` / `MEM07` Oracle 24h Soak | `dzai:/home/ubuntu/llir_soak/soak.log` | `16h 32m` elapsed: `35,977,750` flushed reqs (~`1,061 req/s`), **`2.37 MiB` flat RSS (`+0 KiB`)**, **`7` FDs (`+0`)** |

## Flake Policy (`QA08`)

1. **Zero silent retries**: CI runs each test once with `--test-threads=4`. A failing test blocks promotion until root-caused or explicitly quarantined with a tracked issue ID and expiry date.
2. **Race verification**: Concurrency/lifecycle changes require at least 10 local repeats on Windows and sanitizer (`ASan+UBSan`) runs on Linux.
3. **Performance noise guard**: Any regression above `5%` against the previous paired control blocks default adoption until re-measured on an isolated runner.
4. **Quarantine ceiling**: Maximum 14 days in quarantine before either fixing or reverting the offending change.
