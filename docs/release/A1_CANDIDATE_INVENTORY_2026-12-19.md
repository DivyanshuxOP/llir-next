# A1 Candidate Input Inventory (2026-12-19)

- **Git base commit**: `9fbf723c3185aa6256154c2fea574e8d070a9196` (`dirty=True`)
- **Generated (UTC)**: `2026-12-19T14:01:05Z`
- **`Cargo.lock` SHA-256**: `325f2b7976baccc4df753ac21d2fbdfa6b0ada617a23c445cdee28a594d8615c`
- **Candidate source digest SHA-256**: `9acb627d9d83bdfb27e7804350ac37a578b9e5e04f81907c13aa7d6ec6fa88b6`
- **JSON manifest**: [`A1_CANDIDATE_MANIFEST_2026-12-19.json`](A1_CANDIDATE_MANIFEST_2026-12-19.json)

## Counts

| Category | Count |
|---|---:|
| Tracked total | 455 |
| Modified tracked | 4 |
| Untracked non-ignored | 4 |
| Allowlisted candidate files | 458 |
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
