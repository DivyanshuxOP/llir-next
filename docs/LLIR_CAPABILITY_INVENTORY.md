# LLIR Capability Inventory

**Baseline:** tagged `v1.0.0` at `2110c66` plus the current uncommitted working-tree changes
**Checked:** 2026-12-18
**Purpose:** distinguish working compiler/runtime features from prototypes and product gaps before scheduling new work.

This inventory reflects repository source, examples, integration tests, and CLI help output. “Present” means a form/runtime path exists. “Verified” means named checks exercise it; that does not mean every edge case or platform is covered. “Prototype” means an operation exists but a supported, production workflow is not established.

## Current position

LLIR is a native language/compiler foundation that emits C11. It already handles CLI programs, HTTP services, and early web starter applications, with a broad set of runtime opcodes. The main gaps toward the product vision are compiler/tooling ergonomics, a defined safe-default language model, packages/modules as a user-facing ecosystem, production-ready integrated web/app frameworks, and tested non-Windows/Linux targets.

The CLI (`llirc --help`) exposes native compilation, `check`, `build` (`--target=host|android`), `init --android`, `fmt`, `test`, `inspect`, `explain`, `verify`, `bench`, `lsp`, `run` (`--target=host|android`), `watch`, standalone C emission (`-c`), `--library --target=android`, `--fast`, `--gui`, and `--cap`. See [`main.rs`](../crates/llirc/src/main.rs).

## Language and compiler

| Capability | Status | Evidence / limits |
|---|---|---|
| Prefix syntax, lexer/parser, AST, source spans | Present and tested | [`llir-syntax`](../crates/llir-syntax/src/), parser tests in that crate |
| Static type analysis and C11 native code generation | Present and tested | [`codegen.rs`](../crates/llirc/src/codegen.rs), compiler/codegen tests |
| Functions, calls, conditionals, loops, threads, imports | Present | Opcodes in [`ast.rs`](../crates/llir-syntax/src/ast.rs); import is source inclusion, not dependency/package resolution |
| Arrays, dynamic vectors/maps, typed `Struct`, `Result`/`Try` | Present and tested | [`struct_tests.rs`](../crates/llirc/tests/struct_tests.rs), [`result_tests.rs`](../crates/llirc/tests/result_tests.rs), feature tests |
| Compact parser representation and source-token copy reduction | Partial | Owned-token move and parser throughput benchmark exist; lexer still materializes tokens/spans; allocations and peak RSS are not comprehensively measured |
| Machine-readable diagnostics | Present and tested | `--diagnostics=json` emits schema-versioned JSON (`schema_version: 1`) with `code` (`E_SYNTAX`, `E_TYPE`, `E_CAPABILITY`, `E_IO`, etc.), `phase`, `severity`, `file`, `line`, `column`, and `message`; tested in [`cli_e2e_tests.rs`](../crates/llirc/tests/cli_e2e_tests.rs) |
| Typed intermediate representation | Partial/internal | Type metadata/lowering exist inside [`codegen.rs`](../crates/llirc/src/codegen.rs); no separately stabilized backend-neutral IR contract |
| Optimization profile / alternative backend | Not started | Current generated-code path is C11 plus platform C compiler; no LLVM/Wasm production backend |

## Developer and agent tools

| Capability | Status | Evidence / limits |
|---|---|---|
| Compile, run, watch, emit C | Present | `llirc --help`; CLI end-to-end tests in [`cli_e2e_tests.rs`](../crates/llirc/tests/cli_e2e_tests.rs) |
| Canonical formatter | Present and tested | `llirc fmt <input.llir> [--check] [--stdout]` backed by [`formatter.rs`](../crates/llir-syntax/src/formatter.rs) |
| Check-only command without native link | Present and tested | `llirc check [input.llir] [--cap=...] [--fs-root=...]`; validates parsing, codegen, and capability rules without compiling emitted C or linking a binary |
| Test runner for LLIR projects | Present and tested | `llirc test [path] [--filter=...] [--json]` discovers `test_*.llir`/`*_test.llir` files, compiles and runs them, and reports structured results |
| Language server | Present (prototype) | `llirc lsp` stdio JSON-RPC server in [`lsp.rs`](../crates/llirc/src/lsp.rs) supporting `publishDiagnostics`, `formatting`, `documentSymbol`, `hover`, `definition`, and `completion` |
| Project manifest and standard library | Present and tested | `llir.toml` + `llir.lock` + `llirc build` ([`manifest.rs`](../crates/llirc/src/manifest.rs)) and embedded `std/` modules (`std/test.llir`, `std/cli.llir`, `std/json.llir`, `std/http.llir`, `std/http_client.llir`, `std/sqlite.llir`, `std/fs.llir`, `std/env.llir`, `std/result.llir`, `std/path.llir`, `std/strings.llir`, `std/log.llir`, `std/crypto.llir`, `std/net.llir`, `std/sync.llir`, `std/channel.llir`, `std/task.llir`, `std/ffi.llir`); central package registry remains deferred |
| Agent capability/task benchmark | Not found | Existing token script is a tiny source-text comparison, not a repeatable coding-task evaluation |

## Runtime and security

| Capability | Status | Evidence / limits |
|---|---|---|
| CLI args, environment, filesystem/process/time operations | Present | Opcodes in [`ast.rs`](../crates/llir-syntax/src/ast.rs), CLI/runtime tests |
| HTTP/1.1 server, routing, TLS, request IDs/headers, binary response/file response | Present and tested | [`security_audit_tests.rs`](../crates/llirc/tests/security_audit_tests.rs), [`route_dispatch_tests.rs`](../crates/llirc/tests/route_dispatch_tests.rs) |
| Windows IOCP and Linux epoll event loops | Present on primary targets | Runtime in [`rt_net_sql.c`](../crates/llirc/src/rt/rt_net_sql.c); Windows/Linux integration runs; TLS uses a separate server path |
| HTTP client, WebSockets, SQLite | Present | Runtime source and targeted feature/security tests; platform/library behavior differs |
| JSON, CSV, regex, SHA/HMAC, Base64, UUID | Present and tested | Runtime source plus [`base64_tests.rs`](../crates/llirc/tests/base64_tests.rs), [`uuid_tests.rs`](../crates/llirc/tests/uuid_tests.rs), and security tests |
| Capability restriction and filesystem root | Present for supported LLIR opcodes | `--cap` (`net`, `sqlite`, `gpu`, `sh`, `fs`, `ffi`, `all`, `none`), `--fs-root`; these do not sandbox arbitrary generated/native C |
| Concurrency, channels, HTTP wrappers, and native C FFI (M3.1–M3.3) | Present and tested | `std/sync.llir` (`Mutex*`), `std/channel.llir` (`Chan*`), `std/task.llir` (`WaitTasks`), `std/http.llir` (request/response/JSON wrappers), and `std/ffi.llir` (`FFIOpen`, `FFISym`, `FFICall0..2`, `FFIClose`, gated by `--cap=ffi`); verified in [`m3_http_concurrency_tests.rs`](../crates/llirc/tests/m3_http_concurrency_tests.rs), [`ffi_tests.rs`](../crates/llirc/tests/ffi_tests.rs), and [`cli_e2e_tests.rs`](../crates/llirc/tests/cli_e2e_tests.rs) |
| Request/loop arenas and bounded HTTP queues/bodies/responses | Present | Runtime and compiler tests; ownership remains a C implementation concern |
| Language-wide memory safety | Not provided | Runtime is C with explicit ownership/promotion/arena rules; sanitizers/tests reduce risk but do not prove memory safety |
| Security fuzzing and regression suite | Partial | Existing security integration/fuzz harnesses exercise important cases; continuous coverage and cross-target fuzzing need expansion |

## Product targets

| Target area | Status | What is still required |
|---|---|---|
| CLI tools/scripts | Present foundation | Standard modules, project structure, error ergonomics, formatter/check/test tools, package story, agent task evidence |
| HTTP APIs and web apps | W1–W5 implementation with starter apps | Broader framework integration coverage, security audit depth, measured production workloads, TLS/reverse-proxy staging |
| Website framework | W1–W5 early implementation | `std/web` helpers and server-rendered starters cover response headers, cookies, forms/CSRF, escaping, static assets, SQLite, progressive enhancement, and E2E tests. Production deployment guidance, broader framework APIs, TLS/reverse-proxy staging, and workload evidence remain |
| Browser automation (“browsing”) | Not found | Separate HTTP fetching from controlling a real browser; likely an adapter to a maintained protocol/runtime |
| Desktop applications | Present (M4–M5 foundation) | Win32 native controls (`--gui`, `rt_ui.c`), dynamic SDL3 2D/GPU adapter (`rt_ui_sdl3.c`, `std/ui_sdl3.llir`), declarative widgets (`std/ui.llir` including `ui_text_input`, `ui_scroll_list`, `ui_atlas_text`), `examples/m5_desktop.llir`, and signed ZIP packaging (`scripts/package_app.py`, `docs/M5_PACKAGING.md`), verified in [`m4_desktop_gate_tests.rs`](../crates/llirc/tests/m4_desktop_gate_tests.rs) and [`m5_packaging_e2e_tests.rs`](../crates/llirc/tests/m5_packaging_e2e_tests.rs) |
| Android applications | Experimental ABI v2 and template integrations; not a supported release target | `--library --target=android`, `llirc init --android`, and NDK `arm64-v8a` / `x86_64` builds exist. ABI v2 has bounded bytes, generation-checked handles, call admission/drain, and borrow/release lifetime APIs. The template connects lifecycle and permission callbacks, NSD resolution, and dirty-mask UI updates through Java/JNI. Audio, local-network, storage, notification, and job APIs have selected bridge implementations and host/device probes. Two-device discovery/audio, API 37+ behavior, lifecycle recovery, broad device coverage, and reusable high-level LLIR APIs remain open. See [M8 Android phase](M8_ANDROID_PHASE.md), the [A1–A14 plan](superpowers/plans/2026-12-15-llir-android-framework-a1-a10.md), and [Android A9 report](performance/android-framework-a9.md). |
| GPU compute | Present as an operation family | This is not a general 2D/3D renderer or portable application graphics stack |
| Rendering framework | Not found | Select first use case and adopt a maintained backend behind a tested adapter |

## Platforms and release evidence

- **Primary targets:** Windows x86_64 and Linux x86_64. On 2026-12-18, formatting, strict Clippy, and the full workspace tests passed on Windows and WSL Ubuntu 24.04. Platform-specific cases are cfg-skipped where unsupported.
- **Other targets:** no macOS, Android, or iOS release-level build/package/test workflow is established in this repository.
- **Performance:** current HTTP/parser comparisons are fixture-specific. Current evidence does not establish general superiority to Rust; measurements and limits are in the [performance roadmap](LLIR_PERFORMANCE_MATURITY_ROADMAP.md).

## Highest-priority gaps

1. Freeze semantics and ownership contracts before adding lots of syntax, packages, or FFI.
2. Add phase-specific compiler timing, memory measurements, and a repeatable agent-authored task corpus.
3. Create agent-ready build/check/format/test/editor tooling and stable structured diagnostics.
4. Make safe defaults and errors explicit in the language/runtime while preserving low-level control for measured hot paths.
5. Continue hardening the delivered CLI/API and W1–W5 web slices with deployment-like workloads and operator exercises.
6. Keep desktop and Android as optional adapters. Advance Android only through ABI, device, lifecycle, packaging, and supported-version gates.

Update this inventory when a capability gains a user-facing workflow and tests. Opcode existence alone does not upgrade a prototype to a supported product feature.

## Evidence links

- [v1.0.0 release notes](releases/v1.0.0-release-notes.md)
- [Technical guide](LLIR_TECHNICAL_GUIDE.md)
- [Product roadmap and timeline](LLIR_PRODUCT_ROADMAP.md)
- [Universal-language research](performance/llir-universal-language-research-2026-12-08.md)
- [Security and memory audit](security-and-memory-audit.md)
