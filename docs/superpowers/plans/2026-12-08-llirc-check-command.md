# LLIR Check Command Implementation Plan

> **For agentic workers:** Follow this focused plan with test-driven development. No commits/pushes.

**Goal:** Add `llirc check <input.llir>` to validate parse, semantic/codegen, and capability rules without invoking the platform C compiler or producing a binary.

**Architecture:** Reuse `read_and_parse` and the compiler's existing C-emission validation with the requested capability set; discard the generated C string and return success. Keep `run`, `watch`, `-c`, and default native compilation behavior unchanged.

**Tech Stack:** Rust CLI, `llirc::codegen::Compiler`, integration tests using `CARGO_BIN_EXE_llirc`.

**Spec:** [LLIR Product Roadmap, M1](../../LLIR_PRODUCT_ROADMAP.md); [Capability Inventory](../../LLIR_CAPABILITY_INVENTORY.md).

## Global Constraints

- `check` must not create a C file, object, or native executable.
- It must apply `--cap` and `--fs-root` options using the same parsing/validation path as compilation.
- It must report syntax/compiler errors to stderr and return nonzero.
- Existing commands and output semantics remain unchanged.
- No commit, push, tag, publication, or deployment.

## Review Focus

1. A valid file passes but accidentally invokes the native compiler — assert no default output executable is created.
2. Invalid LLIR passes parsing but fails semantic/codegen validation — assert nonzero exit.
3. A disabled capability is accepted — assert `--cap=none` rejects an `fs` opcode.
4. `check` mode accidentally falls through to `run`, `watch`, or binary compilation — include help/command-mode and no-output assertions.

---

### Task 1: Add check-mode integration coverage

**Files:** Modify `crates/llirc/tests/cli_e2e_tests.rs`.

- [x] Test a valid LLIR file exits zero and creates no default executable.
- [x] Test a type-invalid LLIR file exits nonzero.
- [x] Test `--cap=none` rejects an `fs` opcode in check mode.
- [x] Run the focused tests before implementation; all three failed because the CLI treated `check` as an input filename.

### Task 2: Implement and expose check mode

**Files:** Modify `crates/llirc/src/main.rs`.

- [x] Parse `check` as a mode before file-option processing.
- [x] After `read_and_parse`, call `Compiler::emit_thin_c_with_caps(&program, Some(&spans), caps)` and discard the generated C string.
- [x] On success, print `Checked <path> successfully` and exit zero; on error, print the existing `Compilation Error` form to stderr and exit nonzero.
- [x] Add check syntax to `print_usage`.
- [x] Re-run the focused tests; all three pass. The help-output assertion also passed after a deliberate fail/restore check.
- [x] Run formatting, strict Clippy, and full Windows/WSL workspace suites.

**Completion gate:** Focused tests pass; existing CLI tests pass; no binary/C output is produced by check; Windows/Linux suites are green. Explain that check validates LLIR-to-C generation but does not compile the generated C.

**Result:** PASS. `cargo fmt --all -- --check` and strict Clippy passed; Windows workspace tests passed 163/163 and WSL tests passed 160/160. No code was committed or pushed.
