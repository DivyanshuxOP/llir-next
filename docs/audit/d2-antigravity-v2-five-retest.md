# D2 retest of five source-synced skill failures

All five previously failing attempts passed with the latest LLIR skill fixes. The retest used five fresh Antigravity sessions with the same Gemini model, frozen task prompts, compiler and isolated grader. Each generated program compiled, exited with status 0 and matched expected stdout. The model got one attempt per case and no repairs.

| Attempt | Original failure | Retest | Expected and actual stdout |
| --- | --- | --- | --- |
| `conc_channel_send_recv__llh__t2` | Reserved identifier `recv` | Pass | `1:1` |
| `conc_channel_send_recv__llh__t3` | Reserved identifier `recv` | Pass | `1:1` |
| `conc_channel_send_recv__llir__t3` | Reserved identifier `recv` | Pass | `1:1` |
| `data_map_lookup__llir__t3` | Used `Map` as a literal | Pass | `val` |
| `data_vec_sum__llh__t1` | Used `Vec` as a literal | Pass | `3` |

LLIR passed 2/2 and LLH passed 3/3. There were zero compile, runtime or provider failures in this retest. The [frozen 180-attempt result](d2-antigravity-v2-skill-full.md) remains 175/180. This targeted follow-up tests previously failed cases and does not provide a new full-corpus score.

## Reproduction details

- Model `gemini-4-hydrogen-low`, Antigravity CLI 1.6.5. The original run used CLI 1.6.4, so the documentation was not the only change between runs.
- Full source schedule SHA-256 `bb322501f3654775c41187c532316ed4d5e49087e9dca8d95d5636d3fe7835aa`; only the five IDs above were selected.
- Linux release compiler SHA-256 `3c071ea4d0bce58d3b580f1c7c9dcd1fd7320b85a4dac5ce2bdd9712f5387a95`.
- Prompt set SHA-256 `bcaa04e0e5e17935dd97ddadc2d8fecb2e00319c48d084552e4f45e731195476`, computed from sorted-key JSON serialization of the five prompts in schedule order. Each prompt included the updated skill, examples and any explicitly referenced standard-library module section.
- Quota before the first calls was 92% weekly and 69% five-hour. Quota after the last attempt was 92% weekly and 68% five-hour.
