# LLIR Web Framework Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use `superpowers:executing-plans` or `superpowers:subagent-driven-development` to implement this plan task-by-task. Steps use checkbox syntax.

**Goal:** Build an optional LLIR web framework for safe server-rendered frontend pages and native HTTP backends on Windows and Linux.

**Architecture:** Keep HTTP framing, TLS, routing, resource limits, and rooted file access in the C runtime. Add protocol-wide response support only where necessary, and put page rendering, forms, cookies, and conventions in separately embedded `std/web` LLIR modules. Use an optional static-asset build tool and progressive enhancement; do not add a browser runtime or plugin ABI.

**Tech Stack:** LLIR `1.0.0` compiler/runtime, C11 runtime, embedded LLIR `std/*` source modules, existing SQLite and HTTP stack, Windows and Linux toolchains, optional Vite build-time assets, optional self-hosted HTMX after dependency review.

**Spec:** [LLIR Web Framework Phase](../../LLIR_WEB_FRAMEWORK_PHASE.md)

**Status (2026-12-11):** W1–W5 implementation and focused tests are reported complete. Windows `fmt`, Clippy, and `web_starter_e2e_tests` (1/1) passed; WSL `web_starter_e2e_tests` (1/1) passed. The final M7 gate is still open: this report does not include the full workspace suites, the five-run matched benchmark, or the fixed agent-authoring evaluation. See the phase spec for the exact remaining gates.

## Global Constraints

- Windows and Linux are the first supported targets.
- Keep web features opt-in; the minimal server must not gain an unused framework runtime cost.
- Preserve `runtime_fwd.h` / `rt_prelude.h` declarations and standalone `-c` parity for every runtime change.
- Every C change compiles with `-std=c11 -Wall -Wextra -Werror` and runs sanitizer coverage.
- Preserve the current route trie, request limits, deadlines, request arenas, and `--fs-root` containment.
- Do not add an ORM, package registry, plugin ABI, browser runtime, or multipart upload support in this phase.
- Keep HTTP status/framing semantics in the core runtime; do not build a second HTTP implementation in `std/web`.
- Retain binary lengths; never treat body/file bytes as NUL-terminated text.

## Review Focus

- Header values containing CR/LF or control bytes must be rejected before any response bytes are written.
- Multiple `Set-Cookie` headers must remain distinct; a response cannot silently merge or drop cookies.
- Untrusted values in HTML text/attributes/URLs must not become executable markup or script.
- Oversized and malformed forms must be rejected within existing request/body budgets without unbounded allocation.
- Concurrent requests must not share response headers, session data, or render buffers.

---

### Task 1: Freeze API and renderer choice (W0)

**Files:**
- Modify: `docs/LLIR_WEB_FRAMEWORK_PHASE.md`
- Modify: `docs/llir-web-framework-background.md`
- Create: `crates/llirc/tests/web_contract_tests.rs`

**Interfaces:**
- Produces: final response-header contract, template/view contract, per-request response state model, initial benchmark baselines.

- [ ] Record baseline output size, RSS, latency, and throughput for existing minimal API and server-rendered prototype on Windows/Linux.
- [x] Implement the constrained source-level renderer and add text/attribute/URL escaping regression coverage.
- [x] Keep rendering opt-in with no vendored renderer dependency; record the selected API and security model in the phase spec.
- [x] Update the phase spec with the selected implementation and current capability boundaries.

Expected gate: a reviewed API and threat model, with renderer and response-state designs written down before runtime edits.

### Task 2: Add request-scoped response headers (W1)

**Files:**
- Modify: `crates/llirc/src/rt/rt_net_sql.c`
- Modify: `crates/llirc/src/rt/rt_prelude.h`
- Modify: `crates/llirc/src/runtime_fwd.h`
- Modify: `crates/llirc/src/codegen.rs`
- Create: `crates/llirc/tests/web_response_tests.rs`

**Interfaces:**
- Produces: proposed opcode `(RespHeader name value)` with `Int` success/error result, scoped to the active request's response builder; repeated fields are allowed and order is preserved.
- Consumes: existing `Resp`, `RespFile`, `llir_sock_write`, request context, and response budgets.

- [x] Add regression tests for valid headers, repeated `Set-Cookie`, header order, invalid names/values, oversized values, and bounded header staging.
- [x] Implement request-scoped response-header staging and emission through `Resp`/`RespFile`.
- [x] Add redirect and cookie source helpers after establishing repeated-header behavior.
- [ ] Finish the cross-platform strict C11/ASan+UBSan, pipelining, response-failure cleanup, and thin/standalone parity release checks.

### Task 3: Add safe server-rendered views (W2)

**Files:**
- Create: `std/web/http.llir`
- Create: `std/web/html.llir`
- Modify: `crates/llir-syntax/src/parser.rs`
- Create: `crates/llirc/tests/web_render_tests.rs`
- Create: `crates/llirc/tests/fixtures/web_render/`

**Interfaces:**
- Produces: namespaced `web_*` page/view helpers with bounded rendering; dynamic data is escaped in the supported context; raw HTML is not implicit.
- Consumes: renderer selected in Task 1, `Resp`, `Result`, ordinary `Fn`/`Call`, and embedded std import behavior.

- [x] Add regression tests for text, attributes, URLs, Unicode, trusted/raw HTML boundaries, and script/event-handler injection payloads.
- [x] Register the modules in the embedded stdlib and cover imports/duplicate imports.
- [x] Implement page composition and escaping helpers; untrusted values are escaped before insertion.
- [x] Compile and run view tests on Windows and Linux/WSL.
- [ ] Record generated C size, executable size, compile time, per-request bytes, latency, and peak RSS against the Task 1 baseline.

### Task 4: Add forms, validation, cookies, and CSRF helpers (W3)

**Files:**
- Create: `std/web/form.llir`
- Create: `std/web/cookie.llir`
- Create: `std/web/security.llir`
- Modify: `crates/llir-syntax/src/parser.rs`
- Create: `crates/llirc/tests/web_input_security_tests.rs`

**Interfaces:**
- Produces: bounded URL-encoded form parsing; helpers distinguish missing, malformed, duplicate, and valid fields; cookie and CSRF helpers use the core response-header contract.
- Consumes: request body caps, `HttpHeader`, `ReqHeader`, `ReqId`, `SHA256`/`HMAC`, `Result`, and Task 2 headers.

- [x] Add form-decoding and security tests for `+`/percent decoding, invalid escapes, UTF-8, duplicate keys, empty values, and configured size/content-type limits.
- [x] Add explicit validation helpers for string length, integer range, required values, and allowed choices; errors are returned as data.
- [x] Add cookie parsing/serialization with explicit `Secure`, `HttpOnly`, `SameSite`, `Path`, and expiry settings.
- [x] Add a documented CSRF token flow and tests for invalid and valid tokens.
- [ ] Ensure logs omit cookie and token values; run the full security audit on both platforms.

### Task 5: Add rooted static assets and optional browser enhancement (W4)

**Files:**
- Create: `std/web/static.llir`
- Create: `examples/web_starter/public/`
- Create: `crates/llirc/tests/web_static_tests.rs`
- Modify: `docs/LLIR_WEB_FRAMEWORK_PHASE.md`

**Interfaces:**
- Produces: a static-asset convention using rooted file access, explicit MIME/cache policy, and safe HTML-generated URLs.
- Consumes: `RespFile`, `--fs-root`, `FE`/`Dir` as appropriate, and Task 2 header support.

- [x] Add static-asset tests for normal and binary files, missing paths, encoded traversal/dotfiles, MIME, and cache behavior.
- [ ] Add explicit symlink/junction and `HEAD` parity tests before declaring the static-serving release gate complete.
- [x] Implement rooted static helper conventions; URL input is normalized before joining the configured public directory.
- [x] Keep production serving native with no Node process dependency; the starter uses regular form/navigation behavior.
- [x] Defer optional Vite/HTMX adoption; no third-party frontend runtime is required by the starter.
- [x] Document rooted asset serving and the directory-listing policy in the starter documentation.

### Task 6: Ship the Windows/Linux starter app (W5)

**Files:**
- Create: `examples/web_starter/main.llir`
- Create: `examples/web_starter/README.md`
- Create: `crates/llirc/tests/web_starter_e2e_tests.rs`
- Modify: `docs/README.md`
- Modify: `docs/LLIR_PRODUCT_ROADMAP.md`

**Interfaces:**
- Produces: a native server-rendered site with a home page, validated contact form, SQLite-backed route, JSON API, static assets, and documented config.
- Consumes: Tasks 2–5; no new runtime or language feature unless a test demonstrates a blocker.

- [x] Add E2E coverage for HTML rendering, hostile form input, CSRF, SQLite-backed persistence, JSON responses, and static files.
- [x] Compile and run the starter E2E on Windows and Linux/WSL with documented environment variables.
- [x] Run Windows `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets -- -D warnings`.
- [ ] Run the full workspace suite on Windows and Linux; focused starter E2E passing does not replace this gate.
- [ ] Run the complete strict C11/sanitizer gate on both platforms.
- [ ] Run five interleaved matched benchmark trials for the minimal API, rendered page, form submit, and static file; report p50/p95/p99, RSS, CPU/request, executable size, and compile time.
- [ ] Run a fixed agent authoring task and record model tokens, repair turns, correct behavior, tests, security findings, and time.
- [ ] Mark Phase 7 complete only if all security, resource, cross-platform, documentation, and performance gates in the spec pass.

## Verification commands

Run after each task's focused tests, then use the complete release gate:

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --locked -- --test-threads=4
```

```bash
cargo test --workspace --locked -- --test-threads=4
```

Every C-runtime test must compile generated C with `-std=c11 -Wall -Wextra -Werror`; security and ownership cases also run under ASan/UBSan where supported. Run the exact project security audit and binary E2E suites on Windows and Linux.
