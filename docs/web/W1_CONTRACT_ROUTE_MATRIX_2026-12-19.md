# W1 Web Contract & Route Matrix (2026-12-19)

Maps `std/web/{http,html,form,cookie,security,static}.llir`, `examples/web_starter/`, and `examples/web_htmx_starter/` to the W1–W5 contracts in [LLIR_WEB_FRAMEWORK_PHASE.md](../LLIR_WEB_FRAMEWORK_PHASE.md).

| Contract Area | Module / Surface | Key Guarantees & Limits | Automated Suite |
|---|---|---|---|
| **Response headers & repeated `Set-Cookie`** | `(RespHeader name value)`, `std/web/http.llir` | Max `32` fields, `8,192` aggregate bytes, `256` name bytes, `4,096` value bytes; rejects CR/LF, controls, and framing-owned headers; preserves insertion order; resets between requests | `crates/llirc/tests/web_response_tests.rs` |
| **Safe HTML rendering** | `std/web/html.llir` | Explicit HTML escaping; no implicit raw output; bounded composition | `crates/llirc/tests/web_render_tests.rs` |
| **Forms, cookies & CSRF** | `std/web/{form,cookie,security}.llir` | Bounded `application/x-www-form-urlencoded` parsing; explicit `Secure`/`HttpOnly`/`SameSite`/`Path`/expiry cookie attributes; CSRF token helpers | `crates/llirc/tests/web_input_security_tests.rs` |
| **Static files & traversal defense** | `std/web/static.llir`, `RespFile` | Rooted filesystem API (`--fs-root`); rejects `..` traversal, symlink escapes, dotfiles; explicit MIME & cache headers | `crates/llirc/tests/web_static_tests.rs` |
| **End-to-end starter app** | `examples/web_starter/`, `examples/web_htmx_starter/` | Server-rendered HTML, validated form, SQLite-backed route, JSON API, static assets, non-JS form fallback | `crates/llirc/tests/web_starter_e2e_tests.rs` |

## Explicit Non-Goals (Excluded from W1–W5)

- Multipart file uploads (deferred until temp-file ownership and quotas are designed).
- Browser-hosted LLIR / Wasm execution, ORM, migration engine, or dynamic script/style interpolation.
- Sensitive values (cookies, tokens, SQL parameters) must never be emitted in error pages or logs.
