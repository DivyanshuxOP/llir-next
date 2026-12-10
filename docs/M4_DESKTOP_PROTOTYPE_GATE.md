# M4 Desktop Prototype Gate: Native OS Widgets vs. SDL3 + GPU

**Status:** Active M4 prototype gate  
**Created:** 2026-12-10  
**Roadmap link:** [LLIR Product Roadmap](LLIR_PRODUCT_ROADMAP.md)

## Purpose

Before committing LLIR M4 to a desktop UI backend, evaluate two candidates on the same bounded workload:

1. **Candidate A — Native OS Widgets (`rt_ui.c`)**:
   - Uses LLIR's existing `--gui` opcodes (`Win`, `UILabel`, `UIInput`, `UIText`, `UIButton`, `UICheck`, `UIList`, `UIGet`, `UISet`, `UIAdd`, `UIClear`, `UIEnable`).
   - Windows implementation: Win32 `HWND` controls (`user32.dll`, `gdi32.dll`).
   - Linux implementation: currently a non-rendering stub (`llir_ui_run` is a no-op).
2. **Candidate B — SDL3 + GPU/2D Renderer (`std/ffi.llir` / thin C ABI adapter)**:
   - Dynamically loads `SDL3.dll` (Windows) or `libSDL3.so.0` (Linux) via `FFIOpen`/`FFISym`.
   - Cross-platform windowing, input, and GPU-accelerated rendering (`SDL_Init`, `SDL_CreateWindow`, `SDL_CreateRenderer` / `SDL_GPUDevice`).

## Evaluation Criteria

| Metric | Candidate A (Native OS Widgets) | Candidate B (SDL3 + GPU) |
|---|---|---|
| **Executable size** | Measured (`llirc --gui` output bytes) | Measured (`llirc --cap=ffi` output bytes + `SDL3` shared library) |
| **Compile time** | Measured (`--timings=json`) | Measured (`--timings=json`) |
| **Startup latency** | Measured to window creation | Measured to `SDL_Init` + `SDL_CreateWindow` + `SDL_CreateRenderer` |
| **Peak RSS** | Measured on host | Measured on host |
| **Frame time / animation** | OS-managed (~60 Hz native repaint, no custom shaders) | Explicit render loop (targets 120 FPS with GPU acceleration) |
| **Cross-platform parity** | Windows only (Linux currently stubbed) | Unified Windows + Linux API |
| **LLIR ergonomics** | Concise declarative opcodes (`Win`, `UIButton`, ...) | Requires `std/ui` / `std/sdl3` wrapper over FFI or dedicated opcodes |

## Reproducible Fixtures

- Candidate A fixture: [`benchmarks/desktop_m4/candidate_a_native.llir`](../benchmarks/desktop_m4/candidate_a_native.llir)
- Candidate B fixture: [`benchmarks/desktop_m4/candidate_b_sdl3.llir`](../benchmarks/desktop_m4/candidate_b_sdl3.llir)
- Gate smoke tests: [`crates/llirc/tests/m4_desktop_gate_tests.rs`](../crates/llirc/tests/m4_desktop_gate_tests.rs)
- Measurement script: [`scripts/benchmark_m4_desktop.py`](../scripts/benchmark_m4_desktop.py)

## Preliminary Decision Rule

- Keep **Candidate A (`rt_ui.c`)** working for zero-dependency tiny Win32 utility apps (`--gui`).
- Advance **Candidate B (SDL3 + GPU)** as the primary M4 cross-platform desktop & custom-UI backend only if host measurements confirm acceptable startup/RSS/frame-time overhead and clean `std/ui` ergonomics on both Windows and Linux.

## Measured Baseline (2026-12-10, Windows 11 x86_64)

Measured via `scripts/benchmark_m4_desktop.py` (`clang` + `lld`, warm runtime cache):

- **Candidate A (`candidate_a_native.llir --gui`)**:
  - Output binary: `58,368` bytes (zero external DLLs; Windows-only native controls, Linux stubbed).
  - Compile wall time: `204.51` ms (`total_ns`: `136,100,400`, compiler peak RSS: `5,812,224` bytes).
- **Candidate B (`candidate_b_sdl3.llir --cap=ffi` with host `SDL3.dll`, `LLIR_SDL3_HIDDEN=1`, `LLIR_SDL3_BENCH=1`)**:
  - Output binary: `68,096` bytes + external `SDL3.dll` (`3,062,424` bytes).
  - Compile wall time: `155.37` ms (`total_ns`: `146,302,500`, compiler peak RSS: `5,836,800` bytes).
  - Renderer backend: `direct3d11` (`SDL_GetRendererName`).
  - 120-frame moving-rectangle render loop (frame-only): `56.01` ms total, `0.467` ms avg frame time (`2,142.6` FPS, un-vsynced hidden window); `232.42` ms total process wall time; `51,863,552` bytes (~49.5 MiB) peak RSS.

## M4.1 Implementation Summary

- Added `SdlOpen`, `SdlPollQuit`, `SdlClear`, `SdlRect`, `SdlPresent`, `SdlClose` (`--cap=ffi`, unused-`Result` check on `SdlOpen`), `std/ui_sdl3.llir`, and `crates/llirc/src/rt/rt_ui_sdl3.c`:
  - Generational 64-slot handle table (`g_llir_sdl_slots`) protected by mutex (prevents stale-handle / double-close use-after-free).
  - Hardened Windows DLL loading (`LOAD_LIBRARY_SEARCH_APPLICATION_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32` for bare `SDL3.dll`, `LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32` for explicit paths).
  - Handles both `SDL_EVENT_QUIT` (`0x100`) and `SDL_EVENT_WINDOW_CLOSE_REQUESTED` (`0x210`) using a `max_align_t`-aligned event buffer.
  - Refcounted `SDL_Init` / `SDL_Quit` so closing one window does not tear down active sibling windows.
## M4.2 Implementation Summary

- Added `SdlText` (`SDL_RenderDebugText`), `SdlSetVsync` (`SDL_SetRenderVSync`), `SdlMouseX`, `SdlMouseY`, `SdlMouseDown` (`SDL_GetMouseState`), and `SdlKeyDown` (`SDL_GetKeyboardState`) to `std/ui_sdl3.llir`, `rt_ui_sdl3.c`, `ast.rs`, `parser.rs`, `codegen.rs`, and `lsp.rs`.
- Windows M4.2 120-frame benchmark (`candidate_b_sdl3.llir` with moving rect + `SdlText` + `SdlSetVsync 0` + `SdlKeyDown`):
  - Renderer: `direct3d11`, `loop_ms`: `159.77` ms, `avg_frame_ms`: `1.331` ms (`751.1` FPS, un-vsynced hidden window), `peak_rss_bytes`: `76,247,040` bytes (~72.7 MiB), binary: `69,120` bytes (+ `3,062,424` bytes `SDL3.dll`).
- Next M4.3 step: build a declarative widget/layout layer (`std/ui.llir`) over the SDL3 primitives (buttons, labels, reactive state, and hit-testing).

## M4.3 Implementation Summary

- Added [`std/ui.llir`](../std/ui.llir) with immediate-mode declarative widgets (`ui_hit`, `ui_panel`, `ui_label`, `ui_button`, `ui_checkbox`, `ui_progress`) built directly over `std/ui_sdl3.llir` and registered in `parser.rs` and `lsp.rs`.
- Verified `std/ui.llir` hit-testing, widget compilation, and standalone C11 `-Wall -Wextra -Werror -fsanitize=address,undefined` execution in `m4_desktop_gate_tests.rs` on Windows and WSL.
