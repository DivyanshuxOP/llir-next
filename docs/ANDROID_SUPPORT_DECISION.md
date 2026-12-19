# LLIR Android Support Decision (F8)

**Decision**: **Keep Android `experimental`** (do not promote to a supported production target yet).
**Date**: 2026-12-18

## Evidence Summary

### Verified Passing
- **ABI v2 (`F5`)**: `android_abi_tests` (10/10) passed on Windows and WSL Linux with ASan+UBSan, verifying `LLIR_MODULE_ABI_VERSION == 2U`, bounded `Bytes` (0-byte, embedded NUL, 4 MiB limit, null/over-limit rejection, idempotent release), opaque generation-checked `LlirAbiHandle` (create/resolve/close/stale/double-close/forged/type-mismatch), and `llir_abi_shutdown()` drain + re-init.
- **Host Contracts & Library Modules (`F6`, `F7`)**: `android_audio_tests` (1/1), `android_net_tests` (1/1), `android_bridge_tests` (3/3), and `android_framework_tests` (1/1) passed on Windows. `std/android.llir` and `std/android/audio.llir` compile cleanly under `--library --target=android --cap=none`.
- **Android NDK / Gradle Build**: `templates/android` `gradlew.bat assembleDebug --no-daemon` succeeded for both `arm64-v8a` and `x86_64`, compiling generated `llir_module.c`/`llir_module.h` separately from `jni_bridge.c` and Java adapters (`MainActivity.java`, `LlirAndroidPlatform.java`, `LlirWorkService.java`).
- **Single-Device Physical Run (`00196657G002996`, API 36 `arm64-v8a`)**: `app-debug.apk` installed and cold-launched (`1232 ms`); `logcat` recorded `AAudioOut=0 AAudioCapFrames=16 | MicPerm=true NotifPerm=true NotifPosted=true | Keystore=true (badRejected=true) | NSD=true | Job=true` (note: Gradle's `PATH` `llirc` emitted `ABI v1` in the cached APK).

### Remaining Gaps Blocking Promotion
- **No second physical device or API 37+ SDK**: Only one API 36 `arm64-v8a` device (`00196657G002996`) was available, so:
  - Multi-device LAN `NsdManager` discovery/resolve and UDP audio round-trips remain unverified on two physical devices.
  - API 37+ local-network permission behavior and live on-device instrumentation for Activity recreation, permission revocation mid-stream, SAF, Keystore, WorkManager, and frame-time budgets remain unverified on hardware.

## Go/No-Go Rule Application

Per `docs/superpowers/plans/2026-12-17-llir-engineering-fragments.md` (F8):
> Keep Android experimental if any critical path depends on one device, manual undocumented setup, source inclusion, untested permission transitions, or an unsafe ABI lifetime.

Because two-device hardware verification and API 37+ permission instrumentation are not yet complete, Android remains **experimental**.

## Promotion Criteria (Next Gate)

1. Run instrumented lifecycle/permission/SAF/Keystore/Notification/WorkManager/UI tests on at least two named physical Android devices (including API 36 and API 37+ when available).
2. Capture and record two-device UDP/NSD + AAudio latency, dropped frames, CPU, RSS, and battery measurements with repeats.
3. Verify offline WAN-disabled operation and separate consumer project usage without source-inclusion hacks.
