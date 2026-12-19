# LLIR Runtime & Compiler Dependency Inventory

**Updated:** 2026-12-18 (Fragment F4)

## Compiler (`llir-syntax`, `llirc`)

- **Third-party Rust crates:** `0` (zero external crates in `Cargo.toml` / `Cargo.lock`).
- **Build-time native toolchain:** `clang` / `gcc` / `lld` / `llvm-ar` (C11 target compiler & linker).

## C11 Runtime Modules (`crates/llirc/src/rt/*.c`)

| Module(s) | Responsibility | OS / External Dependency | License | Targets | Linkage & Fallback | Binary Impact |
|---|---|---|---|---|---|---|
| `rt_core.c`, `rt_threads.c`, `rt_base64.c`, `rt_fs.c`, `rt_json.c`, `rt_regex_csv.c` | Arenas, strings/collections, threads, Base64, sandboxed FS, JSON, regex/CSV | libc / POSIX / Win32 (`kernel32`) | OS / system | Windows, Linux, Android (core/threads/base64/json/fs) | Static system/OS linkage; no external libraries | Minimal (`~10–70 KB` stripped ELF/PE) |
| `rt_ffi.c` | Dynamic C FFI (`--cap=ffi`) | `dlopen`/`dlsym` (`libdl`) or `LoadLibraryA` | OS / system | Windows, Linux, Android (with `--cap=ffi`) | Dynamic (`dlopen` / Win32); gated by `--cap=ffi` | Included only when enabled |
| `rt_net_sql.c` | Sockets, HTTP/1.1 server, IOCP/epoll, TLS server (`ServeTLS`) | Winsock2 (`ws2_32`), POSIX sockets, OpenSSL (`libssl` / `libcrypto`) | Apache-2.0 (OpenSSL 3.x) | Windows, Linux, Android (`--cap=net`) | Plain HTTP uses OS sockets; TLS dynamically loads `libssl`/`libcrypto` (`dlopen`), failing closed if absent | Zero static TLS bloat |
| `rt_http_client.c` | HTTP/HTTPS client (`Http`) | WinHTTP (`winhttp.dll`) on Windows; `libcurl` (`dlopen`) + `curl.exe` fallback on POSIX | MIT/curl (`libcurl`), OS (`winhttp`) | Windows, Linux, Android (`--cap=net`) | Dynamic `winhttp` / `libcurl`; guarded subprocess fallback on POSIX | Zero static curl bloat |
| `rt_process.c` | Process execution (`Sh`, `Exec`), `Env`, Win32 msg/window | POSIX `fork`/`execvp`, Win32 `CreateProcessA`/`user32` | OS / system | Windows, Linux (excluded from Android profile) | OS APIs; gated by `--cap=sh` | Excluded from Android |
| `rt_sqlite.c` | SQLite queries/exec (`--cap=sqlite`) | `sqlite3` (`sqlite3.dll` / `libsqlite3.so.0`) | Public Domain | Windows, Linux, Android (`--cap=sqlite`) | Dynamic load (`LoadLibraryA` / `dlopen`), failing closed if absent | Zero static SQLite bloat |
| `rt_ws.c` | WebSocket client & TLS | OS sockets + OpenSSL (`libssl`/`libcrypto`) | Apache-2.0 (OpenSSL 3.x) | Windows, Linux, Android (`--cap=net`) | Dynamic `libssl`/`libcrypto` | Zero static TLS bloat |
| `rt_gpu.c` | Matrix multiply & OpenCL dispatch (`--cap=gpu`) | OpenCL ICD (`OpenCL.dll` / `libOpenCL.so`) | Apache-2.0 (Khronos ICD) | Windows, Linux (excluded from Android) | Dynamic `OpenCL` load with deterministic CPU AVX/scalar fallback | Excluded from Android |
| `rt_ui.c`, `rt_ui_sdl3.c` | Win32 native GUI (`--gui`) & SDL3 2D/GPU adapter | Win32 `user32`/`gdi32`, optional `SDL3` (`SDL3.dll` / `libSDL3.so`) | zlib (`SDL3`), OS | Windows, Linux (excluded from Android) | Dynamic `SDL3` load (ignoring CWD DLLs); headless/console fallback | Excluded from Android |
| `templates/android/` (`llir_android_*.c`) | Android NDK host bridge, UDP/NSD, AAudio, UI tree, platform services | Android NDK `libaaudio`, `liblog`, Android SDK | Apache-2.0 (AOSP) | Android (API 29+ / 36 tested, experimental) | Linked into `libllir_jni.so`; host stubs compile on Windows/Linux for contract tests | Android APK only |

## Module Split Verification (F4)

- Extracted `rt_http_client.c` (`624` lines) and `rt_process.c` (`220` lines) from `rt_net_sql.c` (`4,656` → `3,816` lines), declared `llir_monotonic_ms` in `rt_prelude.h`, and updated `runtime_sources.rs` + `runtime_stdlib.h` preserving standalone C concatenation and cached per-module object builds.
- Target evaluation policy: keep zero external Rust crates and dynamic OS loading unless a measured F2/F3 alternative (e.g., `yyjson`, `libuv`, or custom allocator) proves a repeatable net win under the F1/F3 gates.
