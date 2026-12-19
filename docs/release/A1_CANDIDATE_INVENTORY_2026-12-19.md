# A1 Candidate Input Inventory (2026-12-19)

- **Git base commit**: `b2266a8d925a0ed00f81189557edfb4e33a6199c` (`dirty=True`)
- **Generated (UTC)**: `2026-12-19T13:33:12Z`
- **`Cargo.lock` SHA-256**: `325f2b7976baccc4df753ac21d2fbdfa6b0ada617a23c445cdee28a594d8615c`
- **Candidate source digest SHA-256**: `392d438b28b0b6d5effa188ebaca54f2549c24613f7941b0519590d87507dea9`
- **JSON manifest**: [`A1_CANDIDATE_MANIFEST_2026-12-19.json`](A1_CANDIDATE_MANIFEST_2026-12-19.json)

## Counts

| Category | Count |
|---|---:|
| Tracked total | 232 |
| Modified tracked | 72 |
| Untracked non-ignored | 224 |
| Allowlisted candidate files | 455 |
| Excluded from distribution | 1 |
| Flagged sensitive/cache patterns | 0 |
| Missing files | 0 |

## Exclusions

| Path | State | Reason |
|---|---|---|
| `test/main.llh` | untracked | scratch user test file; excluded from release distribution allowlist |

## Ignore-rule notes

- `.gitignore` ignores `*.c` globally with explicit re-includes for `!crates/llirc/src/rt/*.c` and `!templates/android/app/src/main/cpp/*.c`.
- `.gitignore` excludes `target/`, `dist/`, `**/target_*/`, `*.db`, `*.log`, `kv_*.dat`, `tmp/`, `oracle_ports/`, `personal_ai_data/`, and `crates/llirc/tests/oracle_*.rs`.
- No sensitive, credential, database, or build-cache files were present in the non-ignored working tree.
- **Open release gate**: Before tagging a public release, commit the reviewed allowlist to a clean revision so `git_dirty` becomes `false`.
