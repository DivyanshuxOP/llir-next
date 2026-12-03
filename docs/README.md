# Documentation index

Use this page to find the document that answers the question. Reports are tied to their named versions, environments, fixtures, and test runs; older reports remain historical records.

## Start here

- [Repository overview](../ABOUT.md): language, compiler/runtime architecture, source map, security model, references, and current benchmark summary.
- [v1.0.0 release notes](releases/v1.0.0-release-notes.md): shipped features, verification, and known limits.
- [Contributor handoff](CODEX_HANDOFF.md): current architecture details, runtime environment variables, verification commands, and outstanding release gates.
- [v0.6.0 stress-test plan](V06_STRESS_TEST_PLAN.md): historical stress-test process and acceptance criteria.

## Performance

- [Windows IOCP comparison, Dec. 3, 2026](performance/windows-iocp-comparison-2026-12-03.md): five-round Windows comparison of LLIR IOCP on/off, a custom Rust fixture, Go, and Node.
- [Public research notes, Dec. 3, 2026](performance/llir-public-research-notes-2026-12-03.md): primary sources and limits on public claims.
- [Performance research and code audit, Dec. 3, 2026](performance/llir-performance-research-2026-12-03.md): compiler/runtime findings, experiments, and candidate optimizations. Treat its measurements as specific to the stated setup.
- [Matched HTTP benchmark, Dec. 2, 2026](performance/v1.0-matched-http-benchmark-2026-12-02.md): WSL keep-alive and fresh-connection comparison with methodology and A/B history.
- [Short HTTP benchmark, Dec. 2, 2026](performance/v1.0-short-http-benchmark-2026-12-02.md): an early run explicitly marked superseded; keep for its measurement history, not as a current ranking.
- [Mixed fast/slow HTTP benchmark, Dec. 3, 2026](performance/mixed-http-two-cpu-2026-12-03.md): mixed traffic results on a two-CPU WSL setup.

## Security, language, and web direction

- [Security and memory audit](security-and-memory-audit.md): implementation review, risks, mitigations, and platform limits.
- [Web framework background](llir-web-framework-background.md): research on whether higher-level website features belong in the runtime or an optional library.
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
