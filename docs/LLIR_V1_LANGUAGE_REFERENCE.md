# LLIR v1.0 Normative Language Reference

**Status:** Normative reference for the v1.0 source contract (`.llir` compact form and `.llh` readable form).  
**Last reviewed:** 2026-12-19  
**Compatibility matrix:** [LANGUAGE_COMPATIBILITY_MATRIX.md](LANGUAGE_COMPATIBILITY_MATRIX.md) | **Converter protocol:** [SOURCE_CONVERSION_PROTOCOL.md](SOURCE_CONVERSION_PROTOCOL.md)

## LLIR-1.1 Lexical Structure & Bounds

- Source files are UTF-8 encoded, bounded by parser cumulative source byte (`16 MiB`), token, and nesting depth limits (`MAX_CODEGEN_DEPTH`).
- Comments in `.llir` begin with `;` and extend to end of line.
- Identifiers match ASCII/Unicode rules enforced in `crates/llir-syntax/src/lexer.rs`; C-keyword/injection characters are rejected before C emission.
- Strings are double-quoted with standard escapes (`\n`, `\r`, `\t`, `\"`, `\\`).

## LLIR-1.2 Program Structure & Imports

- A `.llir` file is a sequence of S-expression forms.
- `(Import "path.llir")` resolves either embedded `std/*.llir` modules or relative paths confined inside the canonicalized project root (no absolute paths, no `..` escape, no cycles, max depth `16`).
- Library mode (`--library --target=android`) accepts only top-level `(Fn ...)` and `(Export name)` declarations.

## LLIR-1.3 Types

- Scalar types: `Int` (signed 32-bit/64-bit platform-matched integer), `Flt` (IEEE-754 binary64), `Str` (UTF-8 string), `Void`.
- Container & aggregate types: `Arr`, `Vec`, `Map`, `Struct`, `Enum` (tagged union via `Variant` / exhaustive `Match`), `Result`, `Dyn`.
- Android ABI v2 adds bounded binary `Bytes` (max `4 MiB`, embedded NULs permitted) and opaque generation-checked `LlirAbiHandle`.

## LLIR-1.4 Functions, Expressions, & Control Flow

- `(Fn name ((param Type) ...) -> RetType body...)` defines a typed function.
- `(Enum Name (Variant [Type...]) ...)` declares a tagged union; `(Variant Name Variant args...)` constructs a variant; `(Match Name expr (Variant [binds...] body)... [(Else body)])` performs compile-time exhaustiveness-checked matching.
- Low-level string/bytes & streaming primitives: `ByteAt`, `Chr`, generation-checked `StrBuf` (`SBNew`, `SBPush`, `SBStr`, `SBLen`, `SBFree`), and streaming `FSumInts` (`--cap=fs`, `64 KiB` stack buffer, `0` B temp heap, returns `Result`).
- `(Ret expr)` returns a value from a function (or exit code at top level).
- `(Set name expr)` binds or updates a local/global variable.
- `(If cond then [else])` branches conditionally; `(Do stmt...)` sequences statements.
- `(Loop stmt...)` loops until `(Break)`; `(Continue)` skips to the next iteration.
- Operators: `+`, `-`, `*`, `/`, `%`, `==`, `!=`, `<`, `<=`, `>`, `>=`, `And`, `Or`, `Not`, `Cat`, `Len`, `EqS`.

## LLIR-1.5 Errors & Capabilities

- `Result` values (`(Ok v)` / `(Fail msg)`) propagate via `(Try expr)` inside `Result`-returning functions. Unused `Result` values are rejected at compile time.
- Privileged opcodes require explicit `--cap` permissions: `net`, `sqlite`, `gpu`, `sh`, `fs`, `ffi`, `env` (`all` or `none`). Disabled operations fail at compile time with source-located `E_CAPABILITY` diagnostics (`line:col`).
- `llir.toml` path dependencies are confined to the project root and digested with **SHA-256** (`sha256:<64-hex>`); `git` dependencies require 40- or 64-char hex commit SHAs.

## LLIR-1.6 Dual-Source `.llir` / `.llh` Guarantee

- `llirc convert` translates bidirectionally between compact `.llir` and readable `.llh` using the shared AST and compiler backend (`crates/llir-syntax/tests/convert_tests.rs`).
- Direct `.llh` builds compile to identical C11 and native output semantics as equivalent `.llir`.

## LLIR-1.7 Compatibility & Versioning

- **MAJOR:** Breaking grammar changes, removed opcodes, changed type/ABI layouts, or weakened capability checks.
- **MINOR:** Backward-compatible opcodes, `std/` modules, or opt-in flags.
- **PATCH:** Bug fixes, bounds/security hardening, performance optimizations preserving semantics, and diagnostic improvements.
