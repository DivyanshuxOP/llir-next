# Documentation index

Use this page to find the document that answers the question. Reports are tied to their named versions, environments, fixtures, and test runs; older reports remain historical records.

## Start here

- [Repository overview](../ABOUT.md): language, compiler/runtime architecture, source map, security model, references, and current benchmark summary.
- [Architecture map](ARCHITECTURE.md): module ownership, compiler flow, runtime build forms, dependencies, and safe refactoring seams.
- [LLIR vision](LLIR_VISION.md): the goal of one concise, agent-friendly language across scripts, networking, web, rendering, desktop, and Android, with current gaps called out.
- [Product roadmap and timeline](LLIR_PRODUCT_ROADMAP.md): milestone windows, dependencies, research conclusions, and release gates for the full vision.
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
- [Capability inventory](LLIR_CAPABILITY_INVENTORY.md): implemented, partial, prototype, and missing product capabilities, with source/test evidence.
- [v1.0.0 release notes](releases/v1.0.0-release-notes.md): shipped features, verification, and known limits.
- [Contributor handoff](CODEX_HANDOFF.md): current architecture details, runtime environment variables, verification commands, and outstanding release gates.
- [v0.6.0 stress-test plan](V06_STRESS_TEST_PLAN.md): historical stress-test process and acceptance criteria.

## Performance

- [Compiler timing output](performance/compiler-timings.md): opt-in phase JSON, platform behavior, and workload-harness usage.
- [M6 Windows benchmark baseline](performance/m6-baseline-windows.md) and [M6 Linux benchmark baseline](performance/m6-baseline-linux.md): reproducible JSON, matrix, SIMD/GPU, HTTP, and SDL3 desktop measurements.
- [Initial compiler frontend baseline, Dec. 8, 2026](performance/compiler-baseline-2026-12-08.md): three-run Windows/WSL2 smoke measurements with raw JSON and explicit limits.
- [Performance, memory, and ecosystem roadmap](LLIR_PERFORMANCE_MATURITY_ROADMAP.md): goals, parser/HTTP measurement plan, resource bounds, implementation priorities, and dependency-selection gates.
- [External library evaluation, Dec. 8, 2026](performance/library-evaluation-2026-12-08.md): source-backed shortlist with integration, licensing, footprint, and verification tradeoffs.
- [Universal-language research](performance/llir-universal-language-research-2026-12-08.md): primary-source research on performance, compiler/tooling, cross-platform apps, and safe library integration.
- [Windows IOCP comparison, Dec. 3, 2026](performance/windows-iocp-comparison-2026-12-03.md): five-round Windows comparison of LLIR IOCP on/off, a custom Rust fixture, Go, and Node.
- [Public research notes, Dec. 3, 2026](performance/llir-public-research-notes-2026-12-03.md): primary sources and limits on public claims.
- [Performance research and code audit, Dec. 3, 2026](performance/llir-performance-research-2026-12-03.md): compiler/runtime findings, experiments, and candidate optimizations. Treat its measurements as specific to the stated setup.
- [Matched HTTP benchmark, Dec. 2, 2026](performance/v1.0-matched-http-benchmark-2026-12-02.md): WSL keep-alive and fresh-connection comparison with methodology and A/B history.
- [Short HTTP benchmark, Dec. 2, 2026](performance/v1.0-short-http-benchmark-2026-12-02.md): an early run explicitly marked superseded; keep for its measurement history, not as a current ranking.
- [Mixed fast/slow HTTP benchmark, Dec. 3, 2026](performance/mixed-http-two-cpu-2026-12-03.md): mixed traffic results on a two-CPU WSL setup.

## Security, language, and web direction

- [Security and memory audit](security-and-memory-audit.md): implementation review, risks, mitigations, and platform limits.
- [Web framework background](llir-web-framework-background.md): research on whether higher-level website features belong in the runtime or an optional library.
- [Web framework phase](LLIR_WEB_FRAMEWORK_PHASE.md): in-progress Windows/Linux-first frontend and backend scope, architecture, timeline, security/performance gates, and non-goals; request-scoped response headers are the first implementation slice.
- [Web framework implementation plan](superpowers/plans/2026-12-10-llir-web-framework.md): staged, testable work from response headers through a server-rendered starter app.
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
