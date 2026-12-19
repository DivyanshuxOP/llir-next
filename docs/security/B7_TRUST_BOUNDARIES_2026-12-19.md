# B7 Trust Boundaries & Security Architecture (2026-12-19)

| Boundary | Enforcement Mechanism | Denied / Malicious Inputs Rejected | Verification |
|---|---|---|---|
| **Build inputs & source** | Cumulative `16 MiB` source cap, token limit, nesting depth cap (`MAX_CODEGEN_DEPTH`), identifier C-keyword/injection filter | Oversized inputs, deep nesting, malformed UTF-8, injected C tokens | `llir-syntax/tests/parser_tests.rs`, `scripts/benchmark_compiler_f1.py` |
| **Imports** | Canonicalized project-root confinement; max import depth `16`; cycle detection | `..` traversal, absolute paths, symlink escapes, cycles | `parser_tests.rs`, `cli_e2e_tests.rs` |
| **Packages (`llir.toml`)** | Self-contained SHA-256 (`sha256:<64-hex>`) covering `llir.toml`, `*.llir`, `*.llh`; `git` `rev` requires 40/64-char hex commit SHA | Absolute or `..` `dep.path`, floating branch/tag refs, tampered lock digests | `m5_cli_tests.rs`, `m5_packaging_e2e_tests.rs` |
| **Capabilities (`--cap`)** | Opt-in gating for `net`, `sqlite`, `gpu`, `sh`, `fs`, `ffi`, `env`; compile-time `E_CAPABILITY` with `line:col` | Unrequested shell, filesystem, network, SQLite, env, FFI, or GPU opcodes | `codegen.rs::validate_capabilities_with_spans`, `cli_e2e_tests.rs`, `scripts/f9_task_corpus.py` |
| **FFI (`rt_ffi.c`)** | Generation-checked handle table (`LLIR_FFI_SLOT_CAP = 128`, `(lib_slot, lib_gen)`) | Raw pointer forgery, stale handle use, double unload | `ffi_tests.rs` |
| **Android ABI v2** | Bounded `Bytes` (`4 MiB` cap), opaque generation-checked `LlirAbiHandle`, drain/re-init gate, strict ABI version check (`LLIR_MODULE_ABI_VERSION == 2U`) | Oversized buffers, null payloads, stale/type-mismatched handles, table exhaustion | `android_abi_tests.rs` (11/11 Windows + Linux ASan/UBSan) |
| **Network & TLS (`rt_ws.c`, `rt_http_client.c`)** | `TLS1_2_VERSION` (`0x0303`) minimum enforced via `SSL_CTX_ctrl` (fails closed without it); bounded headers/bodies; request-array OOM handling | TLS downgrade, header/body smuggling, unbounded OOM | `security_audit_tests.rs`, `security_adversarial_tests.rs` |
| **Untrusted program execution** | **Compile-time capabilities are NOT a sandbox for arbitrary native code.** Untrusted programs or FFI libraries require OS-level isolation (containers, seccomp/AppArmor, VM, or unprivileged user). | — | Documented requirement |

## Dependency & Disclosure Notes

- **Compiler dependencies**: Managed via `Cargo.lock` (`SHA-256: 325f2b7976baccc4df753ac21d2fbdfa6b0ada617a23c445cdee28a594d8615c`).
- **Optional native libraries**: `libsqlite3-dev`, `libcurl4`, `libssl-dev`, `libncursesw6` (Linux); `llvm-mingw` UCRT `20261215` pinned by SHA-256 in `.github/workflows/ci.yml` (Windows).
- **Open review item**: Assign a named dependency-update owner and publish a security disclosure email/policy before public v1.0 tagging.
