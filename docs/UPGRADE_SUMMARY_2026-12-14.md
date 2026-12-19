# LLIR Upgrade Summary (2026-12-14)

This document records the verified upgrades completed across the LLIR compiler, runtime, documentation, agent skill, and static website. No commits or pushes were made.

## 1. Dual-Source Syntax (`.llir` ↔ `.llh`) & `llirc convert`

Implemented bidirectional, lossless conversion between compact `.llir` and human-readable `.llh`, plus direct `.llh` compilation:

- **Converter & Direct `.llh` Parsing:**
  - [crates/llir-syntax/src/convert.rs](../crates/llir-syntax/src/convert.rs) — lossless CST-based `llir_to_llh`, `llh_to_llir`, and `relocate_imports`.
  - [crates/llir-syntax/src/parser.rs](../crates/llir-syntax/src/parser.rs) — `.llh` extension dispatch in `parse_file_with_spans_inner` so `llirc <file.llh>` and `llirc check <file.llh>` work directly.
  - [crates/llirc/src/cli_tools.rs](../crates/llirc/src/cli_tools.rs) — `llirc convert <input> --to <human|compact> -o <output> [--force]` with overwrite refusal by default and atomic temp+rename writes.
- **Supported `.llh` Features:**
  - `fn`, `let x = ...;` on first binding and `x = ...;` on reassignment (with function parameters pre-bound), `if`/`else`, `while`, `for i in a..b`, `for x in col`, `return`, `break`, `continue`, `print(...)`, `import "..."`, `[a, b]` (`V`), `{k: v}` (`M`), `&&`/`||`/`!`, arithmetic/comparison operators, `;;` ↔ `//` comments, and `@Op(...)` fallback for any LLIR opcode.
  - Top-level statements (outside `Import`/`Fn`) wrap into `fn main() -> Int { ... }` on `.llir -> .llh` and unwrap back on `.llh -> .llir` when no `Call main` is present.
- **S5 Measurements (`o200k_base` & `llirc check`, Windows median of 5 alternating runs):**

| Fixture | `.llir` / `.llh` tokens (`ratio`) | `llirc check` median (`.llir` / `.llh`) | Compiler peak RAM (`.llir` / `.llh`) |
|---|---|---|---|
| CLI (`benchmarks/app_compare/sales_total/main.llir`) | `74` / `89` (`0.83x`) | `11.28 ms` / `11.72 ms` | `5.54 MiB` / `5.59 MiB` |
| HTTP (`examples/web_server.llir`) | `122` / `150` (`0.81x`) | `10.88 ms` / `11.17 ms` | `5.41 MiB` / `5.48 MiB` |
| Desktop (`examples/desktop_notes.llir`) | `404` / `439` (`0.92x`) | `11.13 ms` / `12.47 ms` | `5.55 MiB` / `5.64 MiB` |

- **Tests:**
  - `cargo test -p llir-syntax --test convert_tests`: `5 passed; 0 failed`.
  - `cargo test -p llirc --test convert_cli_tests`: `1 passed; 0 failed`.

## 2. Runtime & Compiler Performance Optimizations

### Thin-C Arithmetic Inlining & Loop-Arena Gating
- [crates/llirc/src/runtime_fwd.h](../crates/llirc/src/runtime_fwd.h) — defined `llir_add`, `llir_sub`, `llir_mul`, `llir_div`, `llir_fdiv`, and `llir_mod` as `static inline` when `LLIR_RT_EXPORT` is not defined, preserving `extern` symbols in `libllir_rt.a`.
- [crates/llirc/src/codegen/lower_stmt.rs](../crates/llirc/src/codegen/lower_stmt.rs) — gated `llir_req_arena_enter/reset/leave` on `needs_scratch` for `While`, `For`, and `Loop`, and enabled per-iteration arena reuse on `Each` over `Vec`/`DynVec`/`Dyn` when `needs_scratch && loop_can_use_arena(...)` holds.
- **Measured `scripts/benchmark_apps.py` (Windows):**

| App | LLIR before → now (wall) | Rust wall | LLIR before → now (Mcycles) | Rust Mcycles | LLIR before → now (peak MiB) | Rust peak MiB |
|---|---:|---:|---:|---:|---:|---:|
| `collatz` | `18.81` → `7.88 ms` | `7.60 ms` | `42.20` → `16.38` | `15.25` | `4.92` → `4.92 MiB` | `4.75 MiB` |
| `primes` | `13.29` → `7.50 ms` | `6.92 ms` | `23.14` → `15.36` | `13.54` | `4.92` → `4.92 MiB` | `4.75 MiB` |
| `sales_total` | `15.94` → `8.15 ms` | `6.44 ms` | `33.23` → `17.11` | `12.39` | `7.30` → `5.28 MiB` | `4.80 MiB` |
| `word_count` | `11.85` → `7.99 ms` | `7.56 ms` | `20.62` → `15.90` | `14.45` | `5.23` → `4.96 MiB` | `4.79 MiB` |

### Linux `epoll` Event-Mask Caching
- [crates/llirc/src/rt/rt_net_sql.c](../crates/llirc/src/rt/rt_net_sql.c) — added `uint32_t epoll_mask` to `LlirEvConn` under `#ifdef __linux__` and returned early in `llir_ev_update_epoll` when the desired event mask is unchanged, eliminating redundant `epoll_ctl(EPOLL_CTL_MOD)` syscalls on keep-alive fast-path responses.
- **Linux WSL2 Verification:**
  - `gcc -O1 -std=c11 -Wall -Wextra -Werror -Wno-unused-function -fsanitize=address,undefined` on emitted `http_api.c`: passed.
  - `2,000` keep-alive `GET /health` requests (`gcc -O3 -std=c11`, 8 Python `http.client` threads): `4,340 req/s`, `p50=1.46 ms`, `p95=4.17 ms`, `p99=5.79 ms`, `0` errors, `VmHWM=2,560 kB`.

## 3. Documentation, Agent Skill & Website Redesign

- **Documentation:** Updated [docs/README.md](README.md) and [docs/SOURCE_CONVERSION_PROTOCOL.md](SOURCE_CONVERSION_PROTOCOL.md).
- **Agent Skill:** Updated [.agents/skills/llir/SKILL.md](../.agents/skills/llir/SKILL.md) with `llirc check`, `llirc fmt`, `llirc convert`, `.llh`, and `RespHdr`/`RespFile`, and synced it to `netwick/.agents/skills/llir/SKILL.md` and [website/llir-skill.md](../website/llir-skill.md).
- **Offline Reference Bundle:** Generated [website/llir-docs-bundle.md](../website/llir-docs-bundle.md) (`20,473` bytes) for offline download.
- **Website Redesign ([website/](../website/)):** Redesigned `index.html`, `docs.html`, `downloads.html`, `get-started.html`, `changelog.html`, `styles.css`, `site.js`, and `DESIGN_NOTES.md` with an interactive `.llir`/`.llh` workbench, copy-to-clipboard buttons, and direct `SKILL.md` + offline docs downloads. Verified zero missing local targets across all 5 HTML files.

## 4. Local Toolchain & Workspace Verification

- Added `D:\Projects\APP DEV\llir\target\release` to Windows User `PATH` and updated `C:\Users\drpat\.local\bin\llirc.exe`.
- `cargo fmt --all --check`: passed.
- `cargo clippy --workspace --all-targets -- -D warnings`: passed.
- `cargo test -p llirc --test loop_arena_tests`: `2 passed; 0 failed`.
- `cargo test -p llirc --test v02_features_tests`: `16 passed; 0 failed`.
- `cargo test -p llirc --test ev_fast_path_tests`: `1 passed; 0 failed`.
- `cargo test -p llirc --test m3_http_concurrency_tests`: `2 passed; 0 failed`.
