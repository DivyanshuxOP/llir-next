# Discord and Web Production Readiness Plan

**Research date:** 2026-12-11  
**Scope:** `std/discord.llir`, `examples/discord_bot.llir`, `std/web/`, `examples/web_starter/`, and their native networking / filesystem / SQLite runtime boundaries.  
**Status:** implementation plan; not a production-readiness certification.

## Executive assessment

LLIR already has useful foundations: Discord REST and Gateway helpers, command/component payload builders, server-rendered HTML helpers, bounded form parsing, cookies/CSRF, rooted static-file lookup, a SQLite-backed starter, and mock-driven tests. This is enough to build prototypes and small experiments.

It is not yet a production-ready Discord client or complete web framework. The most important gaps are:

1. The form decoder appends one byte at a time using `Cat`; that copies the accumulated prefix repeatedly. The accepted 64 KiB body limit can therefore permit roughly 2 GiB of cumulative copying for one field.
2. The Discord sample does not run periodic Gateway heartbeats or supervise reconnect/resume. It identifies, polls, and only heartbeats when the Gateway explicitly requests one.
3. Discord REST retry handling ignores dynamic rate-limit headers and global/shared buckets, and truncates/clamps `retry_after`.
4. Normal Discord messages do not set `allowed_mentions`, so untrusted message text can notify users, roles, or `@everyone` under Discord’s documented defaults.
5. The web starter’s static response path hard-codes `application/octet-stream`; its CSS MIME test tests a helper, not the HTTP response.
6. Production defaults and public APIs need stronger safe defaults: weak fallback CSRF secret, insecure cookie setting, raw HTML sinks, `WEB_HOST` ignored, and a replay map that silently stops enforcing one-time CSRF at capacity.
7. The current web layer is a native backend with server-rendered HTML and static files. It is not a browser-side frontend framework. A Vite/HTMX or Vite/React/Svelte frontend can be paired with it; LLIR-in-the-browser would require a separate WebAssembly and JavaScript host-bridge project.

“100% perfect” cannot be verified for a software system. This plan instead defines explicit, repeatable exit gates: no known high-severity findings, bounded resource use, tested recovery behavior, correct cross-platform behavior, measured representative workloads, and documented operating procedures.

## What exists and what was verified

### Discord package

`std/discord.llir` is a source-level helper package. It includes REST route/client helpers, message/reaction/thread/webhook operations, embed and application-command builders, interaction payload parsing and response helpers, component/modal builders, Gateway connect/identify/resume/heartbeat/poll primitives, prefix parsing, and in-memory cooldown helpers.

It is intentionally not a managed bot framework: the application currently owns Gateway scheduling, reconnect policy, authorization, durable state, backpressure, and operations. `examples/discord_bot.llir` demonstrates a short-lived prefix-command bot, not a long-running production service.

Local verification during this review:

- `cargo test -p llirc --test discord_tests -- --test-threads=1`: **6 passed** on Windows.
- The tests use local mock REST and WebSocket servers. They verify representative payloads, one 429 retry, basic identify/resume serialization, and builders. They do not prove live Discord behavior, Gateway lifecycle recovery, privileged-intent approval, production permission policy, or load stability.

### Web backend

`std/web/{http,html,form,cookie,security,static}.llir` and `examples/web_starter/` provide HTML response helpers, basic HTML escaping, URL-encoded forms, cookies, CSRF tokens, static path checks, a server-rendered message page, a health route, and SQLite persistence.

Local verification during this review:

- `cargo test -p llirc --test web_static_tests --test web_input_security_tests --test web_render_tests --test web_response_tests --test web_starter_e2e_tests -- --test-threads=1`: **9 passed** on Windows.
- Those tests cover normal paths and several security cases, but not the largest accepted form, percent-encoded Unicode, an actual CSS `Content-Type` assertion, the CSRF replay-map capacity, every cookie control byte, or production proxy/security-header configuration.

The web phase document already says the full workspace, security, performance, and agent-authoring gates remain open. Keep that status until each gate below has evidence.

## Codebase findings to address

### Discord

| Priority | Finding | Source location | Required outcome |
|---|---|---|---|
| P1 | **No Gateway supervisor.** The example sends Identify after Hello, but does not schedule jittered periodic heartbeats, track ACK deadlines, handle op 7/9/11 lifecycle cases, classify close codes, or automatically resume using the saved session, resume URL, and last sequence. A synchronous REST request in the event loop can also delay heartbeats. | `examples/discord_bot.llir`; `std/discord.llir` Gateway helpers around `discord_gateway_*` | A long-running client reconnects and resumes correctly after injected disconnects, while keeping heartbeat work independent from slow handlers. |
| P1 | **Rate-limit handling is incomplete.** `discord_request` retries 429 up to three times, converts JSON `retry_after` to an integer, clamps delay to 100 ms–5 s, and does not read `Retry-After`, scope, global status, or bucket headers. It has no global/per-route queue or shared-resource handling. | `std/discord.llir:58–76` | Honor server timing precisely, keep bounded retries, coordinate route/global buckets, and expose structured retry/exhaustion errors. |
| P1 | **Message helpers allow mention parsing by default.** `discord_send_message` and reply helpers send content without `allowed_mentions`. Discord’s message API documents that regular messages parse users, roles, and everyone when this field is omitted. Echoing user-supplied text can therefore ping a large audience. | `std/discord.llir:84–99` | Default to `{"parse":[]}`; require a deliberate, explicit opt-in to mention specific users or roles. |
| P1 | **Caller-controlled API base can receive the bot token.** The client stores an arbitrary `base_url` and `discord_request` sends `Authorization: Bot ...` to it. This is useful for mock tests but unsafe as an unrestricted production setting. | `std/discord.llir:46–75`; `examples/discord_bot.llir` | Enforce HTTPS and the Discord API host in normal clients. Put mock transport behind an explicit test-only configuration or capability. Never log the token or authorization header. |
| P1 | **Webhook helper accepts arbitrary URLs.** If application input can reach `discord_webhook_send`, it becomes an SSRF-capable network request. | `std/discord.llir:377–388` | Validate trusted Discord webhook hosts or make arbitrary URL posting an explicitly dangerous API with clear allowlist guidance and tests. |
| P2 | **Example opts into privileged message content by default.** `DISCORD_INTENTS=33281` includes `MESSAGE_CONTENT`; that intent requires configuration/approval depending on the app and scale. Prefix commands require it, but slash commands generally avoid this requirement. | `examples/discord_bot.llir:17` | Default to least privilege and make the prefix example explicitly opt in. Document Developer Portal enablement and verification requirements. |
| P2 | **Component collector checks only `custom_id`.** It does not bind the result to the expected user, guild, channel, message, or permission context. | `std/discord.llir:329–344` | Provide a scoped collector or make authorization checks explicit and unavoidable in examples. Use unguessable, expiring component state where the action is sensitive. |
| P2 | **Cooldown map stops tracking new keys at 1,024.** Existing keys still work, but new keys are accepted without being recorded once the map reaches capacity. The in-memory map is also volatile across restarts and not shared across multiple processes. | `std/discord.llir:366–375` | Define behavior at capacity; prune expired entries or reject safely. Provide durable/distributed storage as an application concern, not a misleading helper guarantee. |
| P2 | **Builders defer validation to Discord.** Embed fields, message lengths, command options, component rows, custom IDs, and numeric flags can exceed server limits or have invalid combinations. | `std/discord.llir:100–170`, `184–195`, `282–328` | Validate common API bounds locally and return actionable errors before making requests. Add boundary tests. |
| P2 | **Gateway helper lacks discovery/session-start controls.** It accepts a caller URL and exposes low-level identify/resume primitives but has no `Get Gateway Bot` flow, session-start-limit tracking, identify concurrency coordinator, or shard model. | `std/discord.llir:390–435` | Implement the single-shard lifecycle first; make sharding a separately gated feature with Discord’s current session-start rules. |
| P2 | **HTTP interaction delivery is not implemented.** The helpers parse Gateway event JSON (`d.*`), not a top-level HTTP interaction body. There is no raw-body Ed25519 request verification, timestamp handling, or PING response. | `std/discord.llir:199–253`; `crates/llirc/tests/discord_tests.rs` | Keep Gateway delivery as the supported path unless HTTP delivery is explicitly selected. If HTTP is added, verify signatures before parsing and answer PING correctly. |

Discord requires a first interaction response within **3 seconds**; defer promptly before doing slow database or network work. For HTTP interactions, Discord requires validation of the Ed25519 signature and timestamp over the exact raw request body. The current Gateway helper still needs deadline-aware examples and tests even if HTTP delivery is deferred.

### Web backend

| Priority | Finding | Source location | Required outcome |
|---|---|---|---|
| P1 | **Quadratic form decode.** `web_url_decode` repeatedly does `(Cat out next_byte)`, while runtime concatenation copies both inputs into a new scratch allocation. A 65,536-byte field implies about 2.15 billion bytes of prefix copying in the worst case. | `std/web/form.llir:6–49`; `crates/llirc/src/rt/rt_core.c:596–613` | Decode in O(n) with a bounded output buffer; prove the maximum input has bounded CPU and RSS. |
| P1 | **HTML sinks accept raw strings.** `web_tag` inserts attributes and children raw; `web_page` inserts head/body fragments raw. `web_raw_html_trusted` is only an identity function and carries no enforcement. | `std/web/html.llir:40–65` | Make ordinary text and attributes escaped by default. Give trusted HTML a clearly named escape hatch, and never claim generic HTML escaping protects JavaScript/CSS/URL contexts. |
| P2 | **Static MIME lookup is disconnected from response.** The starter calls `RespFile`; the runtime always emits `application/octet-stream`. Tests confirm `web_static_mime` returns `text/css`, but do not inspect the HTTP response header. | `std/web/static.llir:4–15`; `crates/llirc/src/rt/rt_net_sql.c:1093–1132`; starter static route | Pass validated MIME metadata into the file response and assert response `Content-Type` in E2E tests. |
| P2 | **`WEB_HOST` is read but ignored.** The starter binds to a hard-coded loopback address. | `examples/web_starter/main.llir:14,80` | Honor validated host configuration and test loopback plus externally bindable configuration. Document reverse-proxy assumptions. |
| P2 | **Known fallback CSRF secret and non-secure cookie.** The starter silently uses `llir-starter-dev-secret`; its session cookie sets `Secure=0`. | `examples/web_starter/main.llir:17,40` | Require a non-default secret in production mode, fail startup if absent, and set `Secure` when serving HTTPS. Include rotation instructions. |
| P2 | **Percent-encoded Unicode rejected.** Browser form submissions encode UTF-8 bytes as `%XX`; the decoder rejects bytes outside ASCII/control allowlist. | `std/web/form.llir:24–36` | Preserve valid UTF-8 percent-decoded data and reject malformed UTF-8, with tests using browser-encoded non-ASCII. |
| P2 | **CSRF one-use guarantee fails at capacity.** `web_csrf_verify_once` accepts a fresh token after the map reaches 1,024 entries without recording it, so that token can be reused. | `std/web/security.llir:40–47` | Fail closed or prune expired entries before accepting; test at 1,023, 1,024, and 1,025 entries. |
| P2 | **Cookies are not validated against cookie-octet rules.** The helper blocks semicolon, CR/LF, and tab but permits other control bytes and malformed values. | `std/web/cookie.llir:3–10` | Use a strict cookie grammar or percent/base64url encode values; test every control byte and header boundary. |
| P2 | **Static file responses buffer the whole file.** `RespFile` reads a file into the response buffer. The default ceiling is 16 MiB and can be configured up to 256 MiB; concurrent downloads multiply memory use. | `crates/llirc/src/rt/rt_net_sql.c:1084–1180` | First establish conservative per-file and aggregate budgets; then evaluate streaming without violating response capture/order semantics. Add concurrent large-file RSS tests. |
| P2 | **Production web controls are incomplete.** The starter is a demo: no production secret/config validation, documented proxy/TLS trust boundary, cache invalidation strategy, CSP/security-header preset, migration/backup procedure, or explicit body/rate policy. | `examples/web_starter/`; `std/web/`; web phase plan | Separate demo defaults from deployable config; provide a secure production profile and operating guide. |

The current phase explicitly describes an SSR/static-asset architecture. It does not provide a browser component/state system. Do not describe W1–W5 as a complete browser frontend framework.

## Step-by-step implementation guide

Execute in order. Each step ends with evidence that must be attached to the milestone record. Do not skip a failing gate to reach a version number.

### Step 0 — Freeze the first production target (1–2 days)

1. Define supported first release: one Discord bot process and small/medium websites on Windows/Linux; one Discord shard; HTTP/HTTPS behind a documented TLS boundary; SQLite single-node database; server-rendered web pages.
2. Mark not supported yet: Discord voice, multi-process distributed cooldowns, multi-shard deployment, multipart uploads, user-authored HTML, browser-hosted LLIR, multi-region databases, and arbitrary plugin ABI.
3. Record trusted-input boundaries: environment/secrets, Discord Gateway/API, public HTTP body/headers/cookies/paths, SQLite files, static files, and any reverse proxy.
4. Create a feature/support matrix separating **implemented**, **partial**, **not implemented**, and **verified on Windows/Linux**.

**Exit:** a reviewer can tell what is supported and which operator responsibilities remain.

### Step 1 — Lock a clean evidence baseline (1–2 days)

1. Record current source revision, working-tree state, OS/toolchain versions, and test commands.
2. Run `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` on Windows, and the workspace suite on Linux/WSL.
3. Run focused Discord/web tests separately so a failure points to a subsystem.
4. Run standalone C fixtures under strict C11 warnings and ASan/UBSan on both OS families for runtime changes.
5. Preserve the raw output; do not overwrite historical benchmark reports.

**Exit:** baseline passes or all existing failures are listed and assigned before implementation begins.

### Step 2 — Remove the web form request-amplification risk (2–4 days)

1. Replace repeated `Cat` in URL decoding with a one-pass bounded decoder. Prefer a small runtime helper that accepts source pointer/length and writes into an explicitly sized output buffer, or another approach proven linear in the actual runtime.
2. Decode percent bytes first, then validate the resulting UTF-8. Continue rejecting NUL and malformed escapes.
3. Enforce independent limits for total body bytes, field count, key bytes, and decoded value bytes. Return a client error without partial insertion.
4. Add tests for 64 KiB ASCII, percent-heavy input, multibyte UTF-8, invalid continuation bytes, `%00`, malformed `%`, duplicates, maximum field count, and one byte over every cap.
5. Measure CPU time and peak RSS at 1 KiB, 16 KiB, and 64 KiB; doubling input should not create quadratic work or memory growth.

**Exit:** large accepted input completes in linear time with a documented, low memory bound on Windows and Linux.

### Step 3 — Make HTML and browser output safe by default (3–5 days)

1. Replace raw-string `web_tag` usage with a simple structured API: escaped text nodes, validated tag names, structured attribute pairs, and explicit trusted raw fragments.
2. Keep URL, HTML text, HTML attribute, JavaScript, and CSS contexts distinct. Do not add dynamic script/style interpolation to the initial framework.
3. Add security-header helpers for CSP, `X-Content-Type-Options`, `Referrer-Policy`, and frame restrictions; HSTS only when TLS/proxy configuration makes it valid.
4. Tighten cookie value/name validation or encode values; make secure cookie behavior part of an explicit deployment profile.
5. Fix CSRF replay-map capacity semantics. Test wrong secret, wrong session, expired/future token, replay, and full-capacity behavior.
6. Make `WEB_CSRF_SECRET` required outside explicit local-development mode; remove the known fallback from production paths.

**Exit:** hostile text displays as text, invalid attributes/cookies are rejected, CSRF is bounded and capacity-safe, and security headers are testable per route.

### Step 4 — Finish static asset and filesystem behavior (3–5 days)

1. Add a `RespFile` content-type parameter or a separate `RespFileType` helper; keep MIME values from an allowlisted extension map.
2. Test the actual HTTP response `Content-Type`, `Content-Length`, cache headers, binary bytes, missing-file 404, and error behavior.
3. Decide the supported static contract: GET/HEAD, ETag or Last-Modified, immutable hashed asset caching, and whether byte ranges are needed.
4. Keep `--fs-root` containment for every open. Test Linux symlink escapes and Windows junction/reparse races on both rooted metadata and content paths.
5. Keep current whole-file response capture only under conservative limits; separately design chunked streaming because the event loop’s response capture/order model may make naive streaming unsafe.
6. Fix `WEB_HOST` to be honored and test bind failure/invalid host, loopback, and external bind.

**Exit:** browser assets get correct MIME and cache behavior, all opens remain rooted, and concurrent large assets stay inside the agreed resource budget.

### Step 5 — Define the web backend deployment contract (3–5 days)

1. Validate all environment variables at startup; distinguish local development from production, and do not silently use development secrets in production.
2. Specify whether TLS is terminated in LLIR or a reverse proxy. If proxied, trust forwarded headers only from configured proxy addresses.
3. Audit that SQLite database paths obey the intended filesystem root. Document file permissions, migration order, backup/restore, disk-full behavior, and busy-timeout policy.
4. Use transactions where one request changes related rows. Decide WAL and `busy_timeout` after checking the runtime’s current connection setup and Windows/Linux file behavior; do not enable WAL without backup/recovery testing.
5. Add request rate limits, maximum body/response sizes, connection/time limits, and bounded log fields. Do not log cookies, CSRF values, interaction tokens, bot tokens, or raw auth headers.
6. Add health/readiness behavior that reflects DB connectivity and shutdown state without leaking internal errors.

**Exit:** a new operator can deploy, rotate secrets, migrate, back up, restore, diagnose, and shut down the starter without guessing.

### Step 6 — Harden Discord REST (4–7 days)

1. Make the production client enforce HTTPS and `discord.com/api/v10`; isolate mock base URLs to tests or an explicit test capability.
2. Read and preserve response headers in the HTTP client API. Track Discord `X-RateLimit-Bucket`, remaining/reset timing, scope, and `Retry-After`.
3. Implement bounded global and per-bucket scheduling, fractional `retry_after`, global-vs-shared behavior, cancellation, and jittered backoff. Do not sleep longer than the interaction’s remaining response deadline.
4. Retry only operations that are safe to retry. Represent network ambiguity separately from HTTP 429/5xx; do not blindly duplicate writes after an unknown outcome.
5. Add `allowed_mentions: {parse:[]}` to ordinary message helpers, with a separate explicit opt-in builder for intentional mentions.
6. Validate message length, embed totals/fields, component counts/IDs, command option shapes, path IDs, and emoji URL encoding before network I/O.
7. Add structured error values containing status/code/retry metadata while redacting tokens and secrets.
8. Add safe URL policy to webhook helpers; never pass arbitrary external URLs from request or message input directly to `Http`.

**Exit:** mock tests prove route/global/shared rate limits, fractional waits, retry bounds, mention suppression, payload limits, auth secrecy, and safe failure semantics.

### Step 7 — Turn Gateway primitives into a resilient single-shard client (1–2 weeks)

1. Implement `Get Gateway Bot`; cache the URL and session-start-limit data instead of requiring an operator to paste a Gateway URL.
2. Build one explicit lifecycle state machine: disconnected → connecting → Hello → heartbeat scheduled → identifying/resuming → Ready → reconnecting/closing.
3. On Hello, schedule the first heartbeat with random jitter, then continue at the advertised cadence. Track last dispatch sequence and last ACK; respond immediately to server-requested heartbeat; close/reconnect when ACK is missed.
4. Handle opcodes 7 (Reconnect), 9 (Invalid Session), 10 (Hello), 11 (Heartbeat ACK), and dispatch op 0. Use close codes to choose resume versus fresh Identify.
5. Persist `session_id`, `resume_gateway_url`, and last sequence atomically enough to survive a restart; use the resume URL and replay events in order.
6. Add exponential backoff with jitter, a reconnect concurrency limit, Identify concurrency/session-start budget, and a stop signal for graceful shutdown. Prevent slow REST handlers from starving heartbeats by separating event handling from Gateway I/O.
7. Start with a single-shard contract. Add sharding only when a real use case requires it and the session-start coordinator has its own test/release gate.

**Exit:** scripted network failures, missed ACKs, process restart, op 7/9, reconnect storms, and successful resume all pass deterministically without duplicate or lost state transitions.

### Step 8 — Close Discord interaction, permission, and data-safety gaps (3–5 days)

1. Keep the first release on Gateway-delivered interactions unless HTTP delivery is a requirement.
2. For every slow slash-command handler, issue initial response/defer immediately; measure and enforce an internal acknowledgement budget below Discord’s 3-second limit.
3. Test command/component callbacks under slow database, timeout, duplicate delivery, expired interaction tokens, and API outage.
4. If HTTP interactions are added, verify `X-Signature-Ed25519` and `X-Signature-Timestamp` on the exact raw bytes before parsing; reject stale/invalid requests and answer PING. Never use a parsed/re-serialized JSON body for signature verification.
5. Use least-privilege bot permissions and minimal Gateway intents. Keep `MESSAGE_CONTENT` and member/presence intents opt-in; document Developer Portal and verification requirements.
6. Require application-side authorization checks for every moderation/admin command and every component action. The library’s presence of an ID or custom ID is not authorization.
7. Define which cooldowns, tickets, jobs, and deduplication keys must survive restarts. Use SQLite transactions or a queue only when the durability/scale requirement exists.

**Exit:** isolated test-guild workflows behave correctly across unauthorized callers, retries, restarts, and slow processing.

### Step 9 — Choose and implement the frontend path (1 week for SSR enhancement; separate project for LLIR-to-Wasm)

1. **First supported full-stack path (recommended):** LLIR server-rendered HTML + the hardened backend, plus optional Vite-built CSS/JavaScript assets. Use ordinary forms and links as the baseline; optionally add HTMX for progressive enhancement. This keeps LLIR responsible for HTTP, validation, database, and SSR while mature browser tooling handles bundling and browser APIs.
2. Add a starter that consumes Vite’s production `dist` output and serves hashed assets with correct MIME and cache headers. Pin the Node/Vite toolchain as a build-only dependency; do not run Vite’s preview server in production.
3. Provide a minimal HTMX example where the page works without JavaScript. Add a richer React or Svelte sample only if user research shows client-side state is required; measure bundle size, hydration/interaction time, and accessibility.
4. **Later LLIR-native browser path:** prototype Wasm compilation and a narrow JavaScript DOM/Web API bridge. WebAssembly does not directly access the DOM by itself, so this is not achieved by simply changing the compiler target. Define browser capabilities, memory, async/promise, event, and error boundaries first.

**Exit:** the release documents exactly which code runs in the server and which runs in the browser. Do not market the SSR + static-asset phase as an LLIR browser UI framework.

### Step 10 — Security and abuse verification (1–2 weeks, overlaps implementation)

1. Map the starter and runtime to OWASP ASVS 5.0 requirements appropriate to the threat model; record every not-applicable decision.
2. Add fuzz/property tests for form decoding, HTML builders, cookies, Discord JSON paths/options, Gateway frames, and REST rate-limit parsing.
3. Add adversarial web tests for XSS contexts, CSRF replay/capacity, Host/forwarded-header confusion, path traversal, symlink/junction escapes, request smuggling boundaries, oversized bodies, slow clients, and response budget exhaustion.
4. Add Discord adversarial tests for unauthorized component clicks, mention abuse, invalid signatures if HTTP mode exists, token/base URL leaks, repeated 429, malformed JSON, gateway disconnect/reconnect, and forbidden intents.
5. Run strict C compilation with `-std=c11 -Wall -Wextra -Werror`; ASan+UBSan and leak checks on Windows/Clang and Linux/GCC for every changed C path.
6. Run a targeted external penetration test only after the stable test environment and threat model exist. Use a private Discord test guild and disposable secrets. Keep test results free of live token values.

**Exit:** no unresolved Critical/High findings, all medium findings have owner/date or a documented accepted risk, and every security assertion links to a test.

### Step 11 — Performance, memory, and production benchmark gate (3–5 days)

Benchmark each subsystem separately; do not combine unrelated routes into a single “framework speed” number.

1. Web minimal route and JSON route: LLIR vs Go `net/http`, Rust Axum/Hyper, Node Fastify, and Python FastAPI/Uvicorn.
2. Web SSR route: equivalent HTML bytes and fixed SQLite dataset; report encoding/render time separately from DB time.
3. Form route: typical and maximum valid body plus malformed/percent-heavy bodies; track CPU and peak RSS to catch amplification.
4. Static assets: 4 KiB, 1 MiB, and maximum supported file, concurrent downloads, peak RSS, and correct caching.
5. Discord mock load: event parse/dispatch throughput, rate-limit queue delay, reconnect CPU/RSS, and timer drift. Do not load-test the public Discord API aggressively.
6. Use same host, OS, build mode, CPU affinity/quota, payload/status/headers, client implementation, warmup, and at least five interleaved rounds. Record p50/p95/p99, requests/s or events/s, CPU per successful operation, errors, peak/steady RSS, binary/package size, startup, and cold/warm compile cost.
7. Add a mixed arrival-rate test with slow handlers and fixed offered load, not only closed-loop clients. Verify request IDs/order and DB row counts.

The Windows benchmark run from this review is a baseline for small HTTP server fixtures, not for complete frameworks or the starter app:

| Fixture | LLIR IOCP on | LLIR IOCP off | Go `net/http` | Node `node:http` | Custom Rust pool |
|---|---:|---:|---:|---:|---:|
| Keep-alive plain response, req/s | 18,985 | 19,256 | 18,400 | 27,316 | 14,336 |
| Keep-alive JSON response, req/s | 17,472 | 12,311 | 18,426 | 20,671 | 14,646 |
| Keep-alive 4 KiB echo, req/s | 20,469 | 16,080 | 17,978 | 22,450 | 15,350 |
| Maximum sampled RSS, MiB | 6.48 | 5.66 | 20.23 | 65.25 | 9.53 |

Method: Windows 11, 16 logical CPUs, five interleaved rounds of two seconds per sample, 32 closed-loop clients, server CPU affinity `0x3`, client affinity `0xC`; all benchmark request-error counters were zero. LLIR was close to Go on the plain route, below Node on these fixtures, and used less sampled RSS. The short duration and observed run-to-run variance make this directional. It excludes the SSR/SQLite app, actual web frameworks such as Axum/Fastify/FastAPI, and open-loop production load. Raw evidence is under `target/benchmarks/windows/review-results-2026-12-11*.json`. Keep old reports historical and publish a new framework/app report only after matched fixtures exist.

**Exit:** five interleaved trials on Windows and Linux, all routes validated, no unexplained memory growth, and regressions evaluated against predeclared thresholds. Avoid unsupported “faster than Rust/Go” language-wide claims.

### Step 12 — Release and operations gate (2–4 days)

1. Run the entire Windows and Linux workspace checks after all changes, plus strict C and sanitizer suites.
2. Build the Discord bot and web app from a clean checkout using only documented commands and pinned dependencies.
3. Review generated packages for secrets, debug logging, test URLs, temporary benchmark data, and unnecessary capabilities.
4. Publish support matrices for OS, C compiler, TLS/WebSocket/SQLite dependencies, Discord intents, and supported browser targets.
5. Document deploy, health checks, logs/metrics, graceful shutdown, secrets injection/rotation, database migration/backup/restore, rollback, and Discord token revocation.
6. Run a short controlled staging validation with disposable credentials and non-production data. Promote only after the go/no-go checklist below is signed off.

## Recommended milestone order and rough schedule

For one full-time maintainer with coding-agent assistance; estimates exclude waiting for external approvals or production infrastructure access.

| Sequence | Deliverable | Estimate | Depends on |
|---|---|---:|---|
| A | Baseline and production scope freeze | 1–2 days | none |
| B | Form decoder, static MIME, secure web defaults, CSRF capacity, Unicode | 1–2 weeks | A |
| C | Discord REST security/rate limits and payload safety | 1 week | A |
| D | Single-shard Gateway supervisor and failure-injection tests | 1–2 weeks | C |
| E | Web operator contract, SQLite/backup audit, security verification | 1–2 weeks | B |
| F | Full-stack Vite/HTMX starter and asset contract | 1 week | B, E |
| G | Matched Windows/Linux benchmarks, final audit, release docs | 1–2 weeks | B–F |

Some work can happen in parallel, but integration gates cannot. A credible production candidate for the **Discord package + web backend + SSR frontend** is roughly **5–8 focused weeks** for one maintainer. An LLIR-authored browser frontend compiled to Wasm is outside that estimate and should be a separately gated project.

## Go/no-go checklist

Do not call the combined offering production-ready until all are true:

- [ ] No known Critical/High security issue; accepted risks have written rationale and owner.
- [ ] Form parsing is linear-time and stays within tested per-request memory/CPU bounds.
- [ ] HTML output escapes ordinary strings by default; raw HTML requires an explicit trusted API.
- [ ] Static content has correct MIME, cache behavior, root containment, and concurrency memory limits.
- [ ] Production config fails closed for missing secrets and invalid host/TLS/proxy configuration.
- [ ] Discord REST handles fractional/global/route/shared rate limits and disables mentions by default.
- [ ] Discord Gateway heartbeats, ACK timeout, reconnect/resume, close codes, and session-start budgets pass deterministic tests.
- [ ] Discord permissions/intents are least privilege; interaction acknowledgement meets the 3-second contract.
- [ ] Windows and Linux workspace, strict C, sanitizer, fuzz, and security tests pass.
- [ ] Web SSR/SQLite/form/static and Discord bot comparison workloads have reproducible five-round measurements.
- [ ] Logs redact tokens, cookies, CSRF values, and interaction tokens; operators can rotate/revoke secrets.
- [ ] Clean-checkout build, install, deploy, backup/restore, graceful shutdown, and rollback are documented and exercised.
- [ ] Frontend scope is accurately named: SSR/static assets now; browser-side LLIR/Wasm only if its separate gate passes.

## Research basis and source quality

### Discord protocol and operating guidance

- [Discord Gateway](https://docs.discord.com/developers/events/gateway): periodic jittered heartbeat, ACK handling, reconnect/resume fields and close behavior, intents, payload limits, and session-start constraints.
- [Discord REST rate limits](https://docs.discord.com/developers/topics/rate-limits): limits vary; parse response headers and bucket IDs; use `Retry-After` or `retry_after`; distinguish global, user, and shared scopes.
- [Discord interaction overview and signature validation](https://docs.discord.com/developers/interactions/overview): HTTP interactions require validation of `X-Signature-Ed25519` and `X-Signature-Timestamp` against timestamp plus the exact raw body.
- [Receiving and responding to interactions](https://docs.discord.com/developers/interactions/receiving-and-responding): initial response deadline and follow-up semantics.
- [Discord message resource](https://docs.discord.com/developers/resources/message): mention defaults and `allowed_mentions`; normal messages parse all mention classes when omitted.
- [Discord developer support: rate limiting](https://support-dev.discord.com/hc/en-us/articles/6223003921559-My-Bot-Is-Being-Rate-Limited): practical advice on observing 429 headers, backoff, caching, and rate-limit classes.
- [Discord privileged-intent guidance](https://support-dev.discord.com/hc/en-us/articles/6207308062871-What-are-Privileged-Intents): only enable intents required by the app; message content and guild-member/presence data have special access conditions.
- [Discord’s 2026 Gateway outage postmortem](https://discord.com/blog/behind-the-scenes-of-the-3-25-26-voice-outage): reconnect/session-start floods can amplify load and memory pressure; backpressure and rate limits matter at both client and service level.
- Practitioner reports: [discord.js interaction timeout issue](https://github.com/discordjs/discord.js/issues/11554) and [Discord bot interaction timeout discussion](https://www.reddit.com/r/Discord_Bots/comments/y41fg5/). These are anecdotal failure reports; use them to design tests, not as protocol authority.

### Web security, browser delivery, and storage

- [OWASP ASVS 5.0](https://asvs.owasp.org/): use versioned, testable web application security requirements instead of an informal “secure” claim.
- [OWASP XSS Prevention Cheat Sheet](https://cheatsheetseries.owasp.org/cheatsheets/Cross_Site_Scripting_Prevention_Cheat_Sheet.html): context-aware output encoding and safe sinks; HTML escaping alone is not a JavaScript/CSS sanitizer.
- [OWASP CSRF Prevention Cheat Sheet](https://cheatsheetseries.owasp.org/cheatsheets/Cross-Site_Request_Forgery_Prevention_Cheat_Sheet.html): token-based CSRF defense and defense-in-depth guidance.
- [SQLite Write-Ahead Logging](https://www.sqlite.org/wal.html) and [SQLite security guidance](https://www.sqlite.org/security.html): evaluate busy handling, WAL side files, backups, and untrusted database-file risks rather than assuming a local DB is automatically safe.
- [Vite asset handling](https://vite.dev/guide/assets) and [production build](https://vite.dev/guide/build): Vite can produce hashed, deployable static assets; its preview server is not the production server.
- [HTMX documentation](https://htmx.org/docs/): server-rendered interactions can progressively enhance links/forms while preserving non-JavaScript fallbacks.
- [MDN WebAssembly concepts](https://developer.mozilla.org/en-US/docs/WebAssembly/Guides/Concepts): browser Wasm modules do not directly access the DOM; JavaScript glue is needed for browser APIs.

### Benchmark methodology

- [TechEmpower FrameworkBenchmarks](https://github.com/TechEmpower/FrameworkBenchmarks) describes representative plaintext, JSON, database, template, and security test types. Its repository is archived; use the workload ideas, not a stale ranking.
- [Fastify benchmark page](https://fastify.dev/benchmarks/) labels its numbers illustrative and workload/machine dependent. Never compare its published throughput directly with LLIR’s local numbers unless the harness, hardware, routes, and load are the same.

The project plan is to keep external references versioned and re-check current Discord API limits/intents and toolchain compatibility before each release. Community forum and issue reports are used to identify failure modes; official Discord protocol/API documentation remains the source of truth.
