# LLIR (Low-Level Intermediate Representation) v0.4

An ultra-compact, type-checked, memory-safe systems language built for LLMs and lean servers.  
Compiles S-expression programs directly to tiny native binaries (**~10–48 KB** Linux ELF / **~56 KB** Windows PE) with zero runtime bloat.

## Highlights
- **Tiny Server Footprint:** Concurrent HTTP/1.1 (`Serve`) & native HTTPS TLS (`ServeTLS`) backed by a 16-thread worker pool (256-slot queue), HTTP/1.1 `Connection: keep-alive` (up to 64 requests/conn with pipelining buffer), per-request heap arena (zero cross-request heap growth), `{param}` routing, isolated per-route scopes, and graceful `SIGINT`/`SIGTERM` drain.
- **Security & Sandboxing:**
  - **Capability Flags (`--cap`):** Restrict untrusted scripts at compile time (`--cap=net,sqlite,gpu,sh,fs` or `none`).
  - **SSRF Guard (`LLIR_BLOCK_PRIVATE_NET=1`):** Blocks loopback, RFC 1918, link-local (`169.254/16`), CGNAT, and private IPv6 ranges with DNS-pinning and redirect disabling.
  - **Origin & Security Logging:** `LLIR_ALLOWED_ORIGIN=<origin>` enforces strict `Origin` matching on server requests; `LLIR_SECURITY_LOG=1` emits `[llir-sec:...]` audit logs to `stderr`.
  - **Hardened URL & WebSockets:** Strict URL validation, CSPRNG `Sec-WebSocket-Key` + SHA-1 `Sec-WebSocket-Accept` verification, and concurrent-close-safe WS handles.
  - **Platform Backends:** Uses WinHTTP/Schannel on Windows and `libcurl`/`OpenSSL` system CA store on Linux (`gcc`/`clang` with `-ffunction-sections -fdata-sections -Wl,--gc-sections` + cached precompiled runtime).
- **In-Process Integrations (No Subprocess Bloat):**
  - **SQLite (`?`-bound):** `dlopen("libsqlite3.so.0")` on Linux, `winsqlite3.dll` on Windows.
  - **HTTP/HTTPS Client:** `dlopen("libcurl.so.4")` on Linux, `winhttp.dll` on Windows (`curl` fallback).
  - **WebSockets (`ws://` / `wss://`):** RFC 6455 client via OpenSSL (`dlopen("libssl.so.3")`).
  - **GPU Compute (`OpenCL 1.2` + CPU fallback):** Vector ops, dot product, matrix multiply, and custom OpenCL kernels (`OpenCL.dll` / `libOpenCL.so.1`) with automatic C11 CPU fallback.
  - **Native Desktop & Terminal UI:** Real Win32 native controls (`--gui`) on Windows; interactive `dlopen` ncurses TUI on Linux.
- **Batteries Included:** JSON (`JDec`/`JEnc`/`JPath`), CSV (`CSVDec`/`CSVEnc`), ReDoS-guarded Regex (`RxMatch`/`RxFind`/`RxRep`), SHA-256 / HMAC-SHA256, multi-file `(Import ...)`, `(For ...)`, `(Break)`/`(Continue)`, `--watch` hot-reload, and `line:col` compiler diagnostics.

## Quick Start

### Install from Source
Requires Rust (`cargo`) + `gcc` (Linux) or `clang` (Windows).

**Linux / macOS:**
```bash
./install.sh
```

**Windows (PowerShell):**
```powershell
powershell -ExecutionPolicy Bypass -File .\install.ps1
```

### Usage
```bash
llirc run examples/gpu_compute.llir         # Fast compile & run
llirc watch examples/sqlite_dashboard.llir   # Auto-recompile & restart on edit
llirc examples/personal_api_v2.llir -o api   # Release native binary (~47 KB ELF)
llirc examples/desktop_notes.llir --gui      # Zero-console native Win32 GUI
llirc examples/cron_job.llir -c -o cron.c    # Emit standalone C11 source
llirc examples/api.llir --cap=net,sqlite     # Sandbox untrusted script capabilities
```

## Example: Concurrent HTTPS / SQLite API
```llir
(Set db "notes.db")
(SQLExec db "CREATE TABLE IF NOT EXISTS notes(id INTEGER PRIMARY KEY, body TEXT)")

(Serve "127.0.0.1" 8089
    (Route "GET" "/health"
        (Resp 200 "application/json" (JEnc (M "ok" 1 "time" (TFmt (Epoch) "%H:%M:%S" "IST")))))
    (Route "POST" "/notes"
        (Set b (JDec (ReqBody)))
        (SQLExec db "INSERT INTO notes(body) VALUES(?)" (JGet b "body"))
        (Resp 201 "application/json" (JEnc (M "id" (SQLId))))))
```

## Running Tests
```bash
cargo test --workspace
```
Includes parser tests, codegen/e2e tests, 38 security audit tests (keep-alive, Origin allowlist, arena isolation, SSRF, CSPRNG WS, `--cap` sandboxing, ASan/UBSan + fuzz-corpus checks), concurrent `Serve`/TLS/WebSocket/Regex/CSV tests, and OpenCL GPU + CPU fallback verification. See `fuzz/README.md` for standalone `libFuzzer` harnesses.
