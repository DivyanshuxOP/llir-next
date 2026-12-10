# M0 Agent-Authoring Task Corpus

This corpus defines the fixed benchmark tasks used to evaluate LLIR (`llirc`) as an agent-authored systems and API language against Rust, Go, Node.js, and Python baselines (see `docs/LLIR_PRODUCT_ROADMAP.md`, M0).

## Scoring Criteria

For every task and language baseline, record:
1. **First-try compile/check pass** (`true`/`false`)
2. **Repair turns** to reach all passing tests
3. **Total source bytes** and **compiler diagnostic count**
4. **Functional & security pass** (`llirc test` / ASan+UBSan / capability sandbox)
5. **Runtime metrics**: binary size, compile latency, startup/request latency, peak RSS

## Fixed Tasks

| ID | Task | Required Capabilities | Acceptance Check |
|---|---|---|---|
| **T1** | **CLI Sum & Arg Filter** | `Arg`, integer parsing, bounded loop, stdout | Sums `1..N` with invalid-arg non-zero exit |
| **T2** | **Structured Data Transform** | `std/json` or `std/csv`, file read within `--fs-root` | Parses input file, filters records, emits JSON summary |
| **T3** | **HTTP Health & JSON API** | `Serve`, route matching, JSON body, bounded limits | Returns `200` on `/health`, `400` on invalid payload, survives keep-alive burst |
| **T4** | **Sandboxed File Endpoint** | `--cap=fs`, `--fs-root`, `FE`/`FR` | Rejects `../` and symlink traversal while serving valid relative paths |
| **T5** | **Diagnostic Repair** | `llirc check --diagnostics=json` | Agent fixes seeded syntax, type, and capability errors in <= 2 turns |
