# Reject Unknown LLIR CLI Options

**Goal:** Fail clearly when `llirc` receives an unsupported option instead of warning and continuing with a potentially unintended build.

**Architecture:** Keep current argument parsing; change the unknown-option branch to print an error and exit nonzero. Verify using `llirc check` so the test never creates a native output.

**Tech Stack:** Rust CLI and `cli_e2e_tests.rs`.

**Spec:** [Capability Inventory](../../LLIR_CAPABILITY_INVENTORY.md), agent-readable errors.

## Global Constraints

- Existing documented flags remain valid.
- Unknown options must never be treated as successful compilation.
- No commit or push.

## Review Focus

- Misspelled/unsupported option in check mode must return nonzero with the bad spelling in stderr.
- `--help` and documented flags keep their current behavior.

---

### Task 1: Regression test and fix

**Files:** Modify `crates/llirc/tests/cli_e2e_tests.rs` and `crates/llirc/src/main.rs`.

- [x] Add a test for `llirc check <valid-file> --llir-unknown-option`, expecting nonzero and the option in stderr.
- [x] Run the focused test and observe it fail because the CLI ignores the option.
- [x] Change the parser's unknown-option branch from warning/continue to error/exit.
- [x] Re-run the focused test; it passes.
- [x] Run formatting, strict Clippy, full Windows workspace tests, and Linux/WSL workspace tests.

**Completion gate:** Unsupported options fail closed; all existing documented CLI modes and workspace tests pass.

**Result:** PASS. Formatting and strict Clippy passed; Windows workspace 164/164; WSL workspace 161/161. No commit/push.
