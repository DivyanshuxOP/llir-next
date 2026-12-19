# M8 Android ABI Boundary Decision

**Status:** A2 design decision implemented as an experimental A3 Windows prototype. Linux and Android verification remain open. It is not a stable or released LLIR ABI promise.  
**Date:** 2026-12-15

## Decision

Android code needs a small, explicit JNI boundary between the Kotlin/Java host and LLIR-generated native logic. The current probe verifies that a primitive LLIR function can be called from JNI, but its integration relies on implementation details of generated C.

## Observed implementation

The generated `m8_generated.c` currently:

- Emits user functions such as `m8_add` with internal `static` linkage.
- Emits its own C `main()` and process-level cleanup sequence.
- Includes the complete standalone runtime for `-c` output.

The probe's `jni_bridge.c` includes the generated C directly, temporarily renames `main`, and calls the internal function in the same translation unit. This works for the smoke test, as confirmed on a physical Android API 36 arm64 device and after a clean rebuild. It couples the JNI bridge to generated names and layout, so it must not be advertised as a supported module interface.

## First boundary selected for implementation

Use a versioned `LlirAbiValue` argument/result envelope for `Int`, `Flt`, `Str`, and `Void`. Represent LLIR `Str` as a bounded UTF-8 byte slice, copy inputs into call-local storage, and copy outputs into ABI-owned storage released through the generated library's release function. Export selection uses `(Export name)` declarations, and wrappers use the generated symbol `llir_abi_name`. The full contract and rejected types are specified in [`ANDROID_MODULE_ABI.md`](ANDROID_MODULE_ABI.md).

## Rejected for the first slice

- Treating generated internal C names or `LlirVal` as a stable public ABI.
- Exporting every LLIR function by default. That creates symbol, ownership, and compatibility obligations before the language has module ABI rules.
- Shipping the full standalone runtime without measuring APK size, initialization, and unused-runtime retention.

## Acceptance tests before relying on the boundary

- Clean NDK build and APK install on a physical arm64 Android device.
- Repeated JNI calls, boundary-value tests, invalid-input behavior, and a concurrency test matching the chosen threading contract.
- JNI local/global reference checks and native memory/leak diagnostics where supported.
- APK size and native-library symbol inspection.
- Activity recreation and process restart tests proving initialization is deterministic.
- No Android permission, microphone, networking, or discovery behavior hidden inside the LLIR entry function.

## Consequence

The probe passed 10,000 serial and 20,000 concurrent bounded calls to a stateless integer wrapper on a physical API 36 arm64 device. This verifies only that specific call path. It does not test the selected ABI envelope, output ownership, runtime cleanup, unsupported-effect diagnostics, or symbol visibility. A2's ABI design is now recorded. A3–A10 remain open, and Android remains experimental. LocalMesh stays a separate consumer and keeps Android presentation in its host layer.
