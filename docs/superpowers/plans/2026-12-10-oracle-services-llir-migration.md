# Oracle Services LLIR Migration Plan

> **For agentic workers:** Use `superpowers:executing-plans` or `superpowers:subagent-driven-development` task by task. Keep the live services running until an individual service passes its promotion gate. Steps use checkbox syntax.

**Goal:** Migrate the five Oracle PM2 apps to LLIR one service at a time, with source-level parity, verified data/configuration, bounded resource use, and tested rollback.

**Architecture:** Build each app as an independent native LLIR program using the smallest shared std modules needed. Build and test away from the Oracle host, deploy versioned artifacts side by side, and change one PM2 process only after its app-specific gates pass. Discord bots must never run two live Gateway clients with the same token during a canary.

**Tech Stack:** LLIR 1.0.0 (`llir-syntax`/`llirc`), C11 runtime, existing `std/discord.llir`, `std/http.llir`, `std/sqlite.llir`, `std/env.llir`, `std/log.llir`, `std/crypto.llir`, Rust originals as behavioral references, PM2 on Oracle Ubuntu, Windows and Linux/WSL verification.

**Spec:** [Oracle Services on LLIR — Migration Design](../specs/2026-12-10-oracle-services-llir-design.md)

## Global Constraints

- The service target is the five current PM2 names: `baba-saheb-bot`, `omniroute`, `personal-ai`, `personal-api`, and `tsundere-gpt`.
- Keep every current service online until its own replacement is ready; never cut over all five at once.
- Do not run two production Discord Gateway clients with the same token at the same time.
- Never copy or print production secret values. Record only required environment variable names and whether each is present.
- Rotate production credentials previously pasted into chat or committed in source before that service's cutover; enter replacements only through protected server-side configuration.
- Keep previous binaries, PM2 configuration, and application data until the replacement is accepted; do not delete old JSON or databases.
- Build and run CPU-heavy tests off the 1-core/1-GiB Oracle host. Oracle validation is short and sequential.
- Use only existing standard modules unless two real apps need a shared helper and its semantics can be tested independently.
- For every C runtime edit: compile with `-std=c11 -Wall -Wextra -Werror` and relevant ASan/UBSan tests on Windows and Linux; keep `rt_prelude.h` and `runtime_fwd.h` in sync.
- Do not commit, push, publish, or deploy during plan preparation. Deployment is a separately authorized execution step.

## Review Focus

1. **Behavior drift:** source commands/routes, permissions, responses, event handling, retries, and background jobs need a named fixture or an explicit accepted exception.
2. **Credentials/configuration:** missing variables must fail closed with redacted diagnostics; secrets never appear in fixtures, reports, command lines, or logs.
3. **Persistent data:** migrations must be repeatable and reconciled against backups; do not let old and new writers mutate one database concurrently.
4. **Network security:** proxy destinations, redirects, DNS changes, TLS checks, webhook URLs, and authorization must not open SSRF or credential-forwarding paths.
5. **Overload/recovery:** CPU/RAM, retry loops, queues, Gateway disconnects, and database locks remain bounded; rollback must work after a failed start or health check.

---

### Task 1: Freeze live inventory and service contracts

**Files:**
- Create: `oracle_ports/deployment/inventory.md`
- Create: `oracle_ports/<service>/contracts/` for each service
- Reference: each Rust source tree and the PM2 process currently serving it

**Interfaces:**
- Produces: a redacted map from service behavior and data to reproducible tests; no process or data mutation.
- Consumes: PM2 app names/paths, source repos, current app examples, and existing LLIR candidate artifacts.

- [ ] Record PM2 name, executable path, working directory, restart policy, open/listening ports, health checks, and environment variable names. Do not record environment values.
- [ ] Trace each HTTP app from public ingress through any reverse proxy/firewall to its current listener; document how traffic is drained, switched, and restored. PM2's executable path alone is not the traffic route.
- [ ] Record per-service acceptable interruption and in-flight request-loss behavior with the operator before a cutover. Plan for a short single-process restart; do not promise zero downtime or allow persisted-data loss by assumption.
- [ ] Before any production cutover, rotate any service credential previously exposed in chat/source and confirm the new value is installed without capturing it in logs, reports, or command arguments.
- [ ] For each service, inventory public/private commands or routes, auth and permission checks, status/error behavior, background jobs, external APIs, persistence files/tables, and startup/shutdown behavior.
- [ ] Determine the source and build provenance of `/home/ubuntu/services/personal_api_v4`; compare it with `examples/personal_api_v2.llir` and the current Rust API before treating it as migrated.
- [ ] Compare `tsundere_v4.llir` with the Rust Tsundere app and resolve its required `GEMINI_API_KEY` configuration without placing the value in source or reports.
- [ ] Save representative sanitized inputs/outputs as contract fixtures; redact tokens, user content, private IDs, and personal data.
- [ ] Run the current service's existing tests and capture a minimal baseline: RSS, CPU, restarts, service-specific success/error checks, and measured latency/throughput where applicable.

**Gate:** Every app has an owner-visible contract list and a reproducible baseline. Unknown behavior remains marked unknown, not silently excluded.

### Task 2: Stage and verify the LLIR toolchain

**Files:**
- Modify/create: `oracle_ports/deployment/toolchain.md`
- Create: side-by-side Oracle toolchain path `/home/ubuntu/toolchains/llir/1.0.0/`
- Tests: compiler's existing Windows/Linux suites and one deployment smoke fixture

**Interfaces:**
- Produces: a checksum-pinned LLIR 1.0.0 compiler that can build app candidates without replacing the existing `llirc`.
- Consumes: a clean/reviewed LLIR source revision, Windows and Linux compiler artifacts, and the existing remote `llirc 0.4.0` installation.

- [ ] Build the Linux compiler from the selected LLIR source revision on a capable runner, run `llirc --version`, and record SHA-256 and native toolchain versions.
- [ ] Run Windows formatting, Clippy, and `cargo test --workspace`; run Linux `cargo test --workspace --locked` through WSL or the available Linux host.
- [ ] If the runtime changed, run strict standalone C11 `-Werror` plus ASan/UBSan coverage on both OSes.
- [ ] Install the compiler side by side on Oracle; verify its checksum and version; leave the current `llirc` path untouched.
- [ ] Compile and execute one pure offline LLIR smoke program from the staged compiler.

**Gate:** The staged compiler identifies as 1.0.0, checksum matches, and no current service references it yet.

### Task 3: Establish reusable service packaging and operations

**Files:**
- Create: `oracle_ports/deployment/README.md`
- Create: `oracle_ports/deployment/pm2.template.cjs` without secret values
- Create: `scripts/oracle/check_service_contracts.ps1`
- Create: `scripts/oracle/check_service_contracts.sh`
- Create: `oracle_ports/<service>/README.md` and `config.example`

**Interfaces:**
- Produces: consistent build, environment validation, health-check, metrics, log-redaction, and rollback conventions.
- Consumes: Task 1 inventory and Task 2 staged toolchain; each app opts into only the helpers it uses.

- [ ] Define a service directory convention: `main.llir`, imported modules, fixtures, contract tests, non-secret `config.example`, and a README with build/run/health/rollback instructions.
- [ ] Define startup checks for required variables, capability flags, file/database roots, and ports. Missing config exits nonzero with variable names only.
- [ ] Define log fields and redaction tests; never log authorization headers, tokens, webhook URLs, private message content, or request bodies by default.
- [ ] Define PM2 one-instance policy and bounded restart/backoff, output rotation, memory monitoring, and stable per-service release path; keep secrets outside the checked-in template.
- [ ] Define an app-level readiness probe. For Discord bots, report startup and Gateway state to local logs/health metadata without opening a duplicate production Gateway session.
- [ ] Add script checks that validate expected artifact, config variable names, executable mode, PM2 target, and rollback target before a cutover.

**Gate:** A dummy LLIR service can be built, checked, started, probed, and rolled back without changing a production PM2 process.

### Task 4: Reconcile and finish Personal API

**Files:**
- Create/update: `oracle_ports/personal_api/main.llir`
- Create: `oracle_ports/personal_api/contracts/`
- Create: `oracle_ports/personal_api/README.md`
- Test: `crates/llirc/tests/oracle_personal_api_tests.rs`

**Interfaces:**
- Produces: a source-controlled LLIR implementation of the exact live API contract and a reproducible Linux artifact.
- Consumes: Rust API source, current PM2 artifact behavior, SQLite data/schema, auth configuration, and Tasks 1–3.

- [ ] Determine whether the current `personal_api_v4` binary is LLIR and recover the exact source revision/config that produced it; test current auth, routes, status codes, and data behavior.
- [ ] Choose one canonical source version. Do not silently replace the current v4 behavior with the older `personal_api_v2.llir` example.
- [ ] Add request/response contract fixtures for each route, authorization failure, malformed/oversized body, SQLite success/error, and health endpoint.
- [ ] Use parameterized SQL and bounded request/response handling; test secret and sensitive-data redaction.
- [ ] Build with the staged LLIR compiler; compare outputs and run the Linux binary against temporary SQLite data and mock dependencies.
- [ ] Preserve the live database, back it up consistently, and verify schema/data compatibility before any PM2 path change.

**Gate:** The candidate matches the live source contract and current deployed API, passes tests, and has a one-command artifact/config/data rollback.

### Task 5: Complete Tsundere GPT LLIR candidate

**Files:**
- Modify: `oracle_ports/tsundere_gpt/main.llir` (import/reconcile `tsundere_v4.llir`)
- Create: `oracle_ports/tsundere_gpt/contracts/`
- Test: `crates/llirc/tests/oracle_tsundere_tests.rs`

**Interfaces:**
- Produces: a source-controlled LLIR bot matching the current Tsundere bot's supported behavior.
- Consumes: `std/discord.llir`, `std/crypto.llir` where needed, Rust command/event behavior, Task 1 fixtures, and secure configuration.

- [ ] Compare commands, event intents, reply behavior, mention/DM rules, chunking, Gemini request format, errors, cooldowns, and shutdown behavior with the Rust implementation.
- [ ] Add mock REST/Gateway tests for ready, message handling, bot-message ignore, API error/rate limit, malformed Gemini response, chunk boundaries, and disconnect/close.
- [ ] Resolve `GEMINI_API_KEY` through protected PM2 environment/secret storage; test missing-key fail-closed behavior using no real key value in fixtures.
- [ ] Confirm the LLIR Gateway poll/heartbeat/reconnect behavior meets the bot's actual uptime needs; add missing supervised reconnect behavior or keep the Rust service if the framework cannot yet provide it.
- [ ] Compile with the staged toolchain and run offline contract tests; do not connect both candidates to the production Discord token.

**Gate:** All source-discovered behavior and required config pass offline tests; operator accepts any documented behavior change before deployment.

### Task 6: Port Personal AI bot

**Files:**
- Create: `oracle_ports/personal_ai/main.llir`
- Create: `oracle_ports/personal_ai/contracts/`
- Test: `crates/llirc/tests/oracle_personal_ai_tests.rs`

**Interfaces:**
- Produces: an LLIR bot preserving the existing Personal AI command/event and external AI-provider contract.
- Consumes: `std/discord.llir`, existing Rust source, current protected environment names, and Tasks 1–3.

- [ ] Inventory all commands/intents, provider requests, session/conversation state, persistence, timeouts, retries, and shutdown behavior from Rust source and fixtures.
- [ ] Add mock Gateway and provider tests for supported/unsupported intents, duplicate events, malformed/provider errors, rate limits, and request timeout.
- [ ] Port commands explicitly; do not assume the generic sample `examples/discord_bot.llir` matches this product.
- [ ] Verify bounded conversation state, response sizes, retry loops, and no token/user-prompt logging.
- [ ] Build and compare a sanitized bot-contract run; run one production bot only after cutover gate.

**Gate:** Per-command behavior, access policy, provider failure handling, memory bounds, and rollback are accepted.

### Task 7: Port OmniRoute proxy

**Files:**
- Create: `oracle_ports/omniroute/main.llir`
- Create: `oracle_ports/omniroute/contracts/`
- Test: `crates/llirc/tests/oracle_omniroute_tests.rs`

**Interfaces:**
- Produces: an LLIR proxy matching the current Claude Router/OmniRoute request/response, authentication, and upstream policy.
- Consumes: Rust router source, `std/http.llir`, `std/log.llir`, `std/crypto.llir`, request limits, and mock upstreams.

- [ ] Inventory paths, auth modes, model/provider routing, transforms, retries, streaming/SSE, status/header forwarding, CORS, limits, and logging from source and live-safe fixtures.
- [ ] Identify LLIR HTTP client gaps specifically for this app: streaming, cancellation, header fidelity, TLS, timeouts, and redirect control. Write a minimal runtime/library subplan only if a contract test proves a blocker.
- [ ] Add mock upstream tests for valid/error JSON, streaming chunks, disconnect midstream, timeout, 429, invalid auth, redirect to disallowed hosts, and oversized payloads.
- [ ] Enforce destination allowlists and do not forward client credentials to upstreams outside the source policy.
- [ ] Match route behavior under concurrent and slow/fast traffic with explicit CPU/RSS bounds.

**Gate:** Proxy security and response fidelity pass, including streaming behavior if the source uses it; no real provider credentials are needed for tests.

### Task 8: Complete Baba Saheb command, slash-command, and data parity

**Files:**
- Create/update: `oracle_ports/baba_saheb/main.llir` and focused imported modules
- Create: `oracle_ports/baba_saheb/contracts/`
- Test: `crates/llirc/tests/oracle_baba_saheb_tests.rs`
- Reference: Rust command registration, handlers, JSON/SQLite state, fixtures, and permissions

**Interfaces:**
- Produces: an LLIR bot with parity for the commands and Gateway interactions actually present in the current Rust version.
- Consumes: `std/discord.llir`, `std/sqlite.llir`, existing LLIR command modules if recoverable, and all preceding service/test conventions.

- [ ] Generate a source-derived command manifest from the Rust registration and compare names, aliases, options, permissions, cooldowns, and response behavior to LLIR. Reconcile the earlier 98-command claim against current source.
- [ ] Cover slash commands, autocomplete if used, buttons, selects, modals, ephemeral responses, and all Gateway events that affect commands.
- [ ] Add mock tests for every command group, owner/admin restrictions, role hierarchy, invalid inputs, Discord permission errors, rate limits, and component lifecycle.
- [ ] Inventory setup/configuration JSON, SQLite databases, and other state before designing any conversion. Export and checksum source state, import transactionally into a copy, and compare counts and representative records.
- [ ] Keep original data untouched. Test restart, duplicate worker startup, database lock, missing column, and rollback to Rust against a restored copy.
- [ ] Finish `std/discord.llir` gaps only when an exact source behavior requires them; keep unrelated Discord feature requests out of this port.

**Gate:** 100% source-derived command and interaction manifest parity, data reconciliation, authz review, and documented exceptions accepted by the user.

### Task 9: Cross-service security and resource gate

**Files:**
- Create: `oracle_ports/deployment/security-review.md`
- Create: `oracle_ports/deployment/resource-budget.md`
- Tests: service contract/security suites and existing LLIR runtime audits

**Interfaces:**
- Produces: one evidence-backed go/no-go record per replacement; does not alter production state.
- Consumes: all candidate artifacts and their contract tests.

- [ ] Review authz, SSRF/egress, redirect handling, TLS, path containment, SQL binding, secret/log redaction, input bounds, retry ceilings, and dependency/runtime requirements for each app.
- [ ] Add deterministic negative tests and fuzz targeted parsers/handlers locally; test C runtime paths under ASan/UBSan/LSan where applicable.
- [ ] Run formatter, Clippy, workspace tests, app-specific tests, `llirc check`, and Linux native builds from a clean staged source revision.
- [ ] Measure current and candidate RSS/CPU under matched short workloads on comparable runs. Run one app at a time on Oracle; record host-wide headroom before and after.
- [ ] Run a 2–5 minute mixed co-resident trial for each candidate with the other four production processes left running. Discord candidates use mocks during this test, never a duplicate production Gateway token.
- [ ] For each same-load comparison, require zero functional errors, p95/p99 latency no more than 10% worse than the measured baseline, at least 128 MiB `MemAvailable`, no OOM event, and no swap-in/out growth. Treat sustained queue growth or timeouts as failure; report CPU, queues, and retries even when the fixed gates pass.
- [ ] Reject a candidate that exceeds host memory/CPU budgets, regresses required latency/correctness, logs secrets, or has unresolved critical/high security issues.

**Gate:** Each app has a signed-off evidence row with test results, measured footprint, known limits, and rollback tested on copied data/artifacts.

### Task 10: Cut over apps one at a time

**Files:**
- Modify production-side PM2 process target for exactly one approved service per deployment
- Update: `oracle_ports/deployment/rollout-log.md`

**Interfaces:**
- Produces: one promoted service at a time and a recorded old/new pointer plus rollback result.
- Consumes: that service's passed Tasks 1–9 gates and user's deployment authorization.

- [ ] Select one fully approved app; verify current PM2 path, backup binary, saved configuration, data snapshot, required env-var presence, disk/RAM headroom, and health baseline.
- [ ] For HTTP apps, use an isolated candidate port and synthetic/mock requests before swapping the PM2 pointer. For Discord apps, stop the old process before starting the new process to avoid duplicate Gateway sessions.
- [ ] Change only that service's stable release pointer/PM2 executable; restart and verify process state, service health, representative contract probes, logs, CPU/RSS, and restart count for 2–5 minutes.
- [ ] For HTTP apps, switch the documented ingress target only after the candidate is healthy; preserve the prior target and drain behavior for rollback. For bots, stop the old Gateway connection before starting the candidate.
- [ ] If any check fails, restore prior path/config/data and PM2 state immediately; prove the old service returns healthy before closing the rollout record.
- [ ] Save PM2 state only after the new process passes; retain prior artifacts and data snapshot.
- [ ] Repeat for the remaining approved services only after the previous service is stable and its rollback record is complete.

**Gate:** Each process change has an explicit pass/rollback result, with no service or database left in an ambiguous mixed state.

### Task 11: Closeout the migration

**Files:**
- Create/update: `oracle_ports/PORT_STATUS.md`
- Create/update: `oracle_ports/PORT_PLAN.md`
- Update: `docs/README.md`
- Create: `docs/releases/oracle-llir-services-migration.md`

- [ ] Record final PM2 target paths, compiler/artifact checksums, per-service parity results, resource measurements, environment variable names, data provenance, and known gaps; never include secrets.
- [ ] Confirm each old implementation is retained at a documented rollback path. Do not delete it as part of migration closeout.
- [ ] Mark a service complete only when its gate passed; mark all-five migration complete only after each PM2 target is verified LLIR and all per-service evidence is linked.

## Timeline Estimate

This is a **5–9 week focused-work estimate** for one experienced maintainer, with substantial variance after source audits. Personal API and Tsundere may be shorter if current artifacts/sources match; OmniRoute streaming/security and Baba Saheb command/slash/data parity may expand the schedule. Part-time work should be re-estimated from remaining hours. Sequence by gates, not dates. Do not compress a missing parity/security gate to hit a calendar estimate.

## Execution Order

Tasks 1–3 are prerequisites. Tasks 4–8 can then proceed by service, with Tasks 5–8 partly parallelizable only when they do not modify shared compiler/runtime files or the same `std/discord.llir` interface. Task 9 reviews each candidate as it becomes stable and runs again across the complete set. Task 10 deploys one app per change window. Task 11 comes after all five pass.

## Completion Definition

“All services are on LLIR” means all five PM2 processes point to reviewed LLIR-built artifacts; the exact live source contract is accounted for; cross-platform and app-specific tests pass; credentials/data remain protected; host budgets are respected; and each app has a tested rollback. A running LLIR executable or a green compile alone does not meet this definition.

## Deployment Decision Still Needed

Before Task 10, the operator must set the maximum acceptable interruption for each app and whether in-flight HTTP requests may be retried. This plan assumes a brief restart of one service at a time and zero persisted-data loss; it does not assume zero downtime. The ingress path for HTTP services must be discovered in Task 1 and reflected in the rollback command.
