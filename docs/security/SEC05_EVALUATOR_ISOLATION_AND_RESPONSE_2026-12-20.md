# Untrusted Evaluator Isolation & Security Response Drill (SEC05 / SEC06 / SEC08)

**Date:** 2026-12-20  
**Companion doc:** [B7_TRUST_BOUNDARIES_2026-12-19.md](B7_TRUST_BOUNDARIES_2026-12-19.md)

## SEC05 — Evaluator Isolation Policy (Untrusted Generated Code)

LLIR compile-time `--cap` flags restrict emitted opcodes, **not** arbitrary native code once compiled or linked with FFI. Untrusted generated programs (such as LLM outputs in `D2`) must run inside an OS-isolated worker with:

1. **No host secrets**: Clear environment (`env -i` / explicit allowlist); never pass `OMNIROUTE_API_KEY`, `D2_API_KEY`, SSH keys, or tokens into the compile/run child process.
2. **Offline network namespace**: Run with `--cap=none` (or task-exact cap) and disable egress at the OS/container layer (`--network=none` on Linux).
3. **Read-only toolchain & confined workspace**: Mount `llirc` read-only; run each attempt in a disposable temp directory with `LLIR_FS_ROOT` set to that directory.
4. **Hard resource limits**: Wall timeout (`10 s` default), memory ceiling (`256 MiB`), CPU quota (`1` core), stdout/stderr capture truncation (`64 KiB`), and process-group kill on timeout so no orphan children remain.

## SEC08 — Synthetic Security Response Drill

Scenario: *Synthetic report of a missing `--cap=env` gate on a hypothetical new opcode `EnvKeys`.*

1. **Triage (< 24h)**: Confirm privately with a minimal 3-line reproducer under `--cap=none`; classify severity (`P1` boundary bypass).
2. **Affected-version check**: Inspect `crates/llirc/src/codegen.rs::required_capability_for_opcode` and `docs/CAPABILITY_MANIFEST.json`.
3. **Fix & regression test**: Add opcode → `Some("env")` mapping, add negative CLI test expecting `E_CAPABILITY` with exact `line:col`, verify on Windows and WSL.
4. **Release & guidance**: Rebuild signed immutable artifacts from a clean revision, note affected versions and upgrade command, and leave previous known-good installers available for rollback.
