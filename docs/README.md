# Documentation index

Use this page to find the document that answers the question. Reports are tied to their named versions, environments, fixtures, and test runs; older reports remain historical records.

## Start here

- [LLIR engineering handbook](engineering/01-research-and-decisions.md) connects research and architecture to implementation, test selection, performance measurement, release decisions and recovery in seven linked guides.
- [Ecosystem roadmap](LLIR_ECOSYSTEM_ROADMAP.md) and [160-task tracker](LLIR_ECOSYSTEM_BACKLOG.csv) cover the compiler, frameworks, platform integrations, tooling and operations.
- [Production roadmap and execution backlog](LLIR_PRODUCTION_GAMEPLAN.md) maps release decisions, efficiency experiments, dependencies, and expansion milestones to acceptance tests.

- [Repository overview](../ABOUT.md): language, compiler/runtime architecture, source map, security model, references, and current benchmark summary.
- [Architecture map](ARCHITECTURE.md): module ownership, compiler flow, runtime build forms, dependencies, and safe refactoring seams.
- [LLIR vision](LLIR_VISION.md): the goal of one concise, agent-friendly language across scripts, networking, web, rendering, desktop, and Android, with current gaps called out.
- [Product roadmap and timeline](LLIR_PRODUCT_ROADMAP.md): milestone windows, dependencies, research conclusions, and release gates for the full vision.
- [M8 Android phase](M8_ANDROID_PHASE.md): experimental ABI/build evidence, partial Java/JNI platform integrations, and the gated Android platform plan.
- [LLIR Android framework A1–A14 implementation plan](superpowers/plans/2026-12-15-llir-android-framework-a1-a10.md): experimental ABI/build path, current integration limits, device gates, and support decision. LocalMesh is treated as a separate consumer.
- [LLIR engineering plan by fragments](superpowers/plans/2026-12-17-llir-engineering-fragments.md): ordered compiler, performance, runtime, Android framework, ecosystem, and release work with objectives and acceptance gates.
- [M8 Android ABI boundary decision](M8_ANDROID_ABI_DECISION.md): current generated-C/JNI constraints and the selected narrow module boundary before Android APIs rely on it.
- [LLIR Android module ABI v1](ANDROID_MODULE_ABI.md): experimental exported function contract, scalar/UTF-8 mappings, ownership, error, thread-safety, and unload rules.
- [LLIR Android module ABI v2](ANDROID_MODULE_ABI_V2.md): F5 ABI v2 contract adding bounded `Bytes`, opaque generation-checked `LlirAbiHandle`s, lifecycle drain/re-init, and compatibility rules.
- [LLIR Android support decision (F8)](ANDROID_SUPPORT_DECISION.md): evidence-based go/no-go decision keeping Android experimental until multi-device and API 37+ hardware gates pass.
- [F9 task corpus and diagnostics report](performance/f9-task-corpus-2026-12-18.md): reproducible failure/correction task corpus, `o200k_base` token counts, compile/run timings, and source-located `E_CAPABILITY` fix.
- [Gate 2 Linux open-loop HTTP benchmark](performance/open-loop-linux-2026-12-18.md): pinned-CPU open-loop comparison of LLIR vs Rust, Go, Node.js, and Python (`p50`/`p95`/`p99`, CPU/req, peak RSS).
- [Gate 3 speculative-accept-read A/B report](performance/open-loop-linux-2026-12-19.md): `llir_ev_accept_all` speculative read cut Linux open-loop median `p50` by 53.1% (`1.739 → 0.816 ms`) at flat `2,816 KiB` RSS.
- [Open-loop `accept4` no-sleep report](performance/open-loop-linux-accept4-2026-12-19.md): eliminated the 1 ms `llir_sleep(1)` stall on `EAGAIN`, cutting `p95` to `1.398 ms`, `p99` to `1.772 ms`, and CPU/req to `0.0778 ms`.
- [Open-loop worker-sizing RSS report](performance/open-loop-linux-rss-2026-12-19.md): CPU-aware default worker sizing achieved **`2,048 KiB` peak RSS** (below Rust's `2,176 KiB`), **`0.746 ms` `p50`**, **`1.186 ms` `p95`**, and **`0.0644 ms` CPU/req** on 1-CPU Linux.
- [Response-header fast-path benchmark](performance/open-loop-linux-2026-12-19-resp-header.md): ten-round mixed-route WSL2 comparison and on/off A/B with strict response validation, runtime versions, binary/source hashes, and explicit limits.
- [LLIR v1.0 normative language reference](LLIR_V1_LANGUAGE_REFERENCE.md): Gate 1 versioned reference with stable `LLIR-1.*` section IDs covering syntax, types, control flow, errors, capabilities, and `.llh` conversion.
- [Gate 1 & Gate 3 security/lifetime review](security/GATE1_GATE3_REVIEW_2026-12-18.md): independent ABI v2 approval and threat-model findings keeping production web/security claims gated.
- [Ecosystem, semver, and repository boundary policy](ECOSYSTEM_AND_SEMVER_POLICY.md): Gate 4 stdlib versioning, dependency/lockfile policy, and public history hygiene.
- [LLIR Android runtime profile](ANDROID_RUNTIME_PROFILE.md): NDK dependency inventory, runtime-closure measurements, ABI lifecycle contract, and remaining Android host integration gaps.
- [Codebase scorecard and engineering checklist (2026-12-18)](LLIR_CODEBASE_SCORECARD_2026-12-18.md): evidence-graded implementation checklist, workload-specific language comparisons, ratings, risks, and ordered follow-up work.
- [LLIR 5/5 maturity program](LLIR_5_OF_5_PROGRAM.md): evidence gates and sequenced work for advancing every scorecard area without inflating ratings.
- [LLIR 5/5 engineering handoff plan](superpowers/plans/2026-12-18-llir-5-of-5-handoff.md): detailed workstreams, file touchpoints, acceptance criteria, dependencies, and external gates for a future engineer or agent.
- [M0 architecture & safety decision record](M0_DECISION_RECORD.md): C11 backend lock, ownership/safety guarantees, and `1.0.0+` compatibility policy.
- [M1 module & `Import` contract](M1_MODULE_CONTRACT.md): path confinement, deduplication, cumulative budgets, and LSP import parity.
- [M2.2 memory & ownership model](M2_MEMORY_MODEL.md): scoped arenas, automatic promotion, `Shared`/`Weak` RC, and deterministic cleanup.
- [M1–M3 completion summary](M1_M3_COMPLETION_SUMMARY.md): implemented M1–M3 modules, opcodes, CLI/LSP tooling, and cross-platform test/sanitizer evidence.
- [M4 desktop prototype gate](M4_DESKTOP_PROTOTYPE_GATE.md): 2-candidate evaluation criteria and fixtures for native OS widgets vs. SDL3 + GPU.
- [M5 packaging & distribution](M5_PACKAGING.md): packaged web/desktop app build, install, uninstall, and signing workflow.
- [M4–M6 & PC desktop completion summary](M4_M6_COMPLETION_SUMMARY.md): SDL3 desktop stack, M6 benchmarks/optimizations, PC UI theme/layout widgets, and current Windows/Linux verification evidence.
- [End-to-end execution plan](superpowers/plans/2026-12-08-llir-universal-language.md): ordered workstreams, exact verification gates, and the live baseline task ledger.
- [First implementation slice: `llirc check`](superpowers/plans/2026-12-08-llirc-check-command.md): test-first plan for check-only compiler feedback.
- [CLI typo-safety slice](superpowers/plans/2026-12-08-cli-unknown-options.md): reject unsupported flags instead of silently continuing.
- [Full technical guide](LLIR_TECHNICAL_GUIDE.md): current v1.0.0 language/compiler/runtime, parser token limits, CPU/RAM budgets, HTTP pipelining, performance evidence, and external-library strategy.
- [Dual-source syntax (`.llir` & `.llh`)](DUAL_SOURCE_SYNTAX.md): compact agent `.llir` and human-readable `.llh` formats sharing one type checker and C11 backend.
- [Language compatibility and regression matrix](LANGUAGE_COMPATIBILITY_MATRIX.md): maps documented source forms and runtime surfaces to their contracts and regression suites, with coverage limits called out.
- [Source conversion protocol](SOURCE_CONVERSION_PROTOCOL.md): `llirc convert` contract, lossless CST round-tripping, import relocation, and verified `o200k_base` token/cost measurements.
- [Runtime efficiency plan](RUNTIME_EFFICIENCY_PLAN.md): streaming text/allocation targets, slab trimming, network pool tuning, and Windows HTTP/CLI measurements.
- [LLIR service rollout guide](SERVICE_ROLLOUT_GUIDE.md): safe single-service cutover, rollback, health checks, and evidence limits.
- [Capability inventory](LLIR_CAPABILITY_INVENTORY.md): implemented, partial, prototype, and missing product capabilities, with source/test evidence.
- [Codebase review (2026-12-16)](LLIR_CODEBASE_REVIEW_2026-12-16.md): prioritized compiler/runtime risks, platform and documentation gaps, product expansion areas, and verification scope.
- [v1.0.0 release notes](releases/v1.0.0-release-notes.md): shipped features, verification, and known limits.
- [Upgrade summary (2026-12-14)](UPGRADE_SUMMARY_2026-12-14.md): dual-source `.llir`/`.llh` converter, runtime/Linux optimizations, agent skill sync, and website redesign.
- [Contributor handoff](CODEX_HANDOFF.md): current architecture details, runtime environment variables, verification commands, and outstanding release gates.
- [v0.6.0 stress-test plan](V06_STRESS_TEST_PLAN.md): historical stress-test process and acceptance criteria.

## Performance

- [Compiler timing output](performance/compiler-timings.md): opt-in phase JSON, platform behavior, and workload-harness usage.
- [M6 Windows benchmark baseline](performance/m6-baseline-windows.md) and [M6 Linux benchmark baseline](performance/m6-baseline-linux.md): reproducible JSON parse/encode, matrix, SIMD/GPU, HTTP, and SDL3 desktop measurements.
- [Initial compiler frontend baseline, Dec. 8, 2026](performance/compiler-baseline-2026-12-08.md): three-run Windows/WSL2 smoke measurements with raw JSON and explicit limits.
- [Compiler import and codegen optimizations, Dec. 12, 2026](performance/compiler-import-setup-2026-12-12.md): lazy import-root setup, function-free inference fast path, output-buffer reservation, and paired phase measurements.
- [Performance, memory, and ecosystem roadmap](LLIR_PERFORMANCE_MATURITY_ROADMAP.md): goals, parser/HTTP measurement plan, resource bounds, implementation priorities, and dependency-selection gates.
- [External library evaluation, Dec. 8, 2026](performance/library-evaluation-2026-12-08.md): source-backed shortlist with integration, licensing, footprint, and verification tradeoffs.
- [Universal-language research](performance/llir-universal-language-research-2026-12-08.md): primary-source research on performance, compiler/tooling, cross-platform apps, and safe library integration.
- [Platform, safety, and performance research (2026-12-16)](research/llir_platform_safety_research_2026-12-16.md): source-backed guidance for C runtime safety, Android, WASI, benchmarking, and external-library integration.
- [Windows IOCP comparison, Dec. 3, 2026](performance/windows-iocp-comparison-2026-12-03.md): five-round Windows comparison of LLIR IOCP on/off, a custom Rust fixture, Go, and Node.
- [Public research notes, Dec. 3, 2026](performance/llir-public-research-notes-2026-12-03.md): primary sources and limits on public claims.
- [Performance research and code audit, Dec. 3, 2026](performance/llir-performance-research-2026-12-03.md): compiler/runtime findings, experiments, and candidate optimizations. Treat its measurements as specific to the stated setup.
- [Matched HTTP benchmark, Dec. 2, 2026](performance/v1.0-matched-http-benchmark-2026-12-02.md): WSL keep-alive and fresh-connection comparison with methodology and A/B history.
- [Short HTTP benchmark, Dec. 2, 2026](performance/v1.0-short-http-benchmark-2026-12-02.md): an early run explicitly marked superseded; keep for its measurement history, not as a current ranking.
- [Mixed fast/slow HTTP benchmark, Dec. 3, 2026](performance/mixed-http-two-cpu-2026-12-03.md): mixed traffic results on a two-CPU WSL setup.

## Security, language, and web direction

- [Discord + web production-readiness research and step-by-step plan](PRODUCTION_READINESS_RESEARCH_2026-12-11.md): code findings, official Discord/OWASP/browser research, phased implementation checklist, security/performance gates, and release criteria.
- [Web deployment & operations contract](WEB_DEPLOYMENT_OPERATIONS.md): environment/secret validation, TLS/reverse-proxy boundary, SQLite WAL/backup/restore, and health/readiness probes.
- [Web & Discord release readiness matrix](RELEASE_READINESS_MATRIX.md): supported targets, out-of-scope boundaries, and Step 12 go/no-go checklist.
- [Web & Discord production-readiness review](PRODUCTION_READINESS_REVIEW_2026-12-11.md): source-verified release blockers, evidence limits, and explicit exit criteria.
- [Step 11 Web & Discord 5-round benchmarks](performance/step11-web-discord-benchmarks.md): Windows 11 and WSL2 Ubuntu 5-round measurements for `/api/readyz`, static assets, form decode scaling, and Discord Gateway dispatch.
- [Security and memory audit](security-and-memory-audit.md): implementation review, risks, mitigations, and platform limits.
- [Web framework background](llir-web-framework-background.md): research on whether higher-level website features belong in the runtime or an optional library.
- [Web framework phase](LLIR_WEB_FRAMEWORK_PHASE.md): W1–W5 implementation and starters (`web_starter`, `web_htmx_starter`); local security, workspace, matched benchmark, and staging-exercise gates are verified, while operator-owned live TLS deployment remains.
- [Web framework implementation plan](superpowers/plans/2026-12-10-llir-web-framework.md): staged work from response headers through the server-rendered starter, with implementation progress and remaining release gates.
- [Android framework A1–A14 plan](superpowers/plans/2026-12-15-llir-android-framework-a1-a10.md): experimental ABI v2, partial platform integrations, local-network/audio contracts, and the A9 benchmark/symbol audit ([android-framework-a9.md](performance/android-framework-a9.md)).
- [Oracle services LLIR migration design](superpowers/specs/2026-12-10-oracle-services-llir-design.md): deployment inventory, shared ecosystem shape, security/resource policy, and per-service readiness status.
- [Oracle services LLIR migration plan](superpowers/plans/2026-12-10-oracle-services-llir-migration.md): ordered source-parity, testing, data, and one-at-a-time PM2 rollout gates for all five services.
- [LLIR v0.2 specification](llir-v0.2-spec.md): historical language design reference; check current parser and compiler behavior for the current surface.
- [Fuzzing guide](../fuzz/README.md): available fuzz harness guidance.

## Release and planning records

- [`releases/`](releases/): version-specific stress and release reports.
- [`superpowers/specs/`](superpowers/specs/): design documents.
- [`superpowers/plans/`](superpowers/plans/): implementation plans, including the [Windows IOCP performance plan](superpowers/plans/2026-12-03-windows-iocp-performance.md).
- `research.md`: early exploratory notes; some proposed work predates the current implementation and may be obsolete.

## Evidence conventions

- A performance result applies to the exact server fixture, runtime/compiler version, platform, CPU budget, client, route, and test duration named in its report.
- Academic papers and other systems are design references, not evidence that LLIR has the same performance or guarantees.
- Local ignored `target_*` outputs are not part of the repository's reproducible public evidence unless the matching harness and fixture sources are checked in and described.
