# LLIR language compatibility and regression matrix

This matrix maps the documented source surface to the regression suites that currently exercise it. It is a navigation aid, not a claim that every semantic edge case is covered. When behavior changes, update the specification, the relevant test, and this matrix in the same change.

## Source forms and core semantics

| Surface | Contract reference | Regression coverage |
|---|---|---|
| S-expression syntax, comments, strings, numeric boundaries, malformed input, parser limits | [v0.2 historical specification](llir-v0.2-spec.md), [dual-source syntax](DUAL_SOURCE_SYNTAX.md) | `llir-syntax/tests/parser_tests.rs` |
| `.llir` and `.llh` parsing and round-trip conversion | [dual-source syntax](DUAL_SOURCE_SYNTAX.md), [conversion protocol](SOURCE_CONVERSION_PROTOCOL.md) | `llir-syntax/tests/convert_tests.rs`, `llirc/tests/convert_cli_tests.rs` |
| Imports, path confinement, cycles, cumulative source/token budgets | [module contract](M1_MODULE_CONTRACT.md) | `llir-syntax/tests/parser_tests.rs`, `llirc/tests/cli_e2e_tests.rs` |
| Functions, calls, variables, arrays, arithmetic, comparisons, loops, branches, return/break/continue | Current parser/codegen behavior; historical forms in [v0.2 specification](llir-v0.2-spec.md) | `llirc/tests/codegen_tests.rs`, `llirc/tests/float_division_tests.rs`, `llirc/tests/route_dispatch_tests.rs` |
| Dynamic strings, vectors/maps, JSON, time, regex/CSV, and error results | [v0.2 historical specification](llir-v0.2-spec.md), [technical guide](LLIR_TECHNICAL_GUIDE.md) | `llirc/tests/v02_features_tests.rs`, `llirc/tests/result_tests.rs`, `llirc/tests/uuid_tests.rs` |
| Struct typing, field access and mutation, shared values and worker safety | [memory model](M2_MEMORY_MODEL.md) | `llirc/tests/struct_tests.rs`, `llirc/tests/memory_rc_tests.rs`, `llirc/tests/runtime_thread_concurrency_tests.rs` |

## Runtime and platform forms

| Surface | Contract reference | Regression coverage |
|---|---|---|
| HTTP client/server, routes, request data, response handling, keep-alive and pipelining | [technical guide](LLIR_TECHNICAL_GUIDE.md), [web framework phase](LLIR_WEB_FRAMEWORK_PHASE.md) | `llirc/tests/security_audit_tests.rs`, `llirc/tests/m3_http_concurrency_tests.rs`, `llirc/tests/ev_fast_path_tests.rs`, `llirc/tests/web_*_tests.rs` |
| SQLite and filesystem-root enforcement | [deployment operations](WEB_DEPLOYMENT_OPERATIONS.md), [security audit](security-and-memory-audit.md) | `llirc/tests/sqlite_reuse_tests.rs`, `llirc/tests/security_audit_tests.rs`, `llirc/tests/security_adversarial_tests.rs` |
| FFI and native library boundaries | [ecosystem policy](ECOSYSTEM_AND_SEMVER_POLICY.md) | `llirc/tests/ffi_tests.rs`, `examples/ffi_pinned_adapter/` |
| Threading, synchronization, channels and worker lifecycle | [technical guide](LLIR_TECHNICAL_GUIDE.md) | `llirc/tests/concurrency_sync_tests.rs`, `llirc/tests/runtime_thread_concurrency_tests.rs`, `llirc/tests/runtime_once_tests.rs` |
| Android library ABI and platform bridges | [ABI v2 contract](ANDROID_MODULE_ABI_V2.md), [Android support decision](ANDROID_SUPPORT_DECISION.md) | `llirc/tests/android_abi_tests.rs`, `android_bridge_tests.rs`, `android_audio_tests.rs`, `android_net_tests.rs`, `android_framework_tests.rs` |
| Desktop UI and SDL3 adapter | [M4 gate](M4_DESKTOP_PROTOTYPE_GATE.md), [M4–M6 summary](M4_M6_COMPLETION_SUMMARY.md) | `llirc/tests/m4_desktop_gate_tests.rs`, `llirc/tests/m6_benchmark_tests.rs` |

## Tooling and verification

| Surface | Regression coverage |
|---|---|
| Diagnostics, capability enforcement, CLI, manifests, package metadata, LSP and watch mode | `llirc/tests/cli_e2e_tests.rs`, `llirc/tests/m5_cli_tests.rs`, `llirc/tests/m5_packaging_e2e_tests.rs` |
| Generated C strict compilation, sanitizers, malformed-input and security regressions | `llirc/tests/security_audit_tests.rs`, `llirc/tests/security_adversarial_tests.rs`, C sanitizer cases across integration suites |
| Full supported host matrix | Windows and Linux workspace CI in `.github/workflows/ci.yml` |

## Normative `LLIR-1.*` mapping

Every section ID in [LLIR_V1_LANGUAGE_REFERENCE.md](LLIR_V1_LANGUAGE_REFERENCE.md) maps to concrete positive, negative, and boundary test suites below (checked by `scripts/check_docs_consistency.py`).

| Spec ID | Surface | Positive & boundary tests | Negative / error tests |
|---|---|---|---|
| `LLIR-1.1` | Lexical structure, UTF-8, comments, strings, bounds (`16 MiB`, nesting depth) | `llir-syntax/tests/parser_tests.rs` | `parser_tests.rs` (malformed input, over-limit, C-injection rejection) |
| `LLIR-1.2` | Program structure, `(Import ...)`, library mode | `llirc/tests/cli_e2e_tests.rs`, `llirc/tests/android_abi_tests.rs` | `parser_tests.rs` (path escape, cycles, depth `> 16`) |
| `LLIR-1.3` | Scalar, container, `Struct`, `Result`, `Dyn`, `Bytes`, `LlirAbiHandle` types | `llirc/tests/codegen_tests.rs`, `struct_tests.rs`, `v02_features_tests.rs`, `android_abi_tests.rs` | `android_abi_tests.rs` (`rejected_dynamic.llir`, `rejected_top_level_state.llir`) |
| `LLIR-1.4` | Functions, control flow, expressions, `ByteAt`, `Chr`, `StrBuf`, `FSumInts`, `Enum`/`Variant`/`Match` | `llirc/tests/codegen_tests.rs`, `float_division_tests.rs`, `cli_e2e_tests.rs` (`test_cli_byte_at_and_chr_primitives`, `test_cli_strbuf_growth_and_stale_handle_safety`, `test_cli_fsum_ints_streaming_and_cap_gate`, `test_cli_tagged_union_enum_variant_and_match`) | `cli_e2e_tests.rs` (undeclared identifiers, stale/double-free `StrBuf`, `--cap=none` `FSumInts`, non-exhaustive `Match`) |
| `LLIR-1.5` | `Result`/`Try`, `--cap` (`net`, `sqlite`, `gpu`, `sh`, `fs`, `ffi`, `env`), `llir.toml` SHA-256 | `llirc/tests/result_tests.rs`, `m5_cli_tests.rs`, `m5_packaging_e2e_tests.rs` | `cli_e2e_tests.rs` (`E_CAPABILITY` with `line:col`), `m5_cli_tests.rs` (path escape & non-hex `git` rev) |
| `LLIR-1.6` | Dual-source `.llir` / `.llh` round-trip & direct build | `llir-syntax/tests/convert_tests.rs`, `llirc/tests/convert_cli_tests.rs` | `convert_cli_tests.rs` (no-clobber & invalid syntax refusal) |
| `LLIR-1.7` | Compatibility & SemVer policy | [ECOSYSTEM_AND_SEMVER_POLICY.md](ECOSYSTEM_AND_SEMVER_POLICY.md), `examples/ffi_pinned_adapter/` | `scripts/check_docs_consistency.py` |

## Coverage limitations

- The v0.2 document is explicitly historical and is not the complete normative specification for v1.0.0. Use current compiler behavior, this matrix, and focused tests together.
- Test-file mapping indicates where regression cases live. It does not mean every opcode, operating-system branch, or failure condition in that area has an individual test.
- Android remains experimental. Host tests and a single API 36 phone probe do not establish two-device or API 37+ support.
- Benchmark fixtures test their named workload only. See each report for compiler/runtime versions, CPU placement, sample counts, and limitations.
