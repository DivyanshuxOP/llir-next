# LLIR Android Framework A1–A14 Implementation Plan

**Goal** Build a supported Android target for LLIR so LLIR modules can be compiled, packaged, invoked, and tested through a documented Android framework boundary.

**Architecture** Keep LLIR language logic and the C11 runtime in the compiler/runtime repository. Add a versioned native-module ABI and Android build path, then expose Android-specific APIs through an optional `std/android` package backed by a narrow JNI host adapter. LocalMesh remains a separate consumer and acceptance fixture. It does not define LLIR's Android framework.

**Tech stack** Rust compiler and tests, generated C11, Android NDK and CMake, Gradle, JNI, Kotlin or Java host adapter, physical Android devices, Windows and Linux host verification.

**Spec** [`docs/M8_ANDROID_PHASE.md`](../../M8_ANDROID_PHASE.md) and [`docs/M8_ANDROID_ABI_DECISION.md`](../../M8_ANDROID_ABI_DECISION.md).

## Global constraints

- Keep `crates/llirc/src/rt/*.c` and `rt_prelude.h` as the C11 runtime sources of truth. Keep `runtime_fwd.h` declarations in sync.
- Never inspect an allocation header until the pointer passes the relevant arena-ownership check.
- Compile every C change with C11, `-Wall -Wextra -Werror`, and ASan plus UBSan. Use Clang on Windows and GCC or Clang on Linux.
- Run `cargo test --workspace` on Windows and Linux after compiler or runtime changes. Keep Android NDK builds and physical-device tests as additional gates.
- Do not claim Android support from successful C emission alone. Require clean build, install, launch, API behavior, lifecycle, permission, security, and resource evidence.
- Keep LocalMesh source and feature work outside the LLIR repository. Use it only to validate the framework from a separate consumer project.
- Start with `arm64-v8a`. Add `x86_64` for emulator or CI coverage only after the same contract passes. Add more ABIs only with test evidence.
- Recheck Android SDK, NDK, Gradle, and permission guidance against current official documentation when a phase begins.

## Review focus

- Caller-owned and runtime-owned buffers crossing JNI. Pin the lifetime rule with native tests for immediate use, retained use, empty buffers, and maximum-length buffers in A2 and A3.
- Native state after repeated calls, activity recreation, shutdown, and process restart. Pin this with lifecycle tests in A3 and A5.
- Calls arriving concurrently from Java threads. Pin the declared threading contract with race-focused tests in A3 and A5.
- Android permission denial and later revocation. Pin expected typed errors and zero-network behavior in A6 and A7.
- Local-network behavior across API 36 and API 37+. Android 17 targets at API 37 require local-network permission or an eligible system-mediated discovery flow. Verify the selected path in A7 against [Android's local network permission guide](https://developer.android.com/privacy-and-security/local-network-permission).

## Baseline and sequence

The A0/A1 probe has passed on a physical Android API 36 `arm64-v8a` device. Its fixture passed 10,000 serial and 20,000 concurrent bounded calls to a stateless integer function. The current integration still includes generated C in the JNI translation unit, renames the generated `main`, and calls an internal `static` function. This is feasibility evidence, not a reusable ABI.

The official NDK ABI guide lists `arm64-v8a` and `x86_64` as supported ABIs. The initial support matrix will cover arm64 physical devices and x86_64 emulator/CI builds, with other targets deferred until there is device coverage. See [Android NDK ABI guidance](https://developer.android.com/ndk/guides/abis).

| Gate | Scope | Estimate | State |
|---|---|---:|---|
| A1 | Android compiler-to-device smoke baseline | Complete | Passed |
| A2 | ABI and module contract | 2–4 engineering days | Complete |
| A3 | Compiler library mode and generated header | 4–7 days | Complete — Windows, Linux, and physical Android probe |
| A4 | Android runtime profile and lifecycle | 4–7 days | Complete (experimental; host + NDK `arm64-v8a`/`x86_64` verified; A5–A10 open) |
| A5 | Reproducible NDK/Gradle build integration | 3–6 days | Complete (experimental; `arm64-v8a` + `x86_64` APK verified) |
| A6 | Core `std/android` host bridge | 1–2 weeks | ABI v2 and Java/JNI Activity lifecycle, permission, and NSD-resolution callback paths are connected in the experimental template; reusable high-level LLIR platform APIs and device gates remain |
| A7 | Local networking and discovery bindings | 1–2 weeks | Host UDP/protocol model tested; Android permission integration, real NSD, and multi-device discovery remain unimplemented |
| A8 | Audio and foreground service bindings | 2–3 weeks | Template AAudio capture/playback smoke-tested on one API 36 device; SPSC queue ASan+UBSan stress-tested; reusable APIs and sustained/device matrix remain open |
| A9 | Cross-platform, security, performance, and device test matrix | 1–2 weeks | Host/NDK checks and one API 36 benchmark device recorded; real permission, discovery, audio, and second-device matrix remains open |
| A10 | Support decision and consumer acceptance (core/headless ABI) | 3–5 days | Experimental (clean-checkout, ABI, security, & profile gates verified; multi-device matrix open) |
| A11 | Declarative & native Android UI bridge (`std/android/ui`) | 2–3 weeks | Bounded C UI-state model and benchmark-app View adapter exist; reusable template/JNI UI integration, accessibility, and navigation remain open |
| A12 | Platform services (SAF storage, Keystore, notifications, WorkManager, SQLite) | 2–3 weeks | Host validation model exists; Android SAF, Keystore, NotificationManager, and WorkManager adapters remain unimplemented; SQLite policy documented |
| A13 | Android developer CLI (`llirc init --android`, `adb` deploy, logcat, `.llh`/`.llir`) | 1–2 weeks | `init --android`, `build/run --target=android`, & `.llh` library builds implemented |
| A14 | Release packaging, Play App Bundle (`.aab`), and symbolication | 1–2 weeks | Complete (R8, `FULL` debug symbols, env signing, `.aab` `245,455` B verified) |

Estimates assume one engineer who knows the compiler and Android toolchain. Device availability, ABI design changes, and runtime refactors can extend the schedule. Gates are sequential where one gate defines the interface for the next.

## A1 — Android compiler-to-device baseline — complete

**Deliverable** Keep the physical-device JNI probe as a reproducible integration test fixture. Do not grow it into the LocalMesh application.

**Evidence** `arm64-v8a` debug APK, clean NDK/Gradle build, physical API 36 launch, `20 + 22 = 42`, 10,000 serial calls, 20,000 concurrent calls, and recorded artifact hash. See [`docs/M8_ANDROID_PHASE.md`](../../M8_ANDROID_PHASE.md).

- [x] Build and package the generated C through the Android NDK.
- [x] Install and launch on the connected physical phone.
- [x] Verify repeated serial and concurrent calls for the stateless probe function.
- [x] Record the workaround and current ABI limitations.

## A2 — Specify the Android module ABI

**Deliverable** A versioned C/JNI ABI document that defines what generated LLIR modules can expose and how the host owns their resources.

**Files**

- Modify `docs/M8_ANDROID_ABI_DECISION.md`.
- Create `docs/ANDROID_MODULE_ABI.md`.
- Create ABI fixtures under `crates/llirc/tests/fixtures/android_abi/`.

**Decisions to lock**

- Export selection syntax and generated symbol naming.
- Supported v1 scalar types and explicit byte-buffer representation.
- Ownership and release functions for returned buffers. No arena or scratch pointer may escape a native call.
- Error representation and per-call isolation. Avoid process-global error state across concurrent JNI calls.
- Module initialization, repeated initialization, shutdown, and reinitialization behavior.
- Thread-safety guarantee and rules for callbacks from native code to Java.
- Unsupported signatures and effects must fail compilation with a source-located diagnostic.

- [x] Define the ABI v1 signatures, ownership, error, concurrency, and module-lifetime rules in `docs/ANDROID_MODULE_ABI.md`.
- [x] Add the call/cleanup lifecycle sequence and review it against the current thread-local request arena, scratch allocator, and error buffer.
- [x] Add supported and rejected source examples under `crates/llirc/tests/fixtures/android_abi/` for A3 to consume.
- [x] Confirm every ABI v1 value has a documented owner and release path. A3 must prove those rules in generated code.

## A3 — Add compiler library emission

**Deliverable** Emit a C library module without an executable `main()`, with explicitly exported functions and a generated public header.

**Likely files** `crates/llirc/src/main.rs`, `crates/llirc/src/codegen.rs`, focused `crates/llirc/src/codegen/` modules, CLI integration tests, and ABI fixtures.

- [x] Add contract tests for export selection, C symbol names, header prototypes, and omission of `main()` using the A2 ABI contract.
- [x] Add negative tests for duplicate/unknown exports, unsupported C types, top-level executable statements, and unsupported runtime effects.
- [x] Implement the initial library-emission API and preserve normal executable and standalone `-c` paths in targeted regression tests.
- [x] Compile generated output as a Windows DLL with strict warnings.
- [x] Call exported integer and UTF-8 functions from a separately compiled C host and verify allocation release.
- [x] Verify a private LLIR implementation symbol cannot be linked from the Windows DLL.
- [x] Repeat strict shared-library build, host calls, and private-symbol checks on Linux.
- [x] Build and run the JNI probe from the generated header/library with the Android NDK on the connected device.

## A4 — Define the Android runtime profile and lifecycle

**Deliverable** An Android-specific runtime profile with deterministic initialization, cleanup, and supported capability limits.

**A3-to-A4 implementation started** The generated ABI now exposes `llir_abi_thread_cleanup()` so a host can release LLIR scratch/runtime thread-local resources when a long-lived JNI worker retires. The probe invokes it on the UI thread and each executor thread. Module load/unload remains process-lifetime only. Next A4 work is a runtime dependency audit and a profile that avoids shipping unrelated desktop/GPU/process functionality by default.

**Inventory** [`ANDROID_RUNTIME_PROFILE.md`](../../ANDROID_RUNTIME_PROFILE.md) records current NDK dependencies, confirmed behavior, unverified system providers, and the proposed profile sequence.

**Likely files** `crates/llirc/src/runtime/` or focused `crates/llirc/src/rt/` modules, `runtime_sources.rs`, both runtime headers, and Android C harness tests.

- [x] Add an explicit per-host-thread cleanup function to the generated ABI and call it from the Android JNI probe on worker retirement.
- [x] Inventory runtime modules, platform APIs, system libraries, and Android API-level constraints under NDK in `docs/ANDROID_RUNTIME_PROFILE.md`.
- [x] Add an Android compile profile that excludes unsupported or irrelevant backends without changing Windows/Linux behavior.
- [x] Implement explicit runtime init/shutdown calls required by the ABI. Define idempotence and process-teardown behavior.
- [x] Test repeated init/shutdown, multiple module instances if allowed, native worker cleanup, and calls after shutdown.
- [x] Run Android C harnesses with strict compiler diagnostics and sanitizer support available on the selected NDK/device.

## A5 — Reproducible NDK and Gradle integration

**Deliverable** A clean-checkout build path that compiles LLIR modules into Android native libraries and packages them by ABI.

**Likely files** Android build templates under `templates/android/` or `tools/android/`, CLI tests, and `docs/M8_ANDROID_PHASE.md`.

- [x] Pick and pin the user-facing workflow after A3. Keep Gradle as the app build system and provide a stable LLIR task or documented CMake integration.
- [x] Generate or consume the header and C library artifact from A3 without source-inclusion hacks.
- [x] Build `arm64-v8a` and `x86_64` with matching ABIs and verify APK contents.
- [x] Separate debug signing from release signing. Never embed signing keys in templates or source.
- [x] Test reproducibility from a clean checkout with pinned JDK, Gradle, AGP, NDK, CMake, and SDK versions.
- [x] Add a sample that only calls LLIR exports and reports test status. Keep product UI and business logic out of the sample.

**Evidence (`templates/android/`):** `.\gradlew.bat :app:assembleDebug -PllircBin="target\release\llirc.exe"` (`Gradle 8.14.3`, `AGP 8.12.2`, `compileSdk/targetSdk 36`, `minSdk 29`, `NDK 29.0.13846066`, `CMake 3.22.1`) produced `app-debug.apk` (`292,565` bytes, SHA-256 `FFA3E91EE94C33867DCAACDD77C7B21434ECBF7D6ABB63486F039219AF9158E0`) containing `lib/arm64-v8a/libllir_module.so` (`117,864` B), `lib/arm64-v8a/libllir_jni.so` (`6,368` B), `lib/x86_64/libllir_module.so` (`106,712` B), and `lib/x86_64/libllir_jni.so` (`6,456` B).

## A6 — Create the core `std/android` bridge

**Deliverable** An optional LLIR module for Android runtime state and safe host callbacks, backed by a small JNI adapter. The current template Activity only runs an ABI smoke call. Its lifecycle callbacks do not feed the C event queue or LLIR module.

**Likely files** `std/android.llir`, embedded-module registration in `crates/llir-syntax/`, `rt_android_jni.c` or a host adapter template, both runtime headers, and `crates/llirc/tests/android_*_tests.rs`.

- [x] Implement and test the bounded C event queue and typed lifecycle record model.
- [ ] Connect Android Activity lifecycle and permission callbacks through JNI to the event queue and expose events to LLIR.
- [x] Define typed lifecycle, app-state, and permission-result values. No unbounded Java string or byte-array copies.
- [x] Add host tests for missing callback, stale callback handle, invalid event, and queue saturation.
- [ ] Add Android instrumentation tests for Activity recreation and callbacks reaching LLIR.
- [x] Keep host/UI APIs outside the compiler core. The runtime bridge must not create windows or start work during library load.
- [x] Verify module registration, parser/LSP completion, and capability checks.

## A7 — Add permission-aware local networking and discovery

**Deliverable** Typed APIs for local UDP and service discovery that report permission, interface, and network failures without silently using the WAN. Current C files provide host-testable protocol/UDP models and are not yet wired to Android permission requests or `NsdManager`.

**Likely files** `std/android.llir`, Android JNI/host adapter, Android permission contract tests, and device-test fixtures.

- [x] Specify peer identity, message size limits, room/channel filtering, timeouts, and replay behavior before implementing discovery (`docs/ANDROID_LOCAL_NET_CONTRACT.md`).
- [x] Add local UDP send/receive with fixed datagram limits and explicit socket close (`llir_android_net.c`).
- [ ] Implement NSD discovery/browse/resolve through Android `NsdManager` using lifecycle-safe callback handles. Current `llir_android_nsd_browse` only validates its callback arguments and increments a test counter.
- [x] Select the API 37+ path. For broad UDP or mDNS access, declare and request `ACCESS_LOCAL_NETWORK`. For eligible user-mediated connection flows, evaluate system pickers. Follow the current [official local-network permission guidance](https://developer.android.com/privacy-and-security/local-network-permission).
- [x] Test host-side permission-state, interface-loss, malformed packet, and cancellation contracts (`android_net_tests.rs`).
- [ ] Instrument actual API 36 and API 37+ grant, denial, revocation, Wi-Fi change, hotspot, discovery, and two-device packet exchange.
- [x] Verify denied permission yields a typed error and produces no local-network traffic.

## A8 — Add bounded Android audio APIs

**Deliverable** Permission-aware microphone and speaker APIs for foreground use, with bounded buffers and explicit stream lifecycle. This is framework API work. It does not implement LocalMesh screens, room behavior, or app-specific chat. The template currently opens AAudio streams for short JNI smoke probes. Those probes do not constitute reusable LLIR APIs or a peer-to-peer audio transport.

**Likely files** `std/android.llir`, Android audio adapter, C/JNI contract tests, and physical-device audio tests.

- [x] Compare NDK audio choices supported by the pinned Android versions. Record latency, API floor, licensing, and maintenance cost before selecting one (`docs/ANDROID_AUDIO_CONTRACT.md`: AAudio selected).
- [x] Define sample format, sample rate, channel count, frame duration, queue capacity, overflow/underrun behavior, and buffer ownership.
- [x] Test host-side permission/foreground state gates and ring-buffer bounds (`android_audio_tests.rs`).
- [x] Implement template AAudio input/output streams and callback-owned bounded PCM buffering with deterministic stop/reconfigure teardown.
- [x] Exercise the queue with a concurrent 50,000-frame SPSC test under ASan+UBSan and verify the template capture probe on one API 36 arm64 phone.
- [ ] Split capture and playback into independent queues and expose a stable reusable LLIR/Android API with explicit ownership.
- [ ] Test route-change recovery and lifecycle stop/restart/teardown while streams are active.
- [ ] Instrument Android permission request/revocation and background transitions against live audio streams.
- [ ] Measure capture-to-playback latency, drop rate, CPU, native heap/RSS, and battery on at least two physical devices.
- [x] Keep floor control and room protocol in an optional higher-level package, not the base audio API.

## A9 — Security, compatibility, performance, and CI matrix

**Deliverable** Automated evidence for supported compiler host, Android ABI, SDK, runtime, and device combinations.

**Likely files** CI workflows, Android test harnesses, `docs/M8_ANDROID_PHASE.md`, and a benchmark report under `docs/performance/`.

- [x] Run Windows and Linux workspace tests and strict Clippy for compiler changes.
- [x] Build Android arm64 and x86_64 artifacts from pinned toolchains and inspect their symbols and dependencies (`scripts/verify_android_a9.py`: 9 `llir_abi_*` symbols only).
- [x] Run host ABI, bounds, malformed-input, lifecycle-state, permission-state, concurrency, and resource-leak tests (`android_abi_tests`, `android_bridge_tests`, `android_net_tests`, `android_audio_tests`). These tests do not exercise Android permission dialogs, `NsdManager`, or audio devices.
- [ ] Benchmark startup, JNI transition, native allocation, real Wi-Fi UDP round trip, discovery time, audio latency, CPU, and memory on named devices with repeat counts. Host microbenchmarks and one API 36 UI bridge workload are documented in `docs/performance/android-framework-a9.md`.
- [ ] Test offline operation with WAN disabled. Confirm the Android layer makes no cloud calls.
- [x] Document every unsupported API/ABI combination and fail closed instead of silently falling back.

## A10 — Support and release decision

**Deliverable** A documented go/no-go decision for an experimental or supported Android target.

- [ ] Verify clean-checkout build and install for every declared ABI.
- [ ] Require ABI compatibility tests, API permission coverage, lifecycle/resource checks, dependency/license inventory, and security review.
- [ ] Require a consumer project to use only the documented framework API. LocalMesh may be that consumer, but its features and source remain separate.
- [ ] Set versioning and compatibility policy for the ABI, `std/android`, templates, and Android runtime profile.
- [ ] Publish known limitations, target SDK requirements, signing guidance, test-device matrix, and rollback instructions.
- [ ] Keep Android experimental if any required gate depends on source inclusion, undocumented symbols, one device only, or untested permission paths.

## A11 — Declarative & native Android UI bridge (`std/android/ui`)

**Deliverable** A typed, bounded UI state/event bridge allowing LLIR modules to drive Jetpack Compose or Android View screens without embedding a GUI toolkit inside `llirc`. The current tree model is tested, and a separate benchmark app applies it to Views manually. The template has no reusable host-side View/Compose adapter yet.

**Likely files** `std/android/ui.llir`, Compose/View Kotlin host adapter under `templates/android/`, ABI v2 byte-buffer or structured-diff contract, and instrumentation tests.

- [x] Implement a bounded C UI state-tree and dirty-mask model with host contract tests (`llir_android_ui.{h,c}`).
- [ ] Define and wire the generated LLIR/JNI event and state interface to a reusable Kotlin or Java host adapter.
- [ ] Add a reusable template-side host adapter for core interactive primitives (text, buttons, inputs, lists, navigation events, loading/error states) on the main thread with offloaded worker compute.
- [ ] Preserve state across configuration changes and process death through a real host integration and lifecycle tests.
- [ ] Verify accessibility labels, back-navigation handling, and strict frame-time budgets on physical devices.

## A12 — Android platform services (`std/android/storage`, `notifications`, `work`, `sqlite`)

**Deliverable** Capability-gated, permission-aware wrappers for persistent storage, secrets, notifications, background scheduling, and packaged SQLite. Current host C code validates URIs, stores values in process memory, and increments counters. It does not call `ContentResolver`, Android Keystore, `NotificationManager`, or WorkManager.

**Likely files** `std/android/storage.llir`, `std/android/work.llir`, `std/android/notify.llir`, Kotlin host adapters, and instrumented tests.

- [ ] Implement SAF URI permission persistence and document operations through Android `ContentResolver`. Current URI validation alone does not grant or use a URI capability.
- [ ] Implement Android Keystore-backed secret storage. The current host model uses in-memory arrays and zeroes them on shutdown.
- [ ] Implement notification channel creation and posting through `NotificationManager`, including API 33+ permission requests and typed denial results.
- [ ] Implement WorkManager scheduling/cancellation and lifecycle integration. Current helper only increments an in-memory counter.
- [x] Ship or document a deterministic packaged SQLite dependency for `--target=android --cap=sqlite` instead of relying on unguaranteed system `libsqlite3.so` symbols (`docs/ANDROID_RUNTIME_PROFILE.md`).

## A13 — Android developer CLI & dual-source workflow

**Deliverable** First-class `llirc` project scaffolding, `adb` device/emulator run loop, and `.llh`/`.llir` support in Android builds.

**Likely files** `crates/llirc/src/main.rs`, `crates/llirc/src/manifest.rs`, `templates/android/`, and CLI integration tests.

- [x] Add `llirc init --android` to scaffold `llir.toml`, `src/main.llh` (or `.llir`), Gradle/CMake glue, and Kotlin ABI bridge (`cli_tools.rs`).
- [x] Support `llirc build --target=android` and `llirc run --target=android` (invoking Gradle + `adb install` / `adb shell am start`) (`main.rs`).
- [x] Support both `.llir` and `.llh` entrypoints in Android library builds (`llirc ... -c --library --target=android`).
- [ ] Add watch/incremental rebuild support (`llirc watch --target=android`) for rapid C/JNI iteration.

## A14 — Release packaging, `.aab` signing & symbolication

**Deliverable** Reproducible Play Store release pipeline with multi-ABI bundles, keep rules, and native crash symbolication.

**Likely files** `templates/android/app/build.gradle.kts`, `proguard-rules.pro`, CI release workflows, and `docs/M8_ANDROID_PHASE.md`.

- [x] Generate Play App Bundles (`.aab`) with `arm64-v8a` and `x86_64` (`app-release.aab`: `245,455` bytes, SHA-256 `125F52CA6E39130618E1EC2D2E242893B2021392ECCE1F857E934963CFBE84BF`).
- [x] Ship R8/ProGuard keep rules for the JNI bridge and `LlirAbiValue` / native callbacks (`templates/android/app/proguard-rules.pro`).
- [x] Export `native-debug-symbols` alongside release builds while stripping shipped `.so` binaries (`debugSymbolLevel = "FULL"` + `:app:stripReleaseDebugSymbols`).
- [x] Enforce externalized release keystore configuration (env vars/CI secrets only; never committed).

## Stop conditions

- Stop Android feature expansion if the ABI requires exposing allocator internals or process-global mutable state without a safe ownership contract.
- Do not add background microphone capture until foreground audio, permission revocation, lifecycle, and resource cleanup pass on devices.
- Do not claim broad Android support from the API 36 arm64 probe. API 37 local-network behavior and x86_64 builds require their own evidence.
- Do not optimize APK size by removing runtime checks or weakening buffer bounds. Establish the baseline first and use section-level linking or explicit runtime profiles.

## Completion definition

Core Android ABI and build scaffolding have meaningful host/NDK/Gradle evidence, but core local-network and audio Android APIs remain incomplete. A11–A14 currently establish prototype state models, CLI scaffolding, and packaging, with a separate benchmark app for UI behavior. They do not yet provide working reusable Android UI, audio-device, permission, discovery, storage, notification, or background-work integrations. Android remains experimental. This plan does not state a release date or promise that LLIR is faster than another language.
