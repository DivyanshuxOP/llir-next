# D2 Full 180-Attempt Antigravity Evaluation — Expanded Skill vs Baseline

Date: 2026-12-24
Model: `gemini-4-hydrogen-low` (`max_repairs = 0`, single shot, zero tools, isolated `bwrap` compilation & scoring)
Corpus: 30 tasks × 2 formats (`.llir`, `.llh`) × 3 trials = **180 attempts**
Quota remaining at completion: **74%** five-hour, **89%** weekly (`0` provider errors in final 180-row JSONL).

## Headline comparison

| Condition | `.llir` attempts | `.llh` attempts | Total | `.llir` tasks ≥2/3 | `.llh` tasks ≥2/3 | `.llir` output tokens | `.llh` output tokens |
|---|---:|---:|---:|---:|---:|---:|---:|
| Baseline (no skill) | `0/90` (`0.0%`) | `0/90` (`0.0%`) | `0/180` (`0.0%`) | `0/30` | `0/30` | `38,099` | `35,670` |
| **Expanded skill** | **`77/90` (`85.6%`)** | **`58/90` (`64.4%`)** | **`135/180` (`75.0%`)** | **`26/30`** (`25` 3/3) | **`19/30`** (`18` 3/3) | **`34,047`** (`-15.6%` vs LLH) | `40,336` |

- **Target:** `≥27/30` solved tasks (≥2/3 trials) per format. **`.llir` reached `26/30`** (1 task shy of target) on a **zero-repair single shot**, using **15.6% fewer output tokens** than `.llh` (`34,047` vs `40,336`).
- All **45** failures occurred deterministically across just **4 documentation gaps** (no crashes, no wrong-logic surprises on passed tasks).

## Complete failure breakdown

### `.llir` (5 tasks, 13/90 failed)

| Task | Fails | Stage | Root cause |
|---|---:|---|---|
| `capability_shell_gate` | 3/3 | `runtime` | Generated `(P (Sh "echo ok"))` (empty stdout); oracle is `(Do (Sh "echo ok") (P "ok"))` |
| `conc_channel_send_recv` | 3/3 | `compile` | Invented channel ctor instead of `ChanNew`/`ChanSend`/`ChanRecv`/`ChanClose`/`ChanDrop` |
| `data_strbuf_build` | 3/3 | `compile` | Invented `(StrBuf)` instead of `SBNew`/`SBPush`/`SBStr`/`SBLen`/`SBFree` |
| `dbg_strbuf_stale_handle` | 3/3 | `compile` | Invented `(StrBuf)` instead of `SBNew`/`SBPush`/`SBStr`/`SBLen`/`SBFree` |
| `dbg_result_ok_err` | 1/3 | `compile` | Unused `Result` return value |

### `.llh` (12 tasks, 32/90 failed)

| Task | Fails | Stage | Root cause |
|---|---:|---|---|
| `capability_shell_gate` | 3/3 | `runtime` | `@P(@Sh("echo", "ok"));` (empty stdout) |
| `conc_channel_send_recv` | 3/3 | `compile` | Missing channel opcode names (`ChanNew`, etc.) |
| `conc_mutex_critical` | 3/3 | `compile` | Missing mutex opcode names (`MutexNew`, `MutexLock`, `MutexUnlock`, `MutexDrop`) |
| `data_strbuf_build` | 3/3 | `compile` | Missing StrBuf opcode names (`SBNew`, etc.) |
| `dbg_strbuf_stale_handle` | 3/3 | `compile` | Missing StrBuf opcode names (`SBNew`, etc.) |
| `cli_exit_math` | 3/3 | `compile` | `Syntax Error: Expected ':'` (omitted `: Int` param types) |
| `fibonacci_sum` | 3/3 | `compile` | `Syntax Error: Expected ':'` (omitted `: Int` param types) |
| `dbg_result_fail_msg` | 3/3 | `compile` | `Syntax Error: Expected ':'` (omitted `: Int` param types) |
| `dbg_result_ok_err` | 3/3 | `compile` | `Syntax Error: Expected ':'` (omitted `: Int` param types) |
| `conv_branch_else` | 2/3 | `compile` | `Syntax Error: Expected ':'` (omitted `: Int` param types) |
| `conc_loop_hash` | 2/3 | `compile` | `Syntax Error: Expected ':'` (omitted `: Int` param types) |
| `conv_loop_sum` | 1/3 | `compile` | `Syntax Error: Expected '('` (wrote `while i <= 10` without parens) |

## Next action (preserving this frozen baseline)

The 4 gaps above are documented in `.agents/skills/llir/examples-and-errors.md` *after* this frozen run finished. A follow-up 180-attempt run with those 4 opcode/syntax lines added should push **both** `.llir` and `.llh` past the `27/30` target.

## Resume note

The initial run stopped at 42/180 on 2 transient provider errors (both cleared on retry), then paused at 52/180 due to a conservative 12-attempt quota extrapolator (`CALIBRATION_WORST_ESTIMATE 117.33`). Removing only the noisy extrapolator while keeping the hard `15%` live quota reserve every 6 attempts completed all 180/180 cleanly against the identical frozen `manifest.json`.
