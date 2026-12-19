# X6 / X7 Follow-On Prioritization Brief (2026-12-19)

> Status: Planning brief only. Do **not** integrate speculative backends into default builds until each gate below is met.

## X6 — Editor & Authoring Improvements (After `D2`)

Target the 5 highest-frequency authoring failures observed in the 30-task corpus ([f9_task_corpus.py](../../scripts/f9_task_corpus.py)):
1. **Cross-import LSP go-to-definition** (jumping into `std/*.llir` and relative imported files).
2. **Exact capability quick-fixes** (offer `--cap=fs`/`net`/`env`/`sqlite`/`ffi` hint in LSP code actions for `E_CAPABILITY`).
3. **Unused-`Result` quick-fix** (suggest `IsOk`/`ResultValue`/`UnwrapOr` when `Result` is dropped).
4. **Arity diagnostics** for built-ins (`SBNew`, `ByteAt`, `FSumInts`, `P`).
5. **`.llh` / `.llir` side-by-side preview** preserving UTF-8 no-BOM formatting.

## X7 — Architecture Bet Ranking (Months 10–12)

| Candidate | Value | Risk / Cost | Gate Required Before Prototyping |
|---|---|---|---|
| Leaner `--cap=none` C header | Cuts `clang` parse time (currently 96.9% of total compile) | Low | Paired `--timings=json` win ≥ 20% on cold `1k_real` |
| Tagged-union `Enum` / `Match` | Major prerequisite for clean self-hosted `llirc` AST/IR | Medium | RFC + dual-source `.llir`/`.llh` round-trip tests |
| Browser / Wasm target | Expands reach beyond server-rendered HTML | High | 2 real consumers, named owner, parity suite, size budget |
| iOS / extra GPU backends | Platform expansion | High | 2 real consumers, physical device lab, packaging path |
