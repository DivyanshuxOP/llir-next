# Release input review

## Disposition

Hold SDL3 runtime changes pending the locking fix and qualification. The remaining changes need the relevant platform gates before release inclusion. This was a static review of the working tree, with no Cargo build or deployment.

## Findings

- **SDL3 concurrency blocker** — `llir_sdl_open` publishes the context in the active slot and unlocks before assigning `frame_histogram` (rt_ui_sdl3.c). A concurrent close with a usable handle could free the context before the write. Allocate before publishing while holding the lock. Exercise concurrent lifecycle operations and sanitizer checks where supported. Allocation failure currently silently disables profiling, so qualification must require a profile line with nonzero samples.
- **SDL3 evidence** — Frame intervals are capped at the last bucket, which reports -2 for overflow. Ensure endurance acceptance rejects negative percentiles and reports overflow explicitly. The dashboard duration uses wall-clock seconds, so clock adjustments can change run length. Prefer a monotonic deadline for qualification.
- **Android** — ScreenStateTest covers diff and restore behavior with plain Java. Activity integration, permission callbacks, recreation and native ABI still require an Android build/device gate. Gradle tracks the compiler command and explicit file paths; a bare executable name on PATH does not track executable changes. Pin an absolute compiler path for reproducible release builds.
- **Issue tracker** — Transactional initialization and regression cover migrated data, failure, rollback and restart. INSERT OR REPLACE is explicitly unsupported for issue writes. Requalify the exact binary after the migration change. Static CSS must ship with public/style.css in the working directory.
- **Tests and scripts** — The web E2E addition verifies CSS response and metrics. Ownership cache regression compares incremental and fresh findings across edits. Document conversion checks now include round-trip C parity. Run the corresponding gates on the release revision. TLS staging scripts are disposable loopback drills and do not establish production readiness.

## Exclusions

Exclude local binaries and scratch files under test/, extracted nginx-root/ and the nginx .deb, generated archives and caches. Review tools/desktop_qual/lifecycle.c and tools/gpu_friend sources as qualification tooling with their scripts before inclusion. Exclude personal export scripts scripts/discord_dm_export.py and scripts/discord_personal_export.py from the release unless separately reviewed and explicitly included. Private export contents were not inspected. Review raw performance evidence for machine identifiers and provenance before publishing. Documentation and evidence should be staged by explicit path after source review.
