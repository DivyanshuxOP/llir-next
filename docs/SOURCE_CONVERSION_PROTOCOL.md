# LLIR ↔ LLH source conversion protocol

**Status: Implemented (S1–S5).** `llirc convert` and direct `.llh` compilation are implemented in `llir-syntax` and `llirc`.

## Contract

- `.llir` names the compact agent format. `.llh` names the readable format. Both produce the existing LLIR syntax tree and use the same name resolution, type checking, capabilities, and C emitter.
- `llirc convert INPUT --to human|compact (-o OUTPUT | --stdout) [--force]` converts a single source file. Select the input grammar by extension. Parse and validate before writing. Refuse to overwrite a file by default (require `--force`). Commit file output with an atomic temp+rename write.
- Conversion does not execute the program or resolve imports by loading their contents. Preserve standard library imports (`std/...`) and rewrite relative file imports if the output moves, so they still resolve to the same source file.
- Preserve comments, escaped strings, evaluation order, explicit types, integer and float values, error handling, and module paths. Canonical formatting may change. Uses a lossless token and comment CST layer around the shared syntax tree.
- Reserve `@Op(...)` for forms without dedicated LLH syntax, such as `@Resp(200, "text/plain", "ok")` or `@VGet(nums, 0)`. Dedicated LLH syntax covers `fn`, `let`/reassignment, `if`/`else`, `while`, `for i in a..b`, `for x in col`, `return`, `break`, `continue`, `print(...)`, `import "..."`, `[...]` (`V`), `{k: v}` (`M`), and `&&`/`||`/`!`/arithmetic/comparison operators.
- Top-level statements (outside `Import`/`Fn`) are wrapped in `fn main() -> Int { ... }` when converting `.llir -> .llh`, and unwrapped back to top-level statements on `.llh -> .llir` when no `Call main` is present.

## Milestones & Verified Measurements

The converter also supports `else if`, `loop { ... }`, and compound assignments to identifiers. Use `llirc fmt FILE.llh --check` to check formatting. Project test discovery accepts `test_*.llh` and `*_test.llh`. Projects without an explicit entry use `src/main.llh` when that file exists and `src/main.llir` does not.

The [editor package](../editors/vscode/README.md) provides highlighting and language configuration for both extensions. The repository also ships optional Windows and Linux file association scripts. GitHub highlighting uses the Scheme and Rust aliases configured in [`.gitattributes`](../.gitattributes).

| Milestone | Deliverable | Status / Verification |
|---|---|---|
| S1 | Freeze grammar for expressions, bindings, functions, calls, and control flow | Implemented in `crates/llir-syntax/src/convert.rs` |
| S2 | Implement both converter directions and `@Op(...)` fallback | Verified via `crates/llir-syntax/tests/convert_tests.rs` |
| S3 | Comments, escapes, import relocation, and diagnostics | Verified via `convert_tests.rs` and `convert_cli_tests.rs` |
| S4 | Direct `.llh` builds and CLI parity (`--force`, atomic write) | Verified via `crates/llirc/tests/convert_cli_tests.rs` (Windows); WSL Cargo unavailable in current env |
| S5 | Measure agent compactness and compiler costs | Measured `o200k_base` tokens, `llirc check` time, and compiler peak RAM across CLI, HTTP, and desktop fixtures (table below) |

### S5 Measurements (`o200k_base`, `llirc check` median of 5 alternating runs, Windows)

Measured on Windows with `target/release/llirc.exe`:

| Fixture | `.llir` / `.llh` tokens (`ratio`) | `llirc check` median (`.llir` / `.llh`) | Compiler peak RAM (`.llir` / `.llh`) |
|---|---|---|---|
| CLI (`benchmarks/app_compare/sales_total/main.llir`) | `74` / `89` (`0.83x`) | `11.28 ms` / `11.72 ms` | `5.54 MiB` / `5.59 MiB` |
| HTTP (`examples/web_server.llir`) | `122` / `150` (`0.81x`) | `10.88 ms` / `11.17 ms` | `5.41 MiB` / `5.48 MiB` |
| Desktop (`examples/desktop_notes.llir`) | `404` / `439` (`0.92x`) | `11.13 ms` / `12.47 ms` | `5.55 MiB` / `5.64 MiB` |
| Earlier CLI fixtures (`collatz` / `word_count`) | `82`/`99` (`0.83x`), `32`/`42` (`0.76x`) | — | — |

Use the shared runtime performance program for generated binaries. The syntax experiment needs no new runtime subsystem. [Runtime optimization goals](RUNTIME_EFFICIENCY_PLAN.md)
