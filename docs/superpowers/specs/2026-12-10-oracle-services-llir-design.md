# Oracle Services on LLIR — Migration Design

**Date:** 2026-12-10
**Status:** Draft implementation design; no services changed
**Goal:** Move all five Oracle PM2 applications onto verified LLIR implementations while preserving service behavior, data, credentials, and a fast rollback path.

## Why

The Oracle host has five useful services but runs mixed implementations. LLIR already has a native compiler/runtime and a Discord stdlib, yet a library or a compiled binary alone does not establish parity with an existing bot, API, or proxy. The migration must prove each app independently and protect the small shared host from resource spikes and lockouts.

## Goals

- Replace Baba Saheb, OmniRoute, Personal AI, Personal API, and Tsundere GPT with LLIR builds, each only after its own parity and readiness gates pass.
- Reuse stable LLIR modules (`std/discord.llir`, `std/http.llir`, `std/sqlite.llir`, `std/env.llir`, `std/log.llir`, `std/crypto.llir`) instead of duplicating protocol and security code.
- Preserve every externally visible route, command, permission check, interaction, scheduled task, data record, error contract, and required environment variable found in the source audit.
- Fit the Oracle server's one CPU core and 1 GiB RAM; do not use parallel duplicate production bots or multi-instance PM2 clusters.
- Keep secrets outside source, logs, command lines, and committed PM2 files. Retain the Rust/native build and data backup as rollback material until the LLIR replacement has been accepted.
- Rotate any production credential previously pasted into chat or stored in a repository before its service is cut over; install the replacement only through protected server-side configuration.
- Complete controlled, service-by-service deployments with short functional verification; no 24-hour soak is required.

## Non-goals

- No all-at-once cutover, deletion of Rust sources, destructive database conversion, or removal of old binaries during the migration.
- No claim that the Discord stdlib is a complete bot framework or that successful compilation proves app parity.
- No broad rewrite of LLIR syntax/runtime unless a concrete service requirement is blocked by the current API and a focused compiler/runtime gate is approved.
- No benchmarking claim that LLIR is faster than Rust based only on binary size or one host snapshot.

## Observed deployment baseline

Read-only PM2 inventory on 2026-12-10 showed these five processes online:

| PM2 app | Current process path | Local source available | LLIR readiness |
|---|---|---|---|
| `baba-saheb-bot` | `/home/ubuntu/baba-saheb-rust/baba-saheb-rust` | `D:/Projects/BOTS/baba-saheb-rust` | No deployable LLIR source in the current workspace. Prior LLIR command-count claims do not satisfy Rust command/slash-command parity; audit source and fixtures first. |
| `omniroute` | `/home/ubuntu/claude-router/omniroute-bin` | `D:/Projects/AIML/claude-router-src` | No deployable LLIR app source found. Inventory proxy routes, auth, streaming, upstream policy, and limits before design. |
| `personal-ai` | `/home/ubuntu/personal-bot/personal-ai-rust` | `D:/Projects/AIML/personal-ai-rust` | No deployable LLIR app source found. Existing PM2 environment contains a Discord token; do not reveal/copy its value. |
| `personal-api` | `/home/ubuntu/services/personal_api_v4` | `D:/Projects/OTHER/personal-api-rust`; `examples/personal_api_v2.llir` exists | PM2 points at an existing native artifact, but source/build provenance and parity with the Rust project must be reconciled before calling this migrated or replacing it. |
| `tsundere-gpt` | `/home/ubuntu/tsundere-chatbot/tsundere-rust` | `D:/Projects/BOTS/tsundere-rust` | An LLIR candidate exists at `/home/ubuntu/services/llir-v1.0.0/tsundere_v4.llir`. It reads `GEMINI_API_KEY`; that key was absent from the PM2 process's environment-key list, so the candidate is not deployment-ready. Never put key values in this document. |

Additional deployment facts: Oracle's installed compiler reports `llirc 0.4.0`; the local Linux compiler reports `llirc 1.0.0`. The compiler must be installed side-by-side and verified before it builds any replacement. On the 1-core/1-GiB host, perform builds and expensive tests off-host whenever possible. `std/discord.llir` has a reported 6/6 Windows and WSL test result, but the service migration still needs app-specific tests.

## Architecture and ecosystem shape

```mermaid
flowchart TD
  Sources[Five source applications and current behavior] --> Contracts[Per-service contract fixtures]
  Contracts --> Apps[Five independent LLIR applications]
  Shared[LLIR std modules: Discord, HTTP, SQLite, env, log, crypto] --> Apps
  Compiler[Pinned side-by-side LLIR 1.0 toolchain] --> Apps
  Apps --> Artifacts[Versioned Linux artifacts and manifests]
  Artifacts --> Gate[Offline tests, resource gate, deployment checklist]
  Gate --> PM2[One-at-a-time PM2 cutover]
  PM2 --> Health[Health and behavior probes]
  Health -->|pass| Current[Promote new release]
  Health -->|fail| Rollback[Restore prior binary/config/data]
```

- Keep each app independently buildable and deployable. Use the existing source module system and project manifests; add shared application helpers only when two services need the same stable behavior.
- Keep network/protocol behavior in the existing stdlib/runtime modules. App code owns authorization, command policy, business rules, configuration, and persistence semantics.
- Store source, contract fixtures, non-secret example configuration, build manifest, and per-service runbook under `oracle_ports/<service>/`. Keep runtime secrets and production data outside the repository.
- Use a pinned compiler path such as `/home/ubuntu/toolchains/llir/1.0.0/llirc` alongside the current toolchain. Emit a SHA-256 manifest for the compiler and each app artifact. Do not overwrite the only existing compiler or app binary.
- Use versioned app release directories plus one stable PM2 path or pointer per service. Preserve the prior target so rollback is a pointer/config restoration, not a rebuild.
- Discord apps have one active production Gateway connection per token. Verify replacements with mock REST/Gateway tests and then swap one process; never run old and new bot processes concurrently against the same token for a “canary.”
- For API/proxy services, validate candidate behavior locally or on an isolated loopback port with mock upstreams before directing PM2 traffic to it.

## Portability, security, and resource policy

- Source/API parity is the first gate; then verify Linux Oracle behavior and keep Windows compilation/tests as a platform parity gate for shared LLIR and runtime changes.
- Audit permissions/ownership before each Discord action; use explicit allowlists for proxy destinations and redirects; preserve TLS certificate verification; reject path traversal; use SQLite bound parameters; cap request/response bodies, queues, retries, and parser sizes.
- Validate required environment variables at startup and fail closed with a redacted error. Keep values in protected PM2/runtime environment or a secret manager; capture only variable names in reports.
- Rotate credentials exposed in chat or source before production cutover. Do not request or store replacement values in this repository or conversation.
- Do not log tokens, authorization headers, message content, private API payloads, or database secrets. Add explicit tests for log redaction and invalid configuration.
- Record per-service CPU/RSS, request/event throughput, tail latency where applicable, restarts, queue depth, and error counts. Set service budgets from measured current behavior and the shared 1-core/1-GiB ceiling; do not invent a per-process target before baselining.
- Identify the actual ingress/router for every HTTP app; a PM2 executable-path change alone does not prove traffic has moved or can be rolled back.
- Use bounded 2–5 minute post-cutover smoke checks plus representative scripted tests. No indefinite load test or 24-hour soak is part of this design.
- Exercise each candidate with the other four production processes still running. For each service state, require zero functional errors, p95/p99 no more than 10% worse than its measured same-host baseline at the same offered load, at least 128 MiB `MemAvailable`, no OOM event, and no increase in swap-in/out during the short trial. Record CPU and queue/retry behavior; any sustained queue growth or timeout is a fail even if the numerical latency gate passes.

## Acceptance criteria

1. **Behavior:** Every source-discovered command, slash command, route, auth/permission rule, interaction, background job, persistence behavior, and error case has an LLIR contract test or an explicit documented exception accepted by the user.
2. **Data:** Before any schema/file migration, a consistent backup exists, import is repeatable, record counts and representative values match, and rollback restores the old reader/writer and state. Original data is not deleted during migration.
3. **Correctness:** Mocked external services cover success, rate limiting, timeouts, malformed replies, and disconnect/reconnect behavior. At least one end-to-end check uses the same request/event path as production without exposing credentials.
4. **Security:** No unresolved critical/high finding; authorization, SSRF/egress, request limits, secret handling, TLS, SQL binding, path containment, and log redaction are tested.
5. **Runtime:** The candidate stays within the host-wide CPU/RAM budget under a representative short workload, does not restart/crash, and meets the existing service's correctness and latency needs. A speed claim requires matched repeated measurements.
6. **Operations:** Each PM2 process has documented startup configuration, env-var names, health check, log location/rotation, restart policy, data paths, and a tested rollback command. A single service can be rolled back without changing the other four.
7. **Promotion:** Only after its service gate passes is the new artifact promoted and `pm2 save` updated. All five being migrated is a program milestone, not a prerequisite for safely shipping one service.
8. **Host mix:** The candidate passes the co-resident workload gate above with four other production processes still active.

## Decisions left to the implementation owner

- Derive exact service contracts, endpoint lists, command permissions, persistence schemas, and any human-visible exceptions from the actual source and production config; do not infer them from old port summaries.
- Choose per-service resource budgets after observing current services under representative load.
- Keep unknown behavior in the old implementation until a fixture captures it; do not simplify it silently.
- Choose a release directory naming scheme and health probe that fit current PM2 conventions, while retaining one-step rollback.
- Set the acceptable interruption/request-drain window for each HTTP app and the maximum bot reconnect gap before deployment approval. This plan assumes a short, single-service restart may occur; it does not promise zero downtime or permit data loss.
