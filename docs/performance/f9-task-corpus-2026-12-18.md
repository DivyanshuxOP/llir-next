# F9 Task Corpus, Diagnostics, and Token Report (2026-12-18)

**Tokenizer**: `o200k_base` (measured via `tiktoken` in [scripts/f9_task_corpus.py](../../scripts/f9_task_corpus.py); prompt token counts are reported separately from compiler tokens, CPU, and memory).

## Task Corpus Results (Windows Release `llirc`)

| Task | Broken Input Diagnostic | Location | `.llir` bytes / tokens | `.llh` bytes / tokens | Compile (ms) | Run (ms) | Native `.exe` (bytes) |
|---|---|---|---:|---:|---:|---:|---:|
| `fibonacci_sum` | `E_UNBOUND` (`diag_ok: true`) | `1:19` | 114 B / 47 tok | 145 B / 54 tok | 147.10 | 63.68 | 51,712 |
| `capability_shell_gate` | `E_CAPABILITY` (`diag_ok: true`) | `1:6` | 29 B / 13 tok | 56 B / 21 tok | 150.31 | 54.54 | 56,832 |
| `import_std_strings` | `E_SYNTAX` (`diag_ok: true`) | `1:1` | 77 B / 23 tok | 100 B / 28 tok | 162.84 | 55.21 | 53,248 |

## Findings Fixed During F9

- `E_CAPABILITY` diagnostics previously omitted source `line:column` (`None:None`). Updated `validate_capabilities_with_spans` in [crates/llirc/src/codegen.rs](../../crates/llirc/src/codegen.rs) to thread `SpanNode` positions into capability errors, producing exact `1:6` locations in `--diagnostics=json` and CLI output.
- Minimal non-web executables remain ~51.7–56.8 KiB; `std/web/*` packages remain optional source imports that do not enlarge minimal executables.
