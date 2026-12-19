# LLIR Standard Library, Ecosystem, and Repository Boundary Policy (Gate 4)

**Last reviewed**: 2026-12-18

## 1. Standard Library Semver and Deprecation

- **Core `std/*.llir` & `std/web/*.llir` & `std/android/*.llir`**:
  - **MAJOR**: Removing a documented function/constant, changing parameter/return types, or weakening a safety/capability guarantee.
  - **MINOR**: Adding new modules or backward-compatible helper functions.
  - **PATCH**: Bug fixes, bounds hardening, or diagnostic improvements preserving documented behavior.
- **Deprecation**: Deprecated functions remain available for at least one MINOR release with a documented replacement in `docs/` before removal in the next MAJOR release.

## 2. Dependency Update and License Policy

- All optional C runtime dependencies (SQLite, OpenSSL, libcurl, SDL3, Android NDK/AAudio) are inventoried with licenses and support boundaries in [LLIR_DEPENDENCY_INVENTORY.md](LLIR_DEPENDENCY_INVENTORY.md).
- Security fixes for pinned toolchains or C adapters are applied as PATCH updates with SHA-256 verification (see `.github/workflows/ci.yml` for pinned `llvm-mingw` SHA-256).
- Third-party native adapters must use narrow typed FFI wrappers (see [examples/ffi_pinned_adapter](../examples/ffi_pinned_adapter/README.md)) and optional linking (`--cap=ffi`) so non-FFI executables remain unaffected.

## 3. Package & Lockfile Policy (`llir.toml` / `llir.lock`)

- `llir.toml` declares project `name`, `entry`, `cap`, and optional flags; `llir.lock` pins exact dependency revisions and SHA-256 checksums for reproducible builds (`llirc verify` / `test_cli_manifest_lockfile_generation_and_verification`).

## 4. Repository Boundaries & Public History Hygiene

- Keep `llir-syntax`, `llirc`, C runtime (`crates/llirc/src/rt/`), and `std/` together while compiler/runtime release units are coupled.
- Do not split `website/` or `templates/android/` into standalone repositories until independent CI, asset URLs, release cadence, and device-matrix ownership stabilize.
- `.gitignore` excludes build artifacts (`target/`, `*.exe`, `*.o`, `*.out`), databases (`*.db`, `kv_*.dat`), logs (`*.log`), and private operator data (`oracle_ports/`, `personal_ai_data/`). Never commit secrets, API tokens, `.env` files, or private service ports.
