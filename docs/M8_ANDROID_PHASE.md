# M8+ Platform Expansion — Android Initiative

**Initiated:** 2026-12-15  
**Status:** The experimental ABI/build path has host and NDK checks for `arm64-v8a` and `x86_64`, plus one API 36 arm64 ABI smoke test. The templates/android host now exercises live AAudio, runtime permission prompts, AndroidKeyStore-backed storage, NSD discovery start/stop, notifications, and JobScheduler. These remain template/JNI smoke integrations, not a supported Android API exposed through generated LLIR modules. Peer discovery, audio transport, Android UI bindings, lifecycle recovery, and API 37+ remain open. See the [current A1–A14 plan](superpowers/plans/2026-12-15-llir-android-framework-a1-a10.md) and [A9 verification report](performance/android-framework-a9.md).  
**Relationship to M7:** M7 remains gated on its full security, resource, performance, and agent-authoring evidence. This M8+ feasibility work does not mark M7 complete or released.

## Objective

Create a reproducible path for LLIR-generated native logic to run inside an Android app, then evaluate whether that path is worth productizing. Android support requires more than emitting a shared library. It includes Android-specific ABI builds, Gradle packaging, a Java/Kotlin boundary, app lifecycle, permission behavior, device tests, signing, and maintenance.

The first project using the path is the separate LocalMesh offline Wi-Fi PTT prototype in `D:\Projects\oracle_ports\localmesh_walkie_talkie`. That prototype is an external experiment and is not part of the LLIR repository.

## A0 — NDK/JNI vertical-slice probe

### Prototype result

The probe in `D:\Projects\oracle_ports\localmesh_walkie_talkie\android_m8_probe` defines a typed LLIR function, emits a library C module plus public ABI header, compiles the module and JNI bridge as separate translation units through Android NDK CMake, and packages the native library into a debug APK.

| Check | Result |
|---|---|
| LLIR source | `src/m8_core.llir`, `(Fn m8_add ((a Int) (b Int)) -> Int ...)` |
| Compiler | Workspace release compiler, `llirc --library` |
| NDK | 29.0.13846066 |
| Native target | `arm64-v8a`, API 29 minimum |
| C checks | C11, `-Wall -Wextra -Werror`, excluding intentional generated-runtime unused functions/variables |
| Shared library | Generated ABI wrapper called through a separate JNI translation unit |
| Android app | Gradle 8.14.3 + Android Gradle Plugin 8.12.2; compile SDK 36, target SDK 35, min SDK 29 |
| Debug APK | `android_m8_probe/app/build/outputs/apk/debug/app-debug.apk`, 306,876 bytes; SHA-256 `4C0A31F583744ADA8C8206BB95F8C64DCE6BFEFB7B7E44C6F651D88F67431E4F` |
| Package inspection | APK contains `classes.dex` and `lib/arm64-v8a/libllir_m8_probe.so`; manifest reports package `org.localmesh.probe` |
| Device execution | Passed on a physical `A001` (`Galaga`) device, Android API 36, `arm64-v8a`; installed and launched integration-test package `org.localmesh.probe`, which completed 10,000 serial and 20,000 concurrent bounded JNI calls. This APK is a framework test fixture, not the LocalMesh app |

The Android Gradle Plugin compatibility table requires Gradle 8.13 for AGP 8.12, and the 8.12 release notes cap its supported compile SDK at API 36. This probe uses Gradle 8.14.3 and compile SDK 36. Re-check the compatibility table when versions change. [AGP compatibility](https://developer.android.com/build/releases/about-agp), [AGP 8.12 release notes](https://developer.android.com/build/releases/agp-8-12-0-release-notes)

### Current limitations

- The library ABI remains experimental. Windows and Linux shared-library contracts pass, and the generated ABI has one arm64 physical-device smoke test. The template build creates arm64 and x86_64 APK libraries, but x86_64 device execution is not verified.
- The standalone runtime source set is still included. The Android runtime profile work must reduce and measure that closure before support claims.
- templates/android also runs host-side smoke probes for AAudio, permissions, AndroidKeyStore, NSD, notifications, and JobScheduler. These probes are called from the Java/JNI host and are not exposed as generated LLIR module APIs. The NSD listener currently discards discovery callbacks. AAudio capture/playback is verified as a short local device-I/O probe, not as peer-to-peer push-to-talk audio. The C adapter now separates capture and playback into independent SPSC queues with explicit copied-frame read/write calls. Generated LLIR code still lacks direct native audio-buffer bindings.
- `benchmarks/android_compare/app2_framework` runs a separate test harness. Its loopback UDP and PCM ring tests do not establish Wi-Fi peer discovery or audio-device capture/playback. Its UI results measure synchronous View-update work, not display-frame jank.
- The app targets API 36. API 37 `ACCESS_LOCAL_NETWORK` grant, denial, and revocation behavior remains unverified on an API 37 device.

## Next execution gates

### A1 — Install and invoke JNI on a device — passed

1. Install the debug APK on an API 35+ arm64 device or AVD. **Passed** on the connected physical Android API 36 arm64 device.
2. Launch the app and verify that it displays `20 + 22 = 42` from the LLIR function. **Passed**, along with 10,000 serial and 20,000 concurrent bounded calls checked against Java-computed results. Concurrency evidence applies only to this stateless integer wrapper.
3. Capture Logcat and confirm no native load/link errors. **Passed.** Launch completed, and no native load/link error was found in the inspected log output.
4. Repeat after clean build from project sources. **Passed.** `gradlew.bat --no-daemon clean assembleDebug` succeeded after the repeated-call test was added. The rebuilt APK was reinstalled and launched on the same device with the expected result. APK SHA-256 is recorded above.

**Exit:** visible JNI result on one real device/emulator, with build logs and APK hash recorded. Passed on the physical device and repeated after a clean source build.

### A2 — Specify the ABI boundary — complete

1. Specify exported LLIR function naming, C ABI types, string/buffer ownership, errors, global state, and thread safety.
2. Decide whether the compiler gains a library mode, C ABI annotations, generated headers, or another mechanism.
3. Avoid exposing internal runtime symbols or relying on generated-source inclusion as the final mechanism.
4. Add native-library tests for export lists, ownership, repeated calls, thread use, and unload behavior.

**Exit:** versioned C ABI contract, explicit ownership and thread rules, supported/rejected value fixtures. Passed. See [`ANDROID_MODULE_ABI.md`](ANDROID_MODULE_ABI.md).

### A3 — Compiler library emission and generated header — complete

`--library --header` emits no process `main()`, validates explicit exports, generates a versioned ABI, and restricts module effects. Windows and Linux tests build shared libraries and call exported integer/UTF-8 functions from separate host translation units. The connected arm64 phone built and ran the generated-header JNI probe, including 10,000 serial and 20,000 concurrent integer calls. A3 is complete as an experimental prototype, not as a release guarantee.

### A4 — Android runtime profile and lifecycle — prototype complete, profile reduction open

The compiler exposes `llir_abi_thread_cleanup()` and the ABI probe calls it when host threads retire. [`ANDROID_RUNTIME_PROFILE.md`](ANDROID_RUNTIME_PROFILE.md) records the dependency inventory. A minimal runtime source closure and size comparison are still open.

### A5 — Reproducible NDK and Gradle integration

1. Pin and document JDK, Gradle, AGP, NDK, CMake, compile/min/target SDK, and ABI matrix.
2. Build arm64-v8a first, then x86_64 for emulator test coverage. Add other ABIs only with CI/device evidence.
3. Add Gradle packaging, debug/release variants, reproducible artifacts, signing separation, license inventory, and CI.
4. Define explicit wrappers for lifecycle, permissions, audio, and networking. Map denied or unsupported operations to typed errors.
5. Plan Android API 37 `ACCESS_LOCAL_NETWORK` handling and test grant, denial, and revocation before networking is called supported.

**Exit:** clean checkout builds, installs, launches, and tests an APK for every declared ABI and SDK range.

### A6–A9 — Android host/platform APIs and device validation

Host-side C models and contract tests exist. The template now has partial platform integration and one-device API 36 smoke evidence, while reusable LLIR bindings and end-to-end behavior remain open:

1. Add an optional `std/android` module with typed wrappers for lifecycle callbacks, permission state/request results, and local-network availability.
2. Add bounded audio input/output APIs with explicit buffer ownership, foreground-only operation, and permission checks.
3. Add local UDP and NSD discovery wrappers, including API-level and permission differences.
4. Keep app-specific presentation and orchestration in a separate Android host sample. LocalMesh should consume the LLIR platform layer, not define it.
5. Test API success, denial, revocation, lifecycle recreation, malformed packets, buffer bounds, and resource cleanup on physical devices.

**Exit:** reusable Android bindings connected through the generated module/JNI boundary, contract tests, and device evidence. LocalMesh is a downstream consumer test, and its feature/demo gate is tracked in its separate project. Do not treat the prototype as certified safety or emergency equipment.

### A10 — Support decision

Review maintenance cost, integration ergonomics, package size, performance, security, and developer experience. Keep Android experimental until release builds, device CI, lifecycle behavior, permissions, and ABI coverage are repeatable. This phase does not promise Android/iOS parity or a general cross-platform UI framework.

## Current status and next action

A0–A5 ABI/build checks pass on Windows and Linux/WSL. The generated public ABI has been exercised on one physical API 36 arm64 phone for 10,000 serial and 20,000 concurrent bounded integer calls. On 2026-12-16, the template APK also passed interactive permission allow/deny checks, AAudio output and capture probes, Android notification behavior, AndroidKeyStore smoke checks, NSD start/stop, and a JobScheduler execution on that phone. The capture probe produced 9–10 frames in its 300 ms window when microphone permission was granted. The original ABI probe APK SHA-256 is 4C0A31F583744ADA8C8206BB95F8C64DCE6BFEFB7B7E44C6F651D88F67431E4F. These results validate the template host only. A4 runtime reduction, lifecycle/recreation behavior, reusable LLIR bindings, peer resolution/exchange, multi-device audio, A11 UI host integration, and API 37 local-network permission behavior remain open. Android remains experimental. No LocalMesh audio, discovery, or PTT feature was implemented here.

## Definition of M8 Android support

Android moves from experiment to supported target only when LLIR has a documented library boundary, supported version/ABI matrix, automated build and device tests, permission-aware platform modules, deterministic diagnostics, release packaging/signing instructions, dependency/license inventory, security review, and a maintained sample that installs and runs from a clean checkout.

