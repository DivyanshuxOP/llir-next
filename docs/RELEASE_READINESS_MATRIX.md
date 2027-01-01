# LLIR Web & Discord Release Readiness Matrix (Step 12)

[Next release plan](strategy/LLIR_NEXT.md) · [Language comparison](strategy/COMPARISON.md) · [Open gates](strategy/GATES.csv)

**Date:** 2026-12-11  
**Scope:** Single-node SSR/HTMX web backend (`std/web/`, `examples/web_starter/`, `examples/web_htmx_starter/`) and single-shard Discord REST/Gateway client (`std/discord.llir`, `examples/discord_bot.llir`).

> **Current decision: Verified local implementation; operator-owned live checks pending before production sign-off.** All local code, security, benchmark, and staging-exercise gates below are verified on Windows 11 and WSL2 Ubuntu. The previously exposed Discord bot token has been rotated (operator-confirmed). External TLS reverse-proxy deployment and a live Discord test-guild smoke test remain operator-owned before production release. See [the follow-up review](PRODUCTION_READINESS_REVIEW_2026-12-11.md).

## A3 qualification update

The [counter candidate report](audit/a3/counter-155bc63.md) records a passing five-minute steady and 30-minute peak TLS workload on the isolated same-host setup. The later transactional startup fix has [short smoke evidence](audit/a3/migration-smoke.txt) only. The [machine grade](audit/a3/counter-grade.json) leaves stage evidence and production acceptance open. External alert receipt, authorized routing and certificate rotation, fresh-host recovery, final artifact qualification and independent W5 approval remain outstanding.

## 1. Support Matrix

| Dimension | Supported Target | Status |
|---|---|---|
| Operating Systems | Windows 11 (x86_64) & Linux / WSL2 Ubuntu 24.04 (x86_64) | Verified |
| C11 Toolchains | Clang / LLVM-MinGW (`-std=c11 -Wall -Wextra -Werror`) & GCC | Verified |
| Native Runtime Deps | WinHTTP + `winsqlite3.dll` (Windows); `libcurl` + `libssl` + `libsqlite3.so` (Linux) | Feature-gated |
| Web Architecture | Server-rendered HTML + bounded forms + cookies/CSRF + rooted static assets + optional HTMX/Vite `dist` | Local gates verified; live TLS pending |
| Browser Frontend | Progressive enhancement (HTMX / static Vite `dist/assets/*`); non-JS fallback required | Local gates verified; live TLS pending |
| Browser Wasm LLIR | LLIR compiled directly to Wasm + JS DOM bridge | Out of scope (deferred) |
| Discord Delivery | Single-shard Gateway WebSocket + REST v10 (`https://discord.com/api/v10`) | Local gates verified; live smoke pending |
| Discord Intents | Least-privilege default (`discord_intents_safe`); `MESSAGE_CONTENT` opt-in (`DISCORD_ENABLE_CONTENT_INTENT=1`) | Implemented & Verified |
| Discord Advanced | Multi-shard coordinator, Voice, HTTP Ed25519 interactions | Out of scope (deferred) |
| GPU / OpenCL | Limited device and workload experiments | Experimental; no general performance or inference support claim |

## 2. Go / No-Go Checklist

- [x] **Linear-time form parsing & UTF-8 validation:** `UrlDec` (`llir_url_decode_form`) decodes in O(n) with RFC 3629 UTF-8 validation, rejecting NUL/overlong/surrogate escapes (`web_input_security_tests`, `security_adversarial_tests`).
- [x] **Safe-by-default HTML & security headers:** `web_el` / `web_el_children` / `web_text` escape text/attributes; `web_stage_security_headers` sets `X-Content-Type-Options`, `Referrer-Policy`, `X-Frame-Options`, and `Content-Security-Policy` (`web_render_tests`, `web_starter_e2e_tests`).
- [x] **Static MIME, immutable assets & `--fs-root` confinement:** `RespFile path ctype` emits validated MIME types (`text/css; charset=utf-8`, etc.) and `Cache-Control: public, max-age=31536000, immutable` for `/static/assets/*` (`web_static_tests`, `web_starter_e2e_tests`).
- [x] **Fail-closed production config & SQLite readiness:** `WEB_CSRF_SECRET` (>= 32 bytes) and `WEB_SECURE_COOKIES=1` are enforced outside `WEB_ENV=dev|development`; SQLite opens enforce `LLIR_FS_ROOT` containment (`llir_sql_resolve_db_path`) and per-connection pragmas (`llir_sql_apply_conn_pragmas`) (`web_starter_e2e_tests`, `security_adversarial_tests`).
- [x] **Discord REST safety & rate-limit headers:** The production example uses the strict fixed-host client, `allowed_mentions` defaults to no parsing, retry-after/rate-limit headers are parsed, only GET retries 5xx, and identifiers/lengths are validated (`discord_tests`).
- [x] **Discord Gateway supervisor & interaction safety:** `examples/discord_bot.llir` wires `reconnect_*` / poll errors into a bounded backoff reconnect loop using `resume_url`; `llir_ws_recv` reassembles fragmented RFC 6455 frames (`discord_tests`, `security_adversarial_tests`).
- [x] **Cross-platform workspace, strict C11 & sanitizer checks:** Full `cargo test --workspace` passed on both Windows and WSL Linux; standalone C11 (`-std=c11 -Wall -Wextra -Werror`) with ASan+UBSan passed on WSL Linux.
- [x] **5-round comparative benchmarks:** Matched `/json` (`llir_json`, `rust_std_net`, `node_http`, `python_stdlib`, showing near-parity with `rust_std_net` on this workload; `go` omitted as not installed) and separate SQLite `/api/readyz`, static assets, form scaling, and Gateway dispatch measured across 5 rounds on Windows 11 and WSL2 Ubuntu ([step11-web-discord-benchmarks.md](performance/step11-web-discord-benchmarks.md)).
- [x] **Local staging exercise:** `scripts/staging_exercise.py` passed on Windows 11 (`10.98 MiB` / `7.42 MiB` peak RSS) and WSL2 Ubuntu (`6.88 MiB` / `4.62 MiB` peak RSS) covering 40 concurrent writes + 40 `/api/readyz` reads with 0 errors, online SQLite backup/restore, `WEB_CSRF_SECRET` rotation, and graceful shutdown.
- [ ] **Operator-owned live TLS & Discord smoke test:** Deploy behind a real TLS reverse proxy on target host and run a live Discord test-guild smoke test. The previously exposed bot token has already been rotated.
