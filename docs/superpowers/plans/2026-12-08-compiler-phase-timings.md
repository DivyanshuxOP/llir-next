# Compiler Phase Timings Plan

> Keep the instrumentation opt-in. Do not commit, publish, or deploy.

## Goal

Provide reproducible compiler measurements that distinguish source/import work, lexing, parsing, code generation, runtime-cache preparation, native compile/link, generated source size, compiler token count, and process peak RSS.

## Implemented slice

- [x] Add `--timings=json` to `llirc check`, C emission, and native compile/run-build commands.
- [x] Write one schema-versioned JSON object to stderr; keep normal stdout behavior unchanged.
- [x] Time parser import/read, lexer, and parser phases and count cumulative imported source bytes/tokens.
- [x] Time code generation, cached runtime preparation, and combined native compile/link.
- [x] Split codegen timing into setup, function type inference, symbol/worker/global analysis, and C lowering/emission.
- [x] Report generated C bytes and peak RSS on Windows/Linux (or `null` when unavailable).
- [x] Cover check and native compile output; cover imported-source counts in parser tests.
- [x] Report whether runtime object/archive caches were already present and the selected native compiler/linker commands.
- [x] Extend the corpus to native compile/link mode, recording output binary size and cache state; collect Windows and WSL2 native-filesystem samples.

## Known measurement boundaries

- `analysis` aggregates `codegen_setup`, `type_inference`, and `symbol_analysis` from explicit boundaries in the current single-pass codegen function.
- `codegen_setup` includes capability validation and C preamble preparation; `type_inference` includes function collection and iterative signature inference; `symbol_analysis` covers scopes, workers, promoted globals, and validation.
- `codegen` remains the end-to-end span around both subphases, so small timer/setup gaps are expected.
- The native C compiler and linker are one subprocess and are reported together.
- Runtime cache timing includes cache lookup/build preparation; `runtime_cache_hit` is true only when all required object/archive artifacts existed before lookup.
- `native_compiler` and `native_linker` identify the selected command names, not resolved executable paths or tool versions.
- Failed parse/codegen/native builds do not yet emit partial timing records.
- `watch` is not yet instrumented per rebuild.
- This is compiler-process peak RSS, not generated-program RSS; report those separately in workload benchmarks.

## Follow-up

1. Measure native compilation and linking separately only if the toolchain can be invoked in separate stages without changing current flags, cache semantics, or diagnostics; otherwise retain the combined driver measurement and document why.
2. Add structured error timing records and per-rebuild watch output.
3. Extend the corpus to a native Linux host and representative application workloads; the current Linux rows were collected under WSL2.
4. Interleave Windows/Linux repetitions and pin CPU resources before setting optimization thresholds.

## Verification

- Focused CLI tests verify opt-in output, stderr placement, phase/schema fields, no change to check output, and native compiler timing fields.
- Timed native compile reports cache state and compiler/linker identity; check-mode records these as `null`.
- Parser test verifies imported file bytes, cumulative tokens, lex timing, and parse timing.
- Run formatting, strict Clippy, full Windows tests, and full Linux/WSL tests.
