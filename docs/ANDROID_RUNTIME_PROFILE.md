# LLIR Android Runtime Profile

**Status:** A4 compiler runtime profile and ABI lifecycle functions are implemented and tested. The Android template Activity is not connected to lifecycle callbacks or the A6–A12 platform models. Android remains experimental.
**Scope:** Compiler/runtime integration for Android apps. This document does not define the separate LocalMesh app.

## Evidence collected

The A3 probe compiled the current standalone runtime on Android NDK 29.0.13846066 for `arm64-v8a`, API 29. A separate JNI translation unit used the generated ABI header. The resulting APK installed and passed on a physical API 36 arm64 device. This proves the current runtime source set can compile and load in that configuration. It does not mean every LLIR runtime feature is supported in Android apps.

The current emitted runtime includes all entries from `RUNTIME_MODULES` in `crates/llirc/src/codegen/runtime_sources.rs`, regardless of the module's actual feature use. The Android probe links `dl`, `m`, and `log`. Existing runtime headers include pthread, POSIX sockets, dynamic loading, filesystem, and Linux platform headers. The `__linux__` preprocessor branch selects Linux `epoll` and `openat2` code on Android as well as desktop Linux.

## Runtime dependency inventory

| Runtime area | Current Android evidence | A4 decision needed |
|---|---|---|
| Core allocation, UTF-8, JSON, and thread-local state | Compiled and exercised through the A3 JNI probe | Keep in the minimal profile. Define bounded per-call and per-thread cleanup |
| Threads and synchronization | NDK pthread build succeeded. Probe made concurrent calls from four Java executor threads | Keep pthread support. Require host-side cleanup when a calling thread retires |
| FFI and dynamic loading | Runtime compiles against NDK `dl`; no Android FFI call was tested | Exclude by default or require explicit capability and app-owned library path |
| Filesystem | POSIX APIs compile. Android app sandbox applies. Linux `openat2` branch has a runtime fallback for unavailable syscall | Keep only rooted file operations in the safe profile. Test device API/kernel fallback behavior |
| Sockets and event loop | POSIX socket and `epoll` sources compile. No network operation was exercised on device | Add explicit Android permission/foreground-service integration at later gates |
| TLS and HTTP client | Host desktop implementations use dynamically loaded providers. Android provider availability and ABI compatibility are unverified | Do not claim HTTPS support until an app-bundled provider strategy is tested |
| SQLite | Desktop runtime dynamically loads platform SQLite names. Android SQLite library availability is not a public NDK guarantee | Decide on a packaged SQLite dependency or omit SQLite from the initial profile |
| Shell/process execution | Runtime source contains process operations, but A3's module effect allowlist rejects them | Exclude from Android module profile |
| GPU | OpenCL/Vulkan are loaded dynamically. No Android device GPU path tested | Exclude by default and add only after device-specific backend tests |
| Desktop UI and SDL3 | Desktop UI backends are included in the source registry but unused by the probe | Exclude from Android profile. A4 should avoid compiling or linking these units |
| Regex/CSV and websocket helpers | Sources compile in the current all-runtime probe. Android behavior and size impact are unmeasured | Retain only when required, then test Android NDK/device behavior |

## ABI lifecycle contract implemented

This contract applies to generated module calls and host-thread cleanup. It does not mean the template Activity forwards Android lifecycle or permission callbacks into LLIR.

- Each ABI function owns a request arena for the duration of the synchronous call and copies returned strings/errors into caller-owned ABI allocations before leaving it.
- `llir_abi_init(void)` and `llir_abi_shutdown(void)` manage module lifecycle state atomically (`0=uninitialized`, `1=ready`, `2=shut_down`). `llir_abi_init()` is idempotent and allows re-initialization after `llir_abi_shutdown()`. `llir_abi_shutdown()` is idempotent, releases the calling thread's scratch/error state, and causes subsequent ABI calls to return `LLIR_ABI_RUNTIME` until `llir_abi_init()` is called again.
- `llir_abi_thread_cleanup()` releases the calling thread's retained scratch allocation and runtime thread-local resources. Hosts call it on a thread that is retiring, outside an active ABI call. Repeated calls do not invalidate caller-owned `LlirAbiValue` / `LlirAbiError` buffers.
- Calls are supported concurrently across host threads, but nested ABI calls on the same thread are unsupported because the current scratch arena is thread-local and singular.
- Module `dlclose` unload is unsupported in ABI v1. Load the module once and keep it loaded until process termination.

## Implemented profile & measured size reduction

- **`--target=android`** (`TargetProfile::Android`) defaults capabilities to minimal (`Capabilities::none()`) when `--cap=...` is omitted, forces `LLIR_NO_GPU=1`, `LLIR_NO_SH=1`, `LLIR_NO_UI=1`, and `LLIR_ANDROID_PROFILE=1`, and restricts `select_runtime_modules()` to `core`, `threads`, `base64`, and `json` by default.
- Opt-in capabilities (`--cap=fs`, `--cap=net`, `--cap=sqlite`, `--cap=ffi`) include only the matching runtime units (`fs`, `net_sql`+`ws`, `sqlite`, `ffi`). `gpu`, `regex_csv`, `ui`, and `ui_sdl3` remain excluded.
- **Measured on a scalar + UTF-8 ABI module (`mod.llir`) with `target/release/llirc.exe` and NDK `29.0.13846066` (`-std=c11 -O2 -Wall -Wextra -Werror -Wno-unused-function -shared -fPIC`):**
  - Emitted C: `564,511` bytes (`--target=host`) → `200,149` bytes (`--target=android`), **-64.5%**.
  - `arm64-v8a` `.so`: `265,328` bytes (`--target=host`) → `119,288` bytes (`--target=android`), **-55.0%**.
  - `x86_64` `.so`: `115,952` bytes (`--target=android`).

## Exit checks

- [x] Runtime closure and generated symbols are deterministic for the same source and target.
- [x] Android profile C builds with `-std=c11 -Wall -Wextra -Werror -Wno-unused-function` on `arm64-v8a` and `x86_64` (NDK 29.0.13846066).
- [x] `llir_abi_init()`, `llir_abi_shutdown()`, and `llir_abi_thread_cleanup()` preserve returned ABI-owned buffers, block post-shutdown calls, and pass 16-thread retirement cleanup tests.
- [x] No unsupported desktop, shell, GPU, or UI implementation is compiled in the minimal Android profile.
- [x] Build and run a generated `--target=android` module through Gradle/CMake on the connected API 36 arm64 device (A5 smoke/benchmark apps).
- [ ] Connect and test Android Activity lifecycle callbacks through the generated module/JNI host.
