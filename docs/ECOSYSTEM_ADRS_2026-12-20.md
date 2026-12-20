# LLIR Ecosystem Architecture Decision Records (`2026-12-20`)

These concise ADRs record evidence-based **defer / scope / keep-lean** decisions for remaining P2/P3 ecosystem backlog items (`DB08`, `PKG08`, `BOT08`, `DOC08`, `FUT02–07`). No speculative backend, driver, or registry is added without measured demand and named ownership.

---

## 1. `DB08` — Second Database Adapter (Postgres / Other)
- **Decision**: **Defer.** Keep SQLite (`std/sqlite.llir`, `rt_sqlite.c`, `SQLTx*` transactions/savepoints, WAL) as the sole supported built-in database adapter.
- **Rationale**: Requires two independent production users, a named maintenance owner, and transaction/packaging parity proof before adding a second driver.
- **Revisit trigger**: Two pilot services hitting single-writer SQLite contention ceilings on measured workloads.

## 2. `PKG08` — Public Package Registry Investment
- **Decision**: **Defer.** Prefer local paths (`llir.toml`), pinned git commits (`40`/`64`-char hex SHA), deterministic `llir.lock` SHA-256 digests, and `verify_offline_cache` (`PKG03`).
- **Rationale**: Operating a public registry requires multiple independent maintainers, abuse moderation, signing infrastructure, and disaster recovery plans that exceed current team capacity.

## 3. `BOT08` — Discord Plugins, Sharding & Voice
- **Decision**: **Defer.** Keep optional extensions outside single-shard defaults (`std/discord.llir`, `std/discord/framework.llir`).
- **Rationale**: Sharding, voice media pipelines, and dynamic plugins carry high operational complexity; add only with measured guild scale, named owner, and lifecycle/shutdown contract.

## 4. `DOC08` — Quarterly Claims Review & Stale Measurement Policy
- **Decision**: **Active policy.** Every performance, security, or readiness claim cited in docs must link to:
  1. Exact git revision (or commit hash)
  2. OS / hardware / compiler environment
  3. Reproducible script or test path
- **Action**: Historical baselines under `docs/performance/` (e.g., `2026-12-02`–`2026-12-08`) remain archived for provenance; current authoritative numbers live in [MEASUREMENT_LEDGER_2026-12-20.md](performance/MEASUREMENT_LEDGER_2026-12-20.md) and [HTTP_OPERATING_ENVELOPE_2026-12-20.md](performance/HTTP_OPERATING_ENVELOPE_2026-12-20.md). External human owner assignment remains flagged TBD alongside `SEC07` / `OPS07`.

## 5. `FUT02` — WebAssembly (Wasm) Portability Assessment
- **Decision**: **Defer** (research scoped).
- **Mapping**:
  - Core language + `rt_core.c` (`239 KiB` emitted for `--cap=none`) maps cleanly to Wasm linear memory with zero OS calls.
  - Excluded / host-import gated: `rt_fs.c`, `rt_net_sql.c`, `rt_sqlite.c`, `rt_threads.c`, `rt_process.c`, `rt_ffi.c`, `rt_gpu.c`, `rt_ui_sdl3.c`.
  - Browser event loop requires async host imports (`fetch`, `setTimeout`, canvas/DOM).
  - Minimum viable parity corpus: `cli_e2e_tests` pure-compute subset + JSON/string/Enum/Match tests.

## 6. `FUT03` — iOS Feasibility Assessment
- **Decision**: **Defer.**
- **Gaps**: Requires macOS/Xcode build host, Apple Developer signing/provisioning, physical iOS device lab, UIKit/Swift lifecycle bridge, and dedicated maintainer. None are currently available.

## 7. `FUT04` — Alternate Code Generation Backend Assessment
- **Decision**: **Keep C11 backend.**
- **Measured basis**: For minimal `(P "hi")`, LLIR frontend+lowering+C-emit takes **`0.32 ms`** (`6.07 MiB` peak); `clang`+`lld` linking accounts for **`219.7 ms` (96.8%)** ([MEASUREMENT_LEDGER_2026-12-20.md](performance/MEASUREMENT_LEDGER_2026-12-20.md)).
- **Rationale**: Replacing C11 with LLVM/Cranelift/custom backend adds large dependency and maintenance cost for < 3.2% frontend overhead, while breaking C11 portability (`clang`, `gcc`, strict `-Werror` parity).

## 8. `FUT05` — Self-Hosting (`llirc` in LLIR) Research Scope
- **Decision**: **Do NOT start rewrite yet** (explicitly gated by user decision & maturity criteria).
- **Current readiness**:
  - Available: `Enum` / `Variant` / `Match`, `Struct`, `Result` / `Try`, `StrBuf`, `ByteAt` / `Chr`, `SQLTx`, atomic `FileWrite`, `std/` imports.
  - Required before any bootstrap attempt:
    1. Completed 24-hour Oracle soak (`W5` / `OPS01`).
    2. Independent security & ABI review (`SEC07`).
    3. Reproducible dual-OS clean CI (`REL02`).
    4. Full parser/AST/span/typecheck specification parity + stage0 → stage1 → stage2 byte-identical bootstrap proof.

## 9. `FUT06` — 2D / 3D Rendering & Inference Demand Assessment
- **Decision**: **Separate workloads; defer new abstractions.**
  - **2D UI**: SDL3 + software fallback (`std/ui.llir`, `std/ui_sdl3.llir`) covers desktop baselines.
  - **3D / Compute GPU**: Keep behind explicit `--cap=gpu` (`rt_gpu.c`, optional runtime omission already verified at `-52.7%` C size).
  - **Local ML inference**: Out of scope for core runtime; no default bundling.

## 10. `FUT07` — Experiment Selection
- **Decision**: **Select zero new speculative experiments** while `W5` (24h soak), `D2` (cloud LLM eval), `SEC07` (independent review), and `X5` (Android physical device lab) remain open.
- **Rationale**: Highest engineering return is closing production-readiness gates rather than starting an unstaffed platform experiment. `FUT08` remains deferred until a future experiment is explicitly chartered.
