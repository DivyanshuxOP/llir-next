# LLIR Web Framework Phase

**Status:** W1–W5 implementation reported complete; final phase/release gates remain open
**Planning baseline:** LLIR `1.0.0`, Windows and Linux first  
**Parent roadmap:** [LLIR Product Roadmap](LLIR_PRODUCT_ROADMAP.md)  
**Background research:** [Web framework background and architecture recommendation](llir-web-framework-background.md)

**Implementation status (2026-12-11):** `std/web/{http,html,form,cookie,security,static}.llir`, the `examples/web_starter/` app, and `web_starter_e2e_tests.rs` are present. The received verification report states Windows formatting, Clippy, and the focused starter E2E passed, and the focused starter E2E passed on WSL. The full workspace suites, complete security audit, five-run matched performance gate, and fixed agent-authoring evaluation are not recorded as complete here; do not mark M7 released until those gates have evidence.

## Goal

Make LLIR a practical language for building and deploying small full-stack websites: native backend services and server-rendered frontends, with safe forms, templates, and static assets. Keep the core HTTP runtime small, make framework pieces opt-in, and measure output size, latency, memory, and agent authoring cost.

This phase does **not** make LLIR execute inside a browser. The first frontend is HTML rendered by an LLIR server, with CSS and optional JavaScript built as static assets. A browser/Wasm target is a later compiler milestone and must pass its own portability and security gate.

## Current baseline and gaps

LLIR already has `Serve`/`ServeTLS`, compiled `Route` dispatch, request path/query/header/body access, request IDs, response capture and budgets, `RespFile`, filesystem-root containment, JSON, SQLite, and `Result`. Embedded standard-library source is resolved by `llir-syntax` from the compiler (`lookup_embedded_std` in `crates/llir-syntax/src/parser.rs`); adding a `std/web` source module therefore requires explicit registration and tests, but no package registry or runtime plugin loader.

The web layer now has an initial request-scoped response-header API `(RespHeader name value) -> Int`, exposed as `http_resp_header` in `std/http.llir`, plus opt-in HTML, form, cookie, security, and static-asset modules under `std/web/`. The header API stages up to 32 validated fields, with an 8 KiB aggregate limit, 256-byte names, and 4 KiB values; it rejects framing-owned headers and invalid control characters, preserves order and repeated fields such as `Set-Cookie`, and resets state between requests. The W1–W5 source and starter app are present; final workspace, security, and performance evidence remains a release gate.

## Architecture decision

Keep the boundary between protocol and website conventions explicit:

```mermaid
flowchart LR
  Browser[Browser]
  Assets[HTML / CSS / optional JS assets]
  WebStd[Optional embedded std/web modules]
  App[LLIR website application]
  Core[HTTP / TLS / routing / limits / filesystem containment]
  DB[(SQLite or external service)]
  Build[Optional frontend asset build tool]

  Build --> Assets
  Browser -->|HTTP| Core
  Assets -->|served as files| Core
  Core --> App
  App --> WebStd
  App --> DB
```

- **Runtime core:** owns HTTP framing, route dispatch, TLS, body/response limits, timeouts, request-local memory, safe rooted file access, and shutdown. Core additions are limited to protocol-level features with broad use, such as validated response headers and repeated `Set-Cookie` fields.
- **Optional source library:** `std/web` provides HTML rendering, form decoding/validation, cookies, security helpers, redirects, and page conventions. It is source-level and opt-in; it must not add template/session code to every executable.
- **Application code:** uses ordinary `Fn`, `Call`, `Route`, `Result`, JSON, and SQLite APIs. Middleware remains explicit and route-local until LLIR has a stable closure/composition model.
- **Frontend assets:** HTML/CSS can be served directly. A pinned build-time tool such as Vite may compile TypeScript/CSS into static files; Node or a browser engine is not a production server dependency. Optional HTMX-style interactions may be evaluated as progressive enhancement, with ordinary form/navigation fallbacks.
- **No plugin ABI or ORM in this phase:** source modules and existing SQL bindings are sufficient for the first deliverable. Do not add package-registry, dynamic plugin, ORM, or mandatory JavaScript-runtime commitments.

## Public API direction

Names are provisional until Phase W0's API review. Prefer namespaced helper functions (`web_*`) to avoid collisions in the current flattened `Import` model.

### Backend

- Preserve `Serve`, `ServeTLS`, `Route`, `Param`, `ReqMethod`, `ReqPath`, `ReqQuery`, `ReqHeader`, `ReqBody`, `ReqId`, `Resp`, and `RespFile` semantics.
- `(RespHeader name value) -> Int` stages a request-scoped response header. Current limits are 32 fields, 8192 aggregate bytes, 256 name bytes, and 4096 value bytes. Invalid token names, control bytes, and runtime-managed framing headers are rejected with `0`; repeated headers are preserved in insertion order.
- Provide small helpers for redirects, HTML/JSON errors, cookies, and request/form validation. Helpers return `Result` or an explicit status; they do not hide failures in global error state.
- Keep database access explicit through bound SQLite parameters. This phase does not add model reflection, schema generation, or migrations.

### Frontend

- Produce HTML on the server with safe defaults. Dynamic values are escaped for their output context; raw HTML is not accepted implicitly. Do not interpolate untrusted values into script, style, event-handler, or URL contexts.
- Keep page/layout/component composition in ordinary LLIR functions. The framework should support a small, reviewable template/view layer; Phase W0 chooses between a constrained renderer and a suitable existing dependency after security, footprint, and maintenance review.
- Decode bounded `application/x-www-form-urlencoded` bodies first. Multipart uploads are deferred until temporary-file ownership, quotas, cleanup, and content validation are designed.
- Serve static files only from a configured root through rooted filesystem APIs. Define path normalization, symlink/reparse behavior, dotfile policy, MIME types, cache headers, `HEAD`, and memory limits before calling the feature production-ready.
- JavaScript is optional. Progressive enhancement must leave important pages and forms usable without it. Do not advertise SPA or client-side LLIR execution in this phase.

## Delivery phases and estimate

Estimate: **7–10 calendar weeks with a small team of 2–3 contributors**, including integration and test time. For one part-time maintainer, use the roadmap's 2–3× adjustment. Re-estimate at each gate; these are planning ranges, not release promises.

| Phase | Estimate | Work | Exit gate |
|---|---:|---|---|
| **W0 — Contracts and prototype gate** | 1 week | Freeze threat model and response-header semantics; prototype template/view options; record core and minimal-app binary/performance baselines; decide HTML safety model and optional asset workflow. | API and implementation choices are reflected in the shipped modules. Renderer comparison and baseline measurements still need recorded evidence. |
| **W1 — HTTP response contract** | 1–2 weeks | Implement request-scoped headers, repeated cookies, redirect/status helpers, and response-builder cleanup/error behavior. Update thin and standalone runtime surfaces where required. | Implementation and focused regression tests are present. The broader pipelining/full-workspace and strict C/sanitizer release evidence is still required. |
| **W2 — Server-rendered pages** | 2 weeks | Add opt-in `std/web` HTML/view/layout helpers, safe escaping, bounded rendering, and typed/structured errors. Register embedded modules explicitly. | Modules and rendering regression suite are present; include their cross-platform/full-suite results in the final release record. |
| **W3 — Forms and web security helpers** | 1–2 weeks | Add bounded URL-encoded form parsing, validation helpers, cookie serialization/parsing, and an explicit CSRF pattern using existing crypto/request-origin facilities. | Modules and input/security tests are present; the full security audit and finding disposition remain required. |
| **W4 — Static assets and optional browser enhancement** | 1 week | Add rooted static mount/manifest conventions and documented cache/MIME behavior. Evaluate Vite for build-time asset compilation and an optional, pinned progressive-enhancement library. | Rooted static helpers and starter static route are present. Final traversal/MIME/cache gate and any optional dependency decision must be recorded before release. |
| **W5 — Starter app and release gate** | 1–2 weeks | Ship a Windows/Linux starter with a server-rendered page, validated form, SQLite-backed route, JSON API, static assets, tests, and deployment instructions. Measure authoring tokens separately from compiler/runtime costs. | Starter E2E is reported passing on Windows and WSL, with Windows formatting and Clippy passing. Full workspace suites, complete security review, reproducible support record, matched five-run performance gate, and fixed agent-authoring evaluation remain open. |

## Proposed source layout

| Path | Responsibility |
|---|---|
| `std/web/http.llir` | HTML/JSON responses, status helpers, redirects, request helpers |
| `std/web/html.llir` | Safe HTML escaping and view/layout helpers; no implicit raw output |
| `std/web/form.llir` | Bounded URL-encoded parsing and field validation |
| `std/web/cookie.llir` | Cookie parsing/serialization on top of repeated response headers |
| `std/web/security.llir` | CSRF token/validation helpers and security-header presets |
| `std/web/static.llir` | Static path/MIME/cache conventions over rooted file APIs |
| `crates/llir-syntax/src/parser.rs` | Register each embedded `std/web` module and test import limits/deduplication |
| `crates/llirc/src/rt/rt_net_sql.c` and runtime headers | Only protocol-level response-header and body operations that need C runtime support |
| `crates/llirc/tests/web_*_tests.rs` | Compiled-binary HTTP, rendering, security, platform, and resource-budget tests |
| `examples/web_starter/` | The reference full-stack app and deployment configuration |
| `docs/LLIR_WEB_FRAMEWORK_PHASE.md` | Product/API/phase contract and release gates |

Keep modules small and independently importable. Split modules only when their public interface and tests can stand on their own; do not create a monolithic `std/web.llir`.

## Security and resource requirements

- Apply context-specific output encoding. HTML text, attributes, URLs, JavaScript, and CSS are different contexts; a generic HTML escape helper is not a universal sanitizer. Prefer not to support dynamic script/style contexts in the first version.
- Reject CR/LF and invalid control bytes in response header names/values. Bound header count and total bytes; preserve multiple `Set-Cookie` values.
- Validate request method, content type, body size, field count, field size, and duplicate-field behavior. Keep request deadlines and current ingress budgets in force.
- Use parameterized SQL and authorization checks in application route functions. Framework validation does not replace authorization.
- Bind cookies to explicit `Secure`, `HttpOnly`, `SameSite`, `Path`, and expiration settings. Explain that cookie settings alone do not replace CSRF validation.
- Serve assets only under the configured filesystem root. Reject traversal and links/reparse points that escape it. Do not expose dotfiles or arbitrary directory listings by default.
- Use request-local arenas or bounded buffers for render output. No unbounded template recursion, automatic body buffering, or per-request global lock.
- Keep TLS policy, HTTP framing, shutdown, and observability in the runtime. Framework code must not parse or rewrite HTTP wire framing itself.

## Performance and agent-quality gates

Before W1, freeze matched baseline fixtures for a minimal API and a server-rendered route on both Windows and Linux. For each, record binary size, cold start, idle and loaded RSS, requests/second, CPU/request, p50/p95/p99 latency, error count, bytes rendered, and compiler time. Run at least five interleaved trials on a fixed CPU budget.

Proposed acceptance limits, to be ratified at W0 before measurements are taken:

- Importing `std/web` must not change the minimal server when the module is unused; the web starter's binary and steady RSS must be recorded as incremental costs.
- The framework route must preserve the current core server's correctness and must not add more than a 5% throughput or p99 regression on the minimal-route comparison without a documented reason and opt-out.
- Under a fixed load, response/render buffers remain within the configured per-request budget; RSS stabilizes after warm-up and returns near baseline after load.
- Agent-task evaluation records source/model-token count, compile/test success, repair turns, time, correctness, and security defects. A shorter prompt is not accepted if it increases mistakes or weakens safety.

Benchmark reports must identify compiler/runtime revision, OS, CPU quota, compiler/linker flags, client, fixture, and exact command. Do not make a broad claim that LLIR is faster than Rust/Go from this phase's measurements.

## Explicit non-goals

- Browser-hosted LLIR, WebAssembly backend, SPA framework, or Electron/Tauri replacement.
- ORM, admin generator, migration engine, package registry, or plugin ABI.
- Multipart uploads, user-authored HTML, Markdown sanitization, or arbitrary JavaScript/CSS interpolation.
- Reimplementing TLS, a browser engine, JavaScript engine, HTTP framing, or a CSS/JS bundler.
- Replacing the current route trie or event loop without measured evidence.

## Research and implementation references

- [Web framework background and architecture recommendation](llir-web-framework-background.md)
- [LLIR product roadmap](LLIR_PRODUCT_ROADMAP.md)
- [Capability inventory](LLIR_CAPABILITY_INVENTORY.md)
- [External library evaluation](performance/library-evaluation-2026-12-08.md)
- [OWASP XSS Prevention Cheat Sheet](https://cheatsheetseries.owasp.org/cheatsheets/Cross_Site_Scripting_Prevention_Cheat_Sheet.html)
- [OWASP CSRF Prevention Cheat Sheet](https://cheatsheetseries.owasp.org/cheatsheets/Cross-Site_Request_Forgery_Prevention_Cheat_Sheet.html)
- [htmx documentation](https://htmx.org/docs/) — optional progressive enhancement; verify version/license and self-hosting policy before adoption.
- [Vite asset guide](https://vite.dev/guide/assets) — optional build-time static-asset pipeline, never a server runtime dependency.
- [RFC 9110](https://www.rfc-editor.org/rfc/rfc9110.html) and [RFC 9112](https://www.rfc-editor.org/rfc/rfc9112.html) — HTTP semantics and framing requirements.
