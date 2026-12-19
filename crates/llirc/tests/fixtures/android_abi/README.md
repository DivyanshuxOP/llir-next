# Android ABI contract fixtures

These fixtures record the source forms expected by the A2 ABI design and are now consumed by A3 compiler contract tests. `valid_scalar.llir` and `valid_utf8.llir` cover supported ABI values. `rejected_dynamic.llir` uses a runtime-owned dynamic value that ABI v1 must reject. `rejected_top_level_state.llir` declares mutable module state, which ABI v1 must reject.

The tests also cover a separate host translation unit, DLL linking, unsupported runtime effects, duplicate and unknown exports, and explicit ownership release.
