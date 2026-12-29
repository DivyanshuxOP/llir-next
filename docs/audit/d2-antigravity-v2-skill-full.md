# D2 Full 180-Attempt Antigravity Evaluation — Source-Synced Skill v2 (`b62a9a2`)

Date: 2026-12-29
Model: `gemini-4-hydrogen-low` (`max_repairs = 0`, single shot, zero tools, isolated `bwrap` compilation & scoring)
Corpus: 30 tasks × 2 formats (`.llir`, `.llh`) × 3 trials = **180 attempts**
Antigravity CLI: `1.6.4` (prior baseline and v1 used `1.6.3`; same `model`, `schedule_sha256`, and `compiler_sha256`)
Quota remaining at completion: **93%** weekly, **72%** five-hour (`0` provider errors in final 180-row JSONL).

## Three-way comparison

| Condition | `.llir` attempts | `.llh` attempts | Total | `.llir` `≥2/3` | `.llh` `≥2/3` | `.llir` `3/3` | `.llh` `3/3` | `.llir` output tokens | `.llh` output tokens |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Baseline (no skill) | `0/90` (`0.0%`) | `0/90` (`0.0%`) | `0/180` (`0.0%`) | `0/30` | `0/30` | `0/30` | `0/30` | `38,099` | `35,670` |
| Expanded skill v1 | `77/90` (`85.6%`) | `58/90` (`64.4%`) | `135/180` (`75.0%`) | `26/30` | `19/30` | `25/30` | `18/30` | `34,047` | `40,336` |
| **Source-synced skill v2 (`b62a9a2`)** | **`88/90` (`97.8%`)** | **`87/90` (`96.7%`)** | **`175/180` (`97.2%`)** | **`30/30`** | **`29/30`** | **`28/30`** | **`28/30`** | **`27,044`** (`-2.9%` vs `.llh`) | `27,848` |

- **Target (`≥27/30` solved tasks per format):** **PASSED on both formats** — `.llir` **`30/30`**, `.llh` **`29/30`**, single-shot with zero repairs.
- **Token trade-off (full totals across 90 attempts/format):**
  - Output tokens fell `-20.6%` for `.llir` (`34,047 → 27,044`) and `-31.0%` for `.llh` (`40,336 → 27,848`).
  - Thinking tokens fell `-23.7%` for `.llir` (`30,316 → 23,130`) and `-35.0%` for `.llh` (`36,121 → 23,461`).
  - Input tokens rose `+53.4%` for `.llir` (`742,266 → 1,138,694`) and `+67.4%` for `.llh` (`707,340 → 1,183,916`) due to the fuller `b62a9a2` reference; cache-read tokens were `1,811,969` (`.llir`) and `1,786,790` (`.llh`).

## Complete failure breakdown (5/180, all compile-stage)

| Attempt | Stage | Error | Root cause |
| :--- | :--- | :--- | :--- |
| `conc_channel_send_recv__llh__t2` | `compile` | `Reserved keyword cannot be used as identifier: 'recv'` | Named variable `recv` |
| `conc_channel_send_recv__llh__t3` | `compile` | `Reserved keyword cannot be used as identifier: 'recv'` | Named variable `recv` |
| `conc_channel_send_recv__llir__t3` | `compile` | `Reserved keyword cannot be used as identifier: 'recv'` | Named variable `recv` |
| `data_map_lookup__llir__t3` | `compile` | `Invalid expression in value context` | Wrote `(Map "k" "val")` instead of literal `(M "k" "val")` |
| `data_vec_sum__llh__t1` | `compile` | `Invalid expression in value context` | Wrote `@Vec(10, 20, 12)` instead of literal `@V(10, 20, 12)` |

Zero runtime failures and zero wrong-output failures across all 180 attempts.

## Run identity & scope notes

- Frozen prompt inputs were loaded directly via `git show b62a9a2:...` after uncommitted working-tree edits (fixing `Sh`/`Exec` descriptions and documenting reserved identifiers including `recv`/`send`/`close`) appeared in `.agents/skills/llir/SKILL.md` and `.agents/skills/llir/examples-and-errors.md`. Those working-tree edits were left untouched and excluded from this frozen run.
- `schedule_sha256`: `bb322501f3654775c41187c532316ed4d5e49087e9dca8d95d5636d3fe7835aa`
- `prompt_sha256`: `763a93fe847ce884fcf7ee7cefce21df058668bbabd8deb63e2999794018160d`
- `skill_sha256`: `ad789c24d6db3d2af984da54e0862e99f571b6bb77900830ae6fcc74c8afe61f`
- `reference_sha256`: `921ea062af0eee96f7c5f3ea4b6c3a6daba5517727f7ff9466626c11b43c398a`
- `examples_sha256`: `a3ad1fb2b993942ca75996f616fbd268b32ad7fab630fa0eed4e463c43b335e5`
- `compiler_sha256`: `3c071ea4d0bce58d3b580f1c7c9dcd1fd7320b85a4dac5ce2bdd9712f5387a95`
- Note: Passing this 30-task corpus checks default `expected_stdout` after compilation; it does not establish performance on unseen tasks or replace hidden-input D2/DEV08 qualification.
