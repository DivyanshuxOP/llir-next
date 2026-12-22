# DESK08 packaged desktop qualification

## Windows automated rehearsal

The [raw report](DESK08_WINDOWS_2026-12-20.json) records three 180-frame
hidden-window runs per renderer. The test compiled the SDL3 dashboard, built
an unsigned desktop archive, verified it, installed it in a temporary
directory, ran the installed executable, and uninstalled it.

| Renderer | Median reported average frame time | Result |
|---|---:|---|
| Direct3D11 | 9.116 ms | Pass |
| SDL software | 8.726 ms | Pass |

The missing-library run returned `SDL3_UNAVAILABLE: failed to load SDL3
shared library` with exit code zero, as the example currently specifies.
The SDL handle close-order and stale-handle regression test also passed.
The JSON records the SDL library hash and peak working set per run.

## Endurance and follow-up

The [Windows endurance run](DESK08_ENDURANCE_WINDOWS_2026-12-20.json) ran
approximately 30 minutes on Direct3D11 with a hidden window. Across 186,441
frame intervals the histogram p95 and p99 upper bounds were 11.4 ms and
13.3 ms, within the 16.7 ms and 33.3 ms targets. Peak sampled RSS was
65.43 MiB. The last versus first stable 30-second median RSS rose 4.05 MiB
and the handle median fell by 10. This run retained only endpoint changes,
so it cannot establish whether RSS grew continuously. The harness now
records per-minute medians for future runs. Other build and test work ran
on the host during part of the session.

The [Windows visible smoke](DESK08_SMOKE_2026-12-20.json) and the
[Windows](DESK08_LIFECYCLE_WINDOWS_2026-12-20.json) and
[Linux](DESK08_LIFECYCLE_LINUX_2026-12-20.json) lifecycle checks exercised
resize, synthetic text and close events, stale-handle rejection and reopening.
Raise, minimize and restore requests succeeded. Window-manager focus
decisions were not independently verified.

The [Linux package rehearsal](DESK08_LINUX_2026-12-20.json) ran under WSL
with OpenGL and software rendering. SDL 3.2.10 was built from the
[official source tag](https://github.com/libsdl-org/SDL/tree/release-3.2.10).
The WSL display later became unavailable. A separate
[60-second dummy-video run](DESK08_PACING_LINUX_DUMMY_2026-12-20.json)
recorded software frame pacing of 16.4 ms p95 and 16.6 ms p99 upper bounds.
Dummy video does not establish physical Linux display performance.

The headless notes recovery checks passed on
[Windows](DESK08_RECOVERY_2026-12-20.json) and
[Linux](DESK08_RECOVERY_LINUX_2026-12-20.json). Killing a separate process
with an uncommitted SQLite transaction left committed notes intact, and
the LLIR app restarted successfully.

## Scope and remaining acceptance

The live SDL example is the dashboard. The desktop notes reference app
currently verifies data and layout headlessly. Synthetic events cover
selected input paths. Human verification of typing, buttons, accessibility,
focus and visual appearance remains open. Run a visible session on the
reference Linux desktop, collect memory trends over repeated in-process
cycles, and record the approved Windows SDL distribution source, driver
versions and operator acceptance. DESK08 remains in Proposed until those
acceptance gaps are resolved.

## Repeat

Run from the repository root with a trusted SDL3 library for the host.

```sh
python scripts/qualify_desktop.py --sdl PATH_TO_SDL3_LIBRARY --report REPORT.json
python scripts/desktop_endurance.py --sdl PATH_TO_SDL3_LIBRARY --seconds 1800 --report ENDURANCE.json
python scripts/qualify_desktop_lifecycle.py --sdl PATH_TO_SDL3_LIBRARY --report LIFECYCLE.json
python scripts/qualify_desktop_recovery.py --report RECOVERY.json
```

The script uses the release compiler by default. Pass `--llirc` to select
another compiler. Linux requires the appropriate shared library and display
session or a configured SDL video driver.
The endurance script requires psutil on Windows and briefly opens a visible
window by default. Use `--visible-seconds 0` to skip the visible smoke.
