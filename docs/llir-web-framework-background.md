# LLIR Web Framework Background and Architecture Recommendation

**Research date:** 2026-12-02
**Question:** Should LLIR absorb a website framework into the compiler/runtime, or provide it as an optional library?
**Status:** Historical design memo. Its optional-library recommendation has been implemented in part through W1–W5 and `examples/web_starter/`. This memo predates that work and is not a current capability inventory.

**Scope note:** This is product and architecture research. It does not claim LLIR is ready to replace an established web stack or that the proposed library is implemented.

## Recommendation

Keep LLIR's HTTP server, request parsing, routing dispatch, response transport, TLS, and memory/sandbox enforcement as core runtime capabilities. Build website conveniences as an **optional LLIR standard library**, imported by applications that want them. If LLIR later adds higher-level web syntax, implement it as a compile-time lowering to those existing primitives, not as an always-linked runtime subsystem.

This hybrid keeps the runtime small for command-line tools and APIs, while giving website authors a supported path to templates, forms, sessions, static assets, and middleware. Avoid a native plugin ABI for the first version: current `Import` is compile-time source inclusion, so an LLIR library can share application types and be compiled into one native program without defining dynamic-library ABI, loader, versioning, or cross-platform FFI rules.

The recommendation is therefore **integrated web primitives plus a separate, optional first-party web library**. “Separate” means separate source/API and opt-in inclusion, not a second server process or a foreign-language bridge. Keep transport and security invariants in the core; put HTML/page conventions in the library. Treat this as a staged product direction, not a v1.0 launch blocker.

## What LLIR Already Has

The current worktree has a substantial HTTP foundation: event-driven `Serve` and `ServeTLS`, method/path `Route` dispatch, path/query/header/body request accessors, request IDs, access logging and metrics, `Resp`/`RespFile`, bounded request and response memory, per-request arenas, and `--fs-root` file containment. This is enough to build small APIs and basic server-rendered pages.

At the time of this 2026-12-02 memo, the language did not provide the website-development helpers listed below. The later W1–W5 work added response headers, cookies, form/CSRF helpers, HTML escaping, static assets, progressive enhancement, and starter applications. A broader production-ready framework, middleware composition, deployment guidance, and live TLS/reverse-proxy staging remain incomplete. See the current [web framework phase](LLIR_WEB_FRAMEWORK_PHASE.md) and [capability inventory](LLIR_CAPABILITY_INVENTORY.md).

`(Import "relative.llir")` reads local source at compile time, rejects absolute paths and project-root escapes, checks cycles, and applies cumulative source/token limits. It flattens imported expressions into one program; there is no package registry, version lock, or module namespace visible in that import form. The compiler also resolves an explicit set of embedded `std/*.llir` modules in `lookup_embedded_std` (`crates/llir-syntax/src/parser.rs`); adding `std/web` files requires registering them there and testing their import behavior. This provides a first-party standard-library path without a runtime plugin loader, but does not solve third-party package namespacing or versioning. Project file imports remain capability-gated and source-root confined. (See [`parser.rs`](../crates/llir-syntax/src/parser.rs) and [`codegen.rs`](../crates/llirc/src/codegen.rs).)

## What Established Stacks Separate

| Reference | What its official docs show | Lesson for LLIR |
|---|---|---|
| Go `net/http` | A standard HTTP layer includes request/response handling, a method/path-aware multiplexer, TLS, file serving, body-size wrappers, redirects, cookies, and server shutdown. | Keep protocol and broadly useful primitives close to the runtime; LLIR's server core is in the right layer. A few missing response primitives may merit core APIs. |
| Node `http` | The built-in HTTP API is intentionally low level: it parses messages and exposes streaming rather than defining a complete application framework. | A low-level runtime and a higher-level website library are compatible choices; the latter can evolve independently. |
| Rust Axum/Tower | Axum focuses on routing, extractors, responses, and ergonomic composition; middleware is integrated through the separate Tower ecosystem. | Put application composition and most middleware in a modular layer, with clear ordering and scope. |
| Django | Its official tutorial treats requests/responses, models/admin, views/templates, forms, testing, static files, and third-party packages as a complete website product. | “Make websites” can expand into a large framework commitment. LLIR should not promise a Django-sized surface until it has package, database-model, template, and migration plans. |

Sources: [Go `net/http`](https://pkg.go.dev/net/http), [Node HTTP API](https://nodejs.org/api/http.html), [Axum middleware](https://docs.rs/axum/latest/axum/middleware/), [Django tutorial contents](https://docs.djangoproject.com/en/6.0/).

## Proposed Layering

### Core runtime

Keep the core responsible for the byte-accurate HTTP connection lifecycle, framing validation, request limits/deadlines, TLS, route dispatch, binary response writes, safe file opening under `--fs-root`, cancellation/shutdown, and observability. Keep performance-sensitive paths measurable and usable without importing the web package.

Before the website library is useful, consider small core primitives with protocol-wide utility: response headers (including repeated `Set-Cookie`), redirects/status helpers, request cookie lookup, and an explicit response body representation. Preserve binary-safe length handling. Do not make HTML templating, form schemas, authentication policies, or ORM conventions mandatory runtime features.

HTTP messages are octet sequences with framing rules; `Content-Length`, transfer coding, status, and method semantics affect what can safely be sent. Keep those rules in the shared core and test against the HTTP specifications rather than reimplementing framing in a library. See [RFC 9110, HTTP Semantics](https://www.rfc-editor.org/rfc/rfc9110.html) and [RFC 9112, HTTP/1.1](https://www.rfc-editor.org/rfc/rfc9112.html).

### Optional `std/web` source library

Start with an official, versioned source library that applications explicitly import. Keep its public surface compact and composable:

1. **HTML responses:** set the correct content type/charset and offer safe template rendering.
2. **Templates:** contextual autoescaping by default; make raw/trusted HTML explicit and difficult to misuse. Do not build templates from `Cat` plus user-controlled strings.
3. **Forms and validation:** decode common URL-encoded forms, enforce length/range/type rules, and return structured validation failures.
4. **Cookies and sessions:** helpers over a core multi-header API; secure attributes are explicit, and session storage/signing policy is documented.
5. **Middleware:** define request/response order and early-return behavior. LLIR currently has named `Fn`/`Call` rather than a visible first-class function/closure model, so do not promise Tower-style arbitrary middleware stacking yet. Start with explicit request-preparation helpers and route-local auth/security checks, or add syntax/codegen lowering for route groups only after its order and failure behavior are specified. Keep anything needed by every app (such as validated response-header emission) in core.
6. **Static assets:** route through `RespFile` or a core rooted file server; preserve `--fs-root` containment, reject traversal/reparse/symlink escapes, and set content type and cache policy deliberately.
7. **Examples and tests:** landing page, contact form, JSON API, authenticated page, and static assets, each tested as compiled binaries.

Treat authentication, sessions, CSRF, caching, compression, and rate limiting as separately designed capabilities. A framework convenience function cannot make an application's authorization policy correct by itself.

### Future syntax sugar

After the source library proves its API, syntax such as a declarative app/router may be added only if it lowers to current core opcodes and preserves their behavior. Keep route precedence, middleware order, parameter decoding, and error handling specified and testable. This lets beginner ergonomics improve without making the low-level language depend on one framework design.

## Security and Correctness Requirements

- **Templates:** escape based on output context (HTML text, attributes, JavaScript, CSS, and URLs differ). OWASP advises context-appropriate output encoding and warns that a generic encoder does not secure every context. Go's `html/template` is a useful implementation reference: it treats data as plain text and performs contextual escaping by default. Sources: [OWASP XSS Prevention](https://cheatsheetseries.owasp.org/cheatsheets/Cross_Site_Scripting_Prevention_Cheat_Sheet.html), [Go `html/template`](https://pkg.go.dev/html/template).
- **Input:** validate type, syntax, range, and length on the server. A central library can help standardize this, but validation does not replace output encoding. Source: [OWASP input validation guidance](https://devguide.owasp.org/en/04-design/02-web-app-checklist/05-validate-inputs/).
- **Cookies/CSRF:** cookie `SameSite` is defense in depth; do not treat it as a general CSRF solution. Design cookie flags, token validation, safe methods, and origin policy together. Source: [OWASP CSRF Prevention](https://cheatsheetseries.owasp.org/cheatsheets/Cross-Site_Request_Forgery_Prevention_Cheat_Sheet.html).
- **Response headers:** allow safe, validated header values; support repeated cookie fields; make security headers configurable rather than hard-coded to one deployment. Sources: [OWASP HTTP Headers](https://cheatsheetseries.owasp.org/cheatsheets/HTTP_Headers_Cheat_Sheet.html), [OWASP ASVS](https://devguide.owasp.org/en/03-requirements/05-asvs/).
- **Static files:** never map arbitrary URL strings directly to host paths. Keep all access under the existing safe filesystem boundary, including any future directory mounts and indexes.
- **HTTP framing:** keep rejecting ambiguous or unsupported request framing rather than letting framework code reinterpret it. RFC 9112 describes `Transfer-Encoding`/`Content-Length` conflicts as request-smuggling risks and requires connection closure in the applicable cases.
- **Resource controls:** reuse request/response/ingress caps and deadlines. Forms and templates must not create unbounded body reads, file reads, recursion, or output buffers.

OWASP ASVS is a useful acceptance checklist for the web layer because it organizes verification into architecture, authentication, session management, access control, validation/encoding, error handling, communication, and HTTP security categories. It is a verification standard, not a substitute for a threat model.

## Performance Implications

For a language targeting small native binaries, default inclusion matters. Keep core code limited to features all HTTP apps need, and make website helpers opt-in. Benchmark at least two artifacts: a minimal `Serve` API with no web import, and a server-rendered app with the web library. Record binary size, startup time, RSS under idle and load, CPU/request, throughput, and tail latency. Avoid claiming an optimization from a single run; the recent LLIR comparisons have high variance, so use repeated matched runs and profile before changing locks, worker counts, or epoll paths.

Any library design that adds a new server dispatch layer should reuse the compiled route trie and avoid per-request global locks or duplicate arena setup. Templates should be parsed/validated once at startup and render into bounded request-local output. Static-file responses should stream or use bounded buffers instead of reading arbitrarily large assets into one allocation.

The present matched HTTP benchmark is a useful constraint, not a framework comparison: its LLIR fixture measured 20,583 req/s and 2.50 MiB peak RSS in keep-alive mode, versus 29,214 req/s / 12.23 MiB for its Go fixture and 34,947 req/s / 2.50 MiB for its Rust fixture. In connection-close mode it measured 5,138 req/s versus 8,067 Go and 6,356 Rust. The report calls the p99 tail results inconclusive and records no repeatable win from the tested queue batching candidate. The web library will not solve these transport differences by itself; first keep performance claims provisional and profile core work using repeatable matched runs. (See [`v1.0 matched HTTP benchmark`](performance/v1.0-matched-http-benchmark-2026-12-02.md).)

## Integration Options

| Option | Fit for LLIR | Main cost | Recommendation |
|---|---|---|---|
| Put every website feature in the C runtime | Gives every opcode direct access to server internals | Enlarges the always-maintained runtime; couples templates, forms, and session policy to the C ABI and both runtime headers | Do not use for templates/forms/session policy. Add only byte-level HTTP primitives with broad protocol value. |
| Opt-in LLIR source standard library | Reuses embedded `std/*` imports, `Fn`, `Call`, maps/vectors, route codegen, and compile-to-native delivery | Imports are flattened, the standard library is explicitly registered in the compiler, and third-party modules have no package namespace or lockfile | Best first implementation layer; extend the embedded-module registry for `std/web` and defer a public package registry. |
| Native extension/plugin ABI | Could reuse existing C libraries or host integrations | Requires stable ABI, loader policy, ownership/threading rules, packaging, versioning, and Windows/Linux compatibility | Defer; disproportionate for v1.0 and conflicts with the simple standalone-binary goal. |
| Bind an existing framework from another language | Fast access to an ecosystem, if embedding that runtime | Adds a runtime and interop boundary, diluting small standalone native deployment | Not aligned with LLIR’s compact native target. |

The in-tree standard library already has an explicit embedded-source resolver. A future `std/web` import should use that compiler-owned path rather than broadening user filesystem access. Keep the imports explicitly registered and pinned to the compiler release; test duplicate-import behavior and name collisions because the current model flattens functions into one program. Project file imports remain confined to their source root and require the filesystem capability. A package registry and third-party module namespacing are separate product decisions; neither is needed for the first in-tree web library.

## Recommended First Useful Web Package

Make the initial package solve server-rendered pages and conventional small APIs, not “all of web development.” A sensible sequence is:

1. **Core contract first:** validated `RespHeader` with repeated header support (especially repeated `Set-Cookie`), request cookie lookup, redirect/status helpers, and documented binary body/file behavior. Reject CR/LF in header names and values. Keep framing and length calculation in the core response writer.
2. **Safe HTML layer:** a tiny template renderer with context-safe autoescaping, no raw-HTML default, bounded output, and compile/startup-time template validation. Keep template variables as data rather than building markup through unconstrained string concatenation.
3. **Forms and validation:** bounded `application/x-www-form-urlencoded` decode first; return structured errors, distinguish missing/invalid values, and never silently bypass request-body limits. Multipart upload handling can wait until file upload, temporary-file lifetime, and quota behavior are designed.
4. **Static assets:** serve only from a configured root using `RespFile`/safe rooted APIs. Define dotfile policy, MIME type, cache headers, index behavior, range support, and streaming/memory caps before calling it production-ready.
5. **Starter examples:** one landing page, one validated contact form, one JSON endpoint, one protected route, and static assets. Compile/run them as native binaries on Windows and Linux.

Do not start with an ORM, admin generator, hot-reload server, client-side bundler, authentication framework, or package registry. Those choices would turn a compact server library into an ecosystem commitment before LLIR has module namespaces, package/version locking, or stable public interfaces.

## Suggested Decision and Delivery Stages

1. **Stabilize core primitives:** response headers/cookies, redirects, and a documented binary-safe response contract. Verify standalone C and thin-mode headers stay aligned.
2. **Ship a small `std/web` source module:** templates with context-aware escaping, form decoding/validation, static helpers via rooted file APIs, and a deliberately limited middleware story that matches LLIR's current function model. Keep dependencies optional and pinned to the LLIR release.
3. **Publish a website starter:** one server-rendered CRUD-style sample and one JSON API, with local build/run instructions and a security checklist. Include integration tests for malicious HTML input, CSRF flow, cookies, header injection, traversal, MIME types, binary files, body limits, and concurrent requests.
4. **Measure and expand:** benchmark the minimal and imported application shapes before deciding whether syntax sugar, package registry support, streaming templates, or broader framework features are worth adding.

The phase contract, frontend/backend scope, schedule, tests, and acceptance gates are now tracked in [LLIR Web Framework Phase](LLIR_WEB_FRAMEWORK_PHASE.md), with implementation tasks in the [web framework implementation plan](superpowers/plans/2026-12-10-llir-web-framework.md).

Do not market a full-stack framework until package/versioning semantics, safe templating, response-header behavior, session/CSRF posture, static-file policy, and Windows/Linux verification are in place.

## Primary Sources

- [Go `net/http` package](https://pkg.go.dev/net/http) — server, mux, TLS, body limits, cookies, files, shutdown.
- [Node.js HTTP API](https://nodejs.org/api/http.html) — low-level and streaming server/client design.
- [Axum middleware](https://docs.rs/axum/latest/axum/middleware/) and [Axum overview](https://docs.rs/axum/latest/axum/) — routing, extractors, responses, modular Tower middleware.
- [Django documentation](https://docs.djangoproject.com/en/6.0/) — representative integrated website-development surface.
- [RFC 9110](https://www.rfc-editor.org/rfc/rfc9110.html) and [RFC 9112](https://www.rfc-editor.org/rfc/rfc9112.html) — HTTP semantics and HTTP/1.1 message framing.
- [Go `html/template`](https://pkg.go.dev/html/template) — contextual autoescaping model for server-side templates.
- [OWASP input validation guidance](https://devguide.owasp.org/en/04-design/02-web-app-checklist/05-validate-inputs/) — validate type, syntax, range, and length at the server boundary.
- [OWASP XSS Prevention Cheat Sheet](https://cheatsheetseries.owasp.org/cheatsheets/Cross_Site_Scripting_Prevention_Cheat_Sheet.html), [CSRF Prevention Cheat Sheet](https://cheatsheetseries.owasp.org/cheatsheets/Cross_Site_Request_Forgery_Prevention_Cheat_Sheet.html), [HTTP Headers Cheat Sheet](https://cheatsheetseries.owasp.org/cheatsheets/HTTP_Headers_Cheat_Sheet.html), and [ASVS overview](https://devguide.owasp.org/en/03-requirements/05-asvs/).
- LLIR internal context: [Engineering handoff](CODEX_HANDOFF.md), [language spec](llir-v0.2-spec.md), [`Import` implementation](../crates/llir-syntax/src/parser.rs), and current runtime/codegen source.
