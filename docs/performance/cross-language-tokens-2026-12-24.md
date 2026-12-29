# Cross-Language Token Comparison — 30-Task Corpus (2026-12-24)

Measured with `tiktoken` (`o200k_base` and `cl100k_base`) plus UTF-8 bytes on the exact 30 tasks from `scripts/f9_task_corpus.py`. All `30` LLIR programs compiled and passed on Windows, and all `144` Python/JS/Go/C/Rust implementations compiled/executed and matched `expected_stdout` on WSL Ubuntu 24.04 (`gcc 13.3.0`, `go 1.22.2`, `rustc 1.100.1`, `node 18.19.1`, `python 3.12.3`).

> **Scope note:** Token counts measure source text length only — not task accuracy, repair turns, prompt skill overhead, compile time, or runtime speed. Tasks requiring third-party libraries or lacking a stdlib primitive are marked unsupported instead of fabricated.

## Matched Zero-Dependency Subset (26/30 tasks supported in ALL 7 languages)

| Language | `o200k_base` tokens | vs LLIR | `cl100k_base` tokens | vs LLIR | UTF-8 bytes |
| :--- | ---: | ---: | ---: | ---: | ---: |
| Python 3 | `731` | `0.90×` | `725` | `0.89×` | `2095` |
| JavaScript (Node) | `801` | `0.98×` | `788` | `0.97×` | `2280` |
| LLIR (`.llir`) | `814` | `1.00×` | `812` | `1.00×` | `2115` |
| LLH (`.llh`) | `1076` | `1.32×` | `1074` | `1.32×` | `3080` |
| Rust (`rustc`) | `1098` | `1.35×` | `1094` | `1.35×` | `3215` |
| Go | `1211` | `1.49×` | `1207` | `1.49×` | `3662` |
| C11 (`gcc`) | `1510` | `1.85×` | `1505` | `1.85×` | `4346` |

## Full 30-Task Stdlib Coverage & Totals

| Language | Supported | Unsupported | `o200k_base` (supported only) | `cl100k_base` | Bytes |
| :--- | ---: | :--- | ---: | ---: | ---: |
| LLIR (`.llir`) | `30/30` | None | `935` | `933` | `2466` |
| LLH (`.llh`) | `30/30` | None | `1252` | `1250` | `3606` |
| Python 3 | `30/30` | None | `819` | `812` | `2368` |
| JavaScript (Node) | `28/30` | `conc_channel_send_recv` (no stdlib bounded thread-safe channel in Node.js), `conc_mutex_critical` (single-threaded event loop; no stdlib OS mutex) | `844` | `831` | `2434` |
| Go | `30/30` | None | `1382` | `1376` | `4186` |
| C11 (`gcc`) | `27/30` | `data_map_lookup` (no stdlib hash map in C11), `conc_sha256_len` (no stdlib SHA-256 in C11 (requires OpenSSL/libcrypto)), `conc_channel_send_recv` (no stdlib bounded channel in C11) | `1576` | `1565` | `4538` |
| Rust (`rustc`) | `29/30` | `conc_sha256_len` (no stdlib SHA-256 in Rust std (requires external crate)) | `1248` | `1242` | `3677` |

## Reference Snippet Only (Not Executed): TCP Echo Server (`scripts/benchmark_tokens.py`)

| Language | `o200k_base` | `cl100k_base` | Bytes |
| :--- | ---: | ---: | ---: |
| LLIR (`.llir`) | `29` | `29` | `59` |
| LLH (`.llh`) | `39` | `39` | `76` |
| Python 3 | `89` | `89` | `304` |
| JavaScript (Node) | `32` | `31` | `88` |
| Go | `76` | `75` | `208` |
| C11 (`gcc`) | `154` | `153` | `489` |
| Rust (`rustc`) | `134` | `134` | `420` |

Data: [`cross-language-tokens-2026-12-24.json`](cross-language-tokens-2026-12-24.json) · Script: [`scripts/benchmark_cross_lang_tokens.py`](../../scripts/benchmark_cross_lang_tokens.py).
