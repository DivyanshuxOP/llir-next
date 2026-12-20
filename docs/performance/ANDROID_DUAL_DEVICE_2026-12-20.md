# Android Dual-Device Physical Verification (`AND08`, `2026-12-20`)

## 1. Verified Physical Devices

| Serial | Manufacturer / Model | Android / API | ABI | Security Patch | Status |
|---|---|---|---|---|---|
| `00196657G002996` | **Nothing `A001`** (`GalagaIND`) | Android 16 (**API 36**) | `arm64-v8a` | `2026-11-01` | **PASS** |
| `6DPVZLYPVS7PU4QW` | **realme `RMX5110`** (`RMX5110IN`) | Android 16 (**API 36**) | `arm64-v8a` | `2026-08-01` | **PASS** |

## 2. Native `arm64-v8a` Smoke Binary
- Toolchain: Android NDK `29.0.13846066` (`aarch64-linux-android24-clang.cmd -O2 -std=c11 -fPIE -pie`)
- Binary size: **`151,208` B (`147.7 KiB`)** (`--cap=fs`)
- Modules exercised on-device: `Split`/`Words`/`Join` (`PERF06`), `JDec`, `std/ui/layout.llir`, `std/ui/state.llir`, `std/web/middleware.llir`, and `FSumInts` overflow guard (`E53`).
- Results:
  - Nothing `A001`: `rc=0`, `4:alpha|beta|gamma|delta:3:42|4:1:1:v0|1:0|1:60:0`
  - realme `RMX5110`: `rc=0`, `4:alpha|beta|gamma|delta:3:42|4:1:1:v0|1:0|1:60:0`
- Cleaned up `/data/local/tmp/llir_*` on both devices after execution.

## 3. NDK ABI Symbol Audits (`scripts/verify_android_a9.py`)
- **`arm64-v8a`**: OK (`9 llir_abi_* symbols`)
- **`x86_64`**: OK (`9 llir_abi_* symbols`)
- Known script issue found: host bench in `scripts/verify_android_a9.py` references undeclared `llir_android_audio_push_frame` / `pop_frame` and triggers `-Wunused-function` on `llir_audio_playback_render`.

## 4. Supported Subset Decision (`AND08`)
- **Verified**: Native `arm64-v8a` CLI/runtime execution on **Android 16 (API 36)** across two manufacturers (Nothing + realme).
- **Still `experimental` / unverified**:
  - **API 37+** permission & storage checks (`AND03`) — neither device runs API 37+.
  - **Two-device offline Wi-Fi discovery** (`AND04`) — neither phone had an active `wlan0` IPv4 during this run.
  - **Two-way push-to-talk audio** (`AND05`), lifecycle rotation/kill stress (`AND02`), reusable screen state (`AND06`), and full APK field demo (`AND07`).
