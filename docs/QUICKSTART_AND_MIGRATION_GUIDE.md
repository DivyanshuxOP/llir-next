# LLIR Quickstart & Upgrade Guide

Single-page onboarding guide covering the supported v1.0 compiler, dual-source authoring (`.llir` / `.llh`), CLI/web reference apps, experimental Android status, and safe upgrades.

## 1. Install & Verify

- **Windows**: `powershell -ExecutionPolicy Bypass -File .\install.ps1`
- **Linux**: `bash ./install.sh`
- **Verify**: `llirc --version` (requires `clang` via `llvm-mingw` on Windows or `gcc` on Linux).

## 2. First Program (Either Syntax)

- **Compact `.llir`** (agent-optimized, ~25% fewer `o200k_base` tokens):
  ```lisp
  (Import "std/cli/args.llir")
  (P (Call cli_opt_or "--msg" "hello"))
  (Ret 0)
  ```
- **Convert to human `.llh`**: `llirc convert app.llir --to human -o app.llh`
- **Convert back**: `llirc convert app.llh --to compact -o app.llir`
- **Direct `.llh` build**: `llirc app.llh --cap=none -o app`
- **Format**: `llirc fmt app.llir` (UTF-8 with or without leading BOM accepted).

## 3. Capabilities (`--cap`)

Privileged opcodes are opt-in and fail at compile time with source-located `E_CAPABILITY` diagnostics when omitted:
`net`, `sqlite`, `gpu`, `sh`, `fs`, `ffi`, `env`, `all`, `none`.
Standalone C emission (`llirc -c --cap=none -o out.c`) trims unused runtime modules (**~58% smaller** than `--cap=all`).

> [!IMPORTANT]
> Compile-time `--cap` flags restrict emitted opcodes, **not** arbitrary native code or FFI libraries. Always isolate untrusted generated code at the OS/container layer ([SEC05](security/SEC05_EVALUATOR_ISOLATION_AND_RESPONSE_2026-12-20.md)).

## 4. Reference Apps

| App | Path | Build Command |
|---|---|---|
| Native Log Analyzer | [`examples/log_analyzer/`](../examples/log_analyzer/README.md) | `llirc examples/log_analyzer/main.llir --fast --cap=fs -o log_analyzer` |
| Native Issue Tracker | [`examples/issue_tracker/`](../examples/issue_tracker/README.md) | `llirc examples/issue_tracker/main.llir --fast --cap=fs,net,sqlite,env -o issue_tracker` |
| Native Notes CLI | [`examples/notes_app/`](../examples/notes_app/README.md) | `llirc examples/notes_app/main.llir --fast --cap=fs,sqlite -o notes_app` |
| Web Starter | `examples/web_starter/` | `llirc examples/web_starter/main.llir --cap=fs,net,sqlite,env -o web_starter` |
| HTMX Starter | `examples/web_htmx_starter/` | `llirc examples/web_htmx_starter/main.llir --cap=fs,net,sqlite,env -o web_htmx_starter` |
| Pinned FFI Adapter | `examples/ffi_pinned_adapter/` | `llirc examples/ffi_pinned_adapter/main.llir --cap=ffi -o adapter_app` |

## 5. Language Additions & Migration Notes (v1.0)

- **Tagged-union `Enum` / `Variant` / exhaustive `Match`** (with `Else` wildcard; nested `Dyn` payloads supported).
- **Streaming `FSumInts`** (`--cap=fs`, `64 KiB` stack buffer, `0` B temp heap, returns `Result`, enforces `--fs-root`).
- **Low-level string primitives**: `ByteAt`, `Chr`, and generation-checked `StrBuf` (`SBNew`, `SBPush`, `SBStr`, `SBLen`, `SBFree`).
- **SQLite migrations**: `db_schema_version` / `db_set_schema_version` in `std/sqlite.llir` (`PRAGMA user_version`).
- **`env` capability**: Programs using `(Env ...)` must explicitly pass `--cap=env`.
- **Android status**: Remains **`experimental`** pending second physical device and API 37+ verification (`X5`).
