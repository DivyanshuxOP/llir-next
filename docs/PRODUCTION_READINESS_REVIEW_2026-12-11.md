# Production Readiness Review — Web & Discord

**Date:** 2026-12-11  
**Decision:** **NO-GO for production release**  
**Review type:** Static source/documentation review plus fresh Windows and WSL verification. This review does not approve a production release.

## Blocking findings

### P1 — Gateway supervisor is not connected to the sample's live lifecycle

`std/discord.llir` models `reconnect_resume`, `reconnect_identify`, and `reconnect_zombie`, and stores serialized session data. `examples/discord_bot.llir` handles only `identify`, `resume`, and heartbeat actions; it never handles reconnect actions, never saves/restores the serialized session, and treats a closed socket/poll failure as a terminal error. The close-code classifier and backoff helper are not used by this loop. As a result, the reported supervisor tests establish helper behavior, not a reconnecting production bot.

**Required fix:** Implement and test a supervisor loop that handles close codes, reconnect/resume/identify, bounded backoff, session persistence, heartbeat ACK deadlines, shutdown, and fatal authentication/configuration errors end to end.

### P1 — SQLite busy-timeout configuration does not apply to later queries

`std/sqlite.llir` runs `PRAGMA busy_timeout` through `db_exec_res`, but `llir_sql_exec_params` opens a fresh SQLite connection for ordinary operations and hard-codes `sqlite3_busy_timeout(db, 3000)`. The setting on the short-lived PRAGMA connection cannot configure later connections. The `WEB_BUSY_TIMEOUT_MS` value advertised by the deployment guide therefore does not control request connections. `synchronous=NORMAL` is also connection-scoped, while the runtime does not apply it to subsequent connections.

**Required fix:** Store validated SQLite options in runtime configuration and apply them whenever each connection is opened, or use a connection lifecycle where the configured PRAGMAs apply to all requests. Add a contention test that proves the configured timeout is observed.

### P1 — SQLite database paths bypass the documented filesystem root

The deployment guide says `WEB_DB` is inside `LLIR_FS_ROOT` and that the root confines SQLite. However, the SQLite runtime opens the supplied `db_path` directly with `sqlite3_open`; it does not call the safe filesystem path/handle APIs. A program with SQLite capability can therefore name a database outside the configured root.

**Required fix:** Enforce database containment in the SQLite VFS/open boundary, including journal/WAL sidecars and symlink/reparse races, or revise the security model and remove the false confinement promise. Add traversal, absolute-path, symlink/reparse, URI, and sidecar tests on Windows and Linux.

### P1 — Production web security defaults are weaker than the documented contract

Both web starters accept any non-empty `WEB_CSRF_SECRET`; they do not enforce the documented minimum of 32 bytes. Both also default `WEB_SECURE_COOKIES` to `0`, including in production. The operator guide tells deployers to set it, but the app can silently start with an insecure session-cookie attribute even when `WEB_ENV=production`.

**Required fix:** Validate secret strength at startup, reject invalid values, and require secure cookies in production unless an explicitly documented non-HTTPS development mode is selected. Test the startup matrix and emitted `Set-Cookie` attributes.

### P2 — Step 11 is not the requested Rust/Go/Node/Python comparison

The benchmark harness includes LLIR, Node, and Python only; it contains no Rust or Go targets. Its HTTP table also compares LLIR `/api/readyz` performing SQLite `SELECT 1` per request against static JSON responses in Node and Python. The report discloses this mismatch, but the data cannot support an equivalent-work framework ranking. The 64 KiB form result also grows sharply and includes process startup and LLIR payload construction, so it is not a parser-only throughput measurement.

**Required fix:** Add equivalent Rust and Go services and make each server perform the same work. Separate DB-backed and static-handler comparisons, isolate parser timing from process startup/input generation, pin CPU budgets, and publish raw result artifacts with compiler/runtime versions.

### P2 — WebSocket receive path lacks fragmented-message coverage

The C WebSocket receiver returns one data frame at a time and does not reassemble continuation frames. A peer may legally split a text message across frames; LLIR code parsing a Discord Gateway event can then receive incomplete JSON. Add bounded reassembly and tests for continuations, interleaved ping/pong, close handshake, invalid opcodes/RSV bits, malformed lengths, and maximum payload behavior.

### P2 — LSP JSON-RPC and compiler structure need deeper direct coverage

The LSP now has direct framing tests, but most JSON-RPC behavior is still covered through CLI E2E tests. Add direct tests for notification response rules, malformed and deeply nested JSON, partial reads, URI decoding (including Windows drive paths), unknown methods, and document-change ordering. `crates/llirc/src/codegen.rs` is over 6,000 lines; further feature work should be decomposed by lowering domain to keep changes reviewable.

## Remediated during this audit and verified

- The Discord sample no longer accepts `DISCORD_API_BASE`; it uses the strict fixed-host client. `discord_client_with_base` now enforces the official Discord API URL. A conspicuously named mock-only helper remains for loopback tests, and the regression suite checks both strict rejection and the production sample source.
- LSP message framing caps headers at 16 KiB and 64 lines, rejects duplicate/invalid `Content-Length`, truncated bodies, and invalid UTF-8. Five framing unit tests pass on Windows and WSL.
- Windows IOCP ingress-budget rejection drains queued request bytes before sending 503. Its focused regression passed five consecutive runs, then the full Windows security suite passed.
- Windows SQLite/OpenSSL fallback DLL loads use `LoadLibraryExA` restricted to the application directory and System32. The loader regression and full Windows C test coverage pass.
- Removed a redundant borrow flagged by the newer WSL Clippy version.

## Evidence and limits

- Fresh Windows verification on the reviewed checkout: `cargo test --workspace -- --test-threads=1` passes (**259 tests, 0 failures**). Afterward, `cargo fmt --all`, `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, and `git diff --check` all pass.
- Fresh WSL Ubuntu 24.04 verification on the same checkout: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace --target-dir /tmp/llir_target_review2 -- --test-threads=1` pass (**255 tests, 0 failures**). Clippy initially flagged one redundant borrow; it was fixed before this run.
- The added Discord regression test verifies that the production sample uses the fixed-host REST client and that custom API bases reject an untrusted host. The complete Windows and WSL suites include this test.
- Bounded fuzz verification: both native libFuzzer harnesses ran for 60 seconds under ASan+UBSan with no reported crash. Fuzzer/ASan process RSS peaked around 529 MiB for one harness and 286 MiB for the other; this reflects the instrumented fuzz process, not a production server RSS measurement.
- `cargo audit` scanned the locked Rust dependencies against 1,641 advisories and reported no known vulnerability.
- The first Windows full-suite run found an IOCP ingress-budget test failure. The failure was reproduced, the runtime was fixed, the focused test passed five consecutive runs, and the final full Windows run passed.
- The local Step 11 report points to raw JSON under ignored `target/benchmarks/`. Those artifacts are not reproducible repository evidence unless preserved with the report or regenerated.
- Source review confirms useful security controls exist (escaped HTML helpers, bounded form parsing, a CSRF MAC, rooted static-file resolution, safe default `allowed_mentions`, and default least-privilege Discord intents). They do not close the blockers above.
- This review does not approve a release, deployment, GitHub tag/release deletion, or repository rename.

## Exit criteria

1. Fix all P0/P1 findings and add regression tests for the exact failure modes.
2. After fixing the remaining blockers, rerun formatting, strict Clippy, complete Windows and Linux workspace tests, and C11 `-Wall -Wextra -Werror` plus ASan/UBSan checks.
3. Run a production-like staging exercise covering TLS/proxy headers, secure cookies, secret rotation, SQLite contention and backup/restore, Discord reconnect/resume and invalid credentials, shutdown, and resource bounds.
4. Rerun matched benchmarks for LLIR, Rust, Go, Node, and Python with equivalent workload and CPU/memory limits.
5. Have an independent reviewer recheck the fixes and update the readiness matrix from **NO-GO** only when all exit criteria have evidence.
