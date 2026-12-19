# Android Framework A9 Verification & Benchmark Report (2026-12-16)

**Status:** Host/NDK ABI checks, the API 36 device benchmark app, and template-host OS API smoke tests pass. The generated LLIR module still does not expose reusable audio, NSD, permission, UI, or service bindings. API 37+ and multi-device tests remain open.
## Template OS API Smoke Test (2026-12-16)

Built and installed the debug APK from templates/android on the physical A001 / GalagaIND phone running API 36 arm64. The test exercised actual Android permission dialogs, then repeated probes with both permissions denied and with microphone granted while notifications were denied.

| Scenario | Observed result |
|---|---|
| Grant microphone and notifications | AAudioOut=0, AAudioCapFrames=9, MicPerm=true, NotifPerm=true, NotifPosted=true |
| Deny both permissions | Capture skipped as AAudioCapFrames=-99, NotifPosted=false, app stayed running |
| Grant microphone and deny notifications | AAudioCapFrames=10, NotifPerm=false, NotifPosted=false |
| Platform service probes | Keystore round-trip passed, invalid key rejected, NSD start/stop returned success, and LlirWorkService ran job 1001 |

The AAudio probe captures a short local frame window and then closes the stream. This does not verify sustained capture, callback teardown under lifecycle changes, audio routing, or audio delivery between devices. NSD currently discards service callbacks, so the test does not prove peer discovery or resolution. These results apply to the template host and do not promote Android from experimental status.

### Audio queue concurrency follow-up (2026-12-17)

The template audio queues now use separate atomic monotonic SPSC head/tail counters for capture and playback, with acquire/release publication for frame data. Permission, foreground, capture/playback state, route epoch, and per-direction overflow/underrun counters use C11 atomics. Stop/reconfigure closes active AAudio streams before clearing callback-owned PCM buffers, and start requests restart an existing stopped stream.

`android_audio_tests` passed on Windows and WSL. It checks both queue bounds and lifecycle gates, then transfers 50,000 ordered 640-byte frames concurrently through each direction on Linux under ASan+UBSan. The Android NDK built arm64-v8a and x86_64 variants with `-Wall -Wextra -Werror`. A fresh install on the API 36 arm64 phone returned `AAudioOut=0` and `AAudioCapFrames=16` during a one-second capture probe, with the app remaining alive and no AndroidRuntime exception in the inspected log. An earlier 300 ms launch returned zero frames, so the longer capture window is retained to avoid treating a too-short startup window as a device failure.

This remains a brief smoke test. It does not establish sustained-stream reliability, latency, route-change recovery, lifecycle race freedom on-device, or full-duplex peer transport. The C host API separates the queues, but the generated LLIR ABI does not yet expose native audio handles or frame buffers. Codec, jitter buffering, encryption, peer discovery, and network backpressure remain separate implementation work.

## Symbol Visibility Audit (`llvm-nm -D --defined-only`)

Inspected `templates/android/app/build/intermediates/cxx/Debug/*/obj/{arm64-v8a,x86_64}/libllir_module.so` built with NDK `29.0.13846066` (`-fvisibility=hidden`):
- **`arm64-v8a`:** `9` exported symbols, all `llir_abi_*` (`llir_abi_add`, `llir_abi_echo`, `llir_abi_error_release`, `llir_abi_init`, `llir_abi_lifecycle_step`, `llir_abi_shutdown`, `llir_abi_thread_cleanup`, `llir_abi_value_release`, `llir_abi_version`). Zero internal runtime symbols exposed.
- **`x86_64`:** Identical `9` `llir_abi_*` symbols.

## Host Microbenchmarks (`scripts/verify_android_a9.py`, Windows Clang `-O2 -std=c11`)

Caching `LLIR_REQ_MEMORY_LIMIT` once in `rt_core.c` (`llir_req_memory_limit()`) removed `getenv()` from every ABI call / request arena entry:

| Benchmark | Iterations | Before | After | Speedup |
|---|---:|---:|---:|---:|
| Scalar ABI (`llir_abi_add`) | `100,000` | `2,888.7 ns/call` | `15.2 ns/call` | `190.0×` |
| UTF-8 ABI + release (`llir_abi_echo`) | `20,000` | `3,133.8 ns/call` | `83.4 ns/call` | `37.6×` |
| Local UDP loopback round-trip (`llir_android_udp_send/recv`) | `1,000` | `12.27 µs/RTT` | `6.56 µs/RTT` | `1.87×` |
| Bounded audio ring (`llir_android_audio_push/pop_frame`, 640 B) | `100,000` | `30.7 ns/frame` | `16.2 ns/frame` | `1.90×` |

## Physical-Device Comparison Apps (API 36 `arm64-v8a`, `model:A001` / `GalagaIND`)

### App 1: Compute & String ABI (`benchmarks/android_compare/app1_compute`, `dev.llir.bench1`)

| Workload | LLIR | C11 (`-O2`) | Java / ART | Notes |
|---|---:|---:|---:|---|
| Collatz 10× (`1..30000`, `sum=849637`) | `8.24 ms` | `8.20 ms` | `477.03 ms` | LLIR matches C11; `57.9×` faster than Java |
| UTF-8 Echo (`20,000` ABI calls, `sink=320000`) | `1.79 ms` | `1.17 ms` | `3.34 ms` | Down from `2.79 ms` (`-35.8%`) via ABI string pool + stack marshal + SWAR UTF-8; `natHeapDelta=-1KB` |

### App 2: Android Framework (`benchmarks/android_compare/app2_framework`, `dev.llir.bench2`)

| Workload | LLIR path | Java / ART path |
|---|---:|---:|
| Host bridge + `lifecycle_step` (`10,000` cycles) | `0.52 ms` | `15.43–15.93 ms` |
| Local UDP loopback encode/send/receive/accept (`500` iterations) | `5.60–6.87 ms` | `94.65–108.11 ms` |
| Audio 640 B PCM ring push/pop (`10,000` iterations) | `0.35 ms` | `20.36–26.55 ms` |
| Native heap delta for the LLIR workload block (`Debug.getNativeHeapAllocatedSize`) | `164–200 KB` | Not measured |

These ranges are two fresh app launches on the same API 36 arm64 phone, with in-app warmup before measurement. They are fixture timings, not language speedups. The Java and LLIR paths differ in representation and allocation choices. For example, the Java audio path allocates and copies a new byte array per frame while the native path uses a fixed C ring buffer. Use them to locate bridge/runtime costs and design follow-up matched implementations, not to claim a general LLIR-vs-Java advantage.

### App 2 UI State-to-View Workload (`dev.llir.bench2`, one API 36 arm64 device)

The original Java comparison updated all 32 Views on every frame, while the LLIR path updated only dirty nodes. That result measured different update algorithms and is superseded. It should not be used as an LLIR-vs-Java speed claim or as display-frame jank evidence.

The revised test computes the same 32-node state each frame and compares three paths. Java full reapplies every value. Java dirty computes and applies only changed values. LLIR bridge dirty builds native state, obtains the changed-node mask and values through JNI, and applies those same changed Views. All paths use 200 frames, with only nodes 0 and 31 changing. The app alternates path order across five rounds. Two fresh app launches produced:

| Path | Median total per 200-frame round | Per-frame update p95 | Per-frame max |
|---|---:|---:|---:|
| Java full update | `1,666–1,723 ms` | `10.631–10.693 ms` | `14.299–17.656 ms` |
| Java-side dirty diff | `22.59–23.14 ms` | `0.132 ms` | `0.196–0.203 ms` |
| LLIR native-state + JNI dirty bridge | `18.41–19.24 ms` | `0.113–0.120 ms` | `0.209–0.262 ms` |

The LLIR bridge took about `20–23%` less time than the Java dirty-diff path in these two launches on this device and fixture. This is an exploratory bridge-workload result, not a language-wide comparison. A Java update batch over 16.6 ms occurred in `0–1` of 200 frames for the full path and none for the two dirty paths. The test measures synchronous work inside a UI-thread runnable. It does not use `Choreographer` or measure rendered frames, so these counts are not a display jank result.

`state_ok=1`, `contract=0`, and `clicks=1` passed in both launches. The reported native heap delta (`4.62–4.68 MiB`) covers the entire test sequence, including all three modes and Android View/text caches. It is not attributable to an individual path and should not be read as per-frame allocation.

The test's C UI state-tree is manually read by the benchmark app's JNI methods. The reusable template Activity does not yet connect LLIR state to Android Views or Compose. Real UI adapter, accessibility, back-navigation, and frame-presentation gates remain open.

## Reproduction

```powershell
python scripts/verify_android_a9.py
```

For App 1 and App 2 on a connected Android device (`$env:ANDROID_HOME = "$env:LOCALAPPDATA\Android\Sdk"`):

```powershell
.\gradlew.bat :app:assembleDebug "-PllircBin=D:\Projects\APP DEV\llir\target\release\llirc.exe" --no-daemon
adb install -r app\build\outputs\apk\debug\app-debug.apk
adb logcat -c
adb shell am start -n dev.llir.bench2/.MainActivity
adb logcat -d -s LLIR_BENCH
```
