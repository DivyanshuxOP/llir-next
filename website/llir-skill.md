---
name: llir
description: Use when generating, compiling, or running ultra-compact native systems code in LLIR (Low-Level Intermediate Representation) without Python or Electron bloat
---

# LLIR 1.0 (Low-Level Intermediate Representation)

LLIR is a compact, statically type-checked systems language and native compiler for Windows and Linux. It emits C11 and uses explicit runtime ownership and arena rules. Because generated programs include a C runtime, LLIR does not provide a language-wide memory-safety guarantee. Binary size and performance depend on the selected runtime features, C toolchain, target, and workload.

## Execution Modes

1. **Fast Compile / Check / Instant Script Run / Watch:**
   ```bash
   llirc run <script.llir>
   llirc check <source.llir|source.llh>   # Type-check & validate without emitting a binary
   llirc fmt <source.llir>               # Canonical S-expression formatter
   llirc watch <app.llir>                # Auto-recompile + restart on edit
   llirc <source.llir|source.llh> --fast -o <binary>
   ```
2. **Dual-Source Conversion (`.llir` ↔ `.llh`):**
   ```bash
   llirc convert app.llir --to human -o app.llh
   llirc convert app.llh --to compact -o app.llir [--force]
   ```
   `.llir` is the compact agent format; `.llh` is the readable brace-syntax (`fn`, `let`, `if`/`else`, `while`, `for`, `[...]`, `{k: v}`, `@Op(...)`) that compiles directly via `llirc app.llh`.
3. **Release Native Binary (`~10 KB` Linux ELF / `~50 KB` Win PE):**
   ```bash
   llirc <source.llir> -o <binary>
   ```
3. **Zero-Console Native Desktop GUI App (`--gui`):**
   ```bash
   llirc <gui_app.llir> --gui -o <app.exe>
   ```
4. **Emit Standalone POSIX/Win32 C:**
   ```bash
   llirc <source.llir> -c -o <output.c>
   ```

5. **Android Library / App Workflow (Experimental, `--target=android`):**
   ```bash
   llirc init --android [<dir>] [--llh] [--force]
   llirc <module.llir|module.llh> -c --library --target=android --header mod.h -o mod.c
   llirc build --target=android        # Requires Android SDK/NDK; runs Gradle :app:assembleDebug
   llirc run --target=android          # Build + adb install/launch (requires connected device/emulator)
   ```
   The NDK/Gradle template (`templates/android/`) builds an experimental ABI smoke app. ABI v2 provides bounded `Bytes`, generation-checked handles, lifecycle admission/drain, and explicit handle borrow/release. The template connects Activity lifecycle and permission callbacks, NSD resolution, and dirty-mask UI updates through Java/JNI, with selected audio, network, storage, notification, and job-service bridge paths. These pieces do not amount to a supported Android framework. Two-device discovery/audio, API 37+ behavior, lifecycle recovery, broader device coverage, and reusable high-level LLIR APIs remain open. Keep Android experimental until those device and release gates pass. See `docs/ANDROID_SUPPORT_DECISION.md` and `docs/ANDROID_MODULE_ABI_V2.md`.

## Grammar & Safety Rules

1. **Prefix S-Expressions:** All statements and expressions are `(...)`. Supports integers (`42`), floats (`3.14`), strings (`"hi\n"`), and symbols.
2. **Strict Identifiers:** User names match `[A-Za-z][A-Za-z0-9_]*` (no C keywords, no leading `_` or `llir_`).
3. **Inferred Types & Zero Leaks:** Static types (`Int`, `Flt`, `Str`, `Arr`, `Vec`/`DynVec`, `Map`/`DynMap`, `Dyn`) with automatic multi-pass `Fn` inference and arena/scratch cleanup (`llir_scratch_reset()` inside loops & HTTP requests).

### Process execution and agent-controlled services

- `Sh` and `Exec` spawn child processes when compiled with `--cap=sh`. This capability is not an operating-system sandbox and does not make an application safe to run with broad privileges.
- Never pass user text, model-generated tool arguments, or network data as an executable path or process argument. Use fixed executable paths, fixed argument vectors, strict allowlists, finite timeouts, bounded output, and the least-privileged OS account.
- For chat-operated service administration, authenticate the owner in application code, keep administrative commands in private messages, restrict actions to a small allowlist, and require explicit expiring confirmation for state-changing actions. Keep generic arbitrary-shell tools disabled.
- Add tests for unauthorized callers, public-channel requests, forged model tool calls, malformed arguments, expired or wrong confirmations, and attempts to escape the allowlist. Use test mode or fake executables so tests never alter live services.

## Complete Opcode Reference

### HTTP Server & Routing (`Serve`, `Route`) & Client (`Http`)
| Opcode | Description | Example |
| :--- | :--- | :--- |
| `(Serve [ip] port handlers...)` | Concurrent HTTP/1.1 worker-pool server + graceful `SIGTERM` + isolated `Route` scopes | `(Serve "127.0.0.1" 8089 (Route "GET" "/health" ...))` |
| `(ServeTLS [ip] port cert key handlers...)` | Concurrent HTTPS TLS server via `libssl` (`dlopen`) | `(ServeTLS 8443 "cert.pem" "key.pem" (Route ...))` |
| `(Route <method> <pat> <body>...)` | Match method (`"*"` wildcard) & `{param}` segments | `(Route "POST" "/notes/{id}" ...)` |
| `(Param <name>)` | Extracted `{param}` value (`Str`) | `(Param "id")` |
| `(ReqMethod)`, `(ReqPath)`, `(ReqBody)` | Request metadata (`Str`), works inside `Fn` | `(ReqBody)` |
| `(ReqQuery <name>)`, `(ReqHeader <name>)` | Decoded query arg & case-insensitive header (`Str`) | `(ReqHeader "x-api-key")` |
| `(Resp [sock] <status> <ctype> <body>)` | Send HTTP response & close | `(Resp 200 "application/json" "{\"ok\":1}")` |
| `(RespHdr <name> <val>)`, `(RespFile <status> <ctype> <path>)` | Set bounded response header / stream binary file response | `(RespHdr "Cache-Control" "no-store")` |
| `(Http <method> <url> [body [headers]])` | Non-shell HTTPS request (`Map` or `Str` headers) | `(Http "POST" url json hdrs)` |
| `(HttpStatus)` | HTTP status code of last `(Http ...)` (`Int`) | `(HttpStatus)` |

### Discord Standard Library (`std/discord.llir`)

Import the embedded Discord REST v10 and Gateway helpers explicitly and compile with `--cap=net`:

```llir
(Import "std/discord.llir")
(Import "std/env.llir")

(Set token (Env "DISCORD_TOKEN" ""))
(If (== (Len token) 0) (Do (P "Set DISCORD_TOKEN first\n") (Ret 1)))
(Set client (Call discord_client token))
(Set result (Try (Call discord_send_message client "CHANNEL_ID" "Hello from LLIR")))
```

The module is embedded by `llir-syntax`; importing it does not download a package. It requires the `net` capability for live network operations. Keep bot tokens in environment variables or a secret manager—never in source, examples, logs, or committed config. Consume every Discord `Result` with `Try` or explicit result handling.

Implemented REST and Gateway helper surface, covered by contract and mock E2E tests in `crates/llirc/tests/discord_tests.rs`:

- **REST and messages:** client/base URL setup, auth headers, bounded 429 retry, current-user/channel/guild/member lookups, send/reply/edit/delete messages, list messages, reactions, pins, typing, and threads.
- **Embeds and webhooks:** composable embed fields/footer/author/image/thumbnail and webhook sends.
- **Application commands and interactions:** command option builders and global/guild sync, interaction parsing, reply/defer/follow-up, and chat-input/button/select/modal predicates.
- **Components:** button/select/text-input/action-row builders, component updates, modal responses, and bounded component waiting.
- **Gateway and prefix helpers:** connect/identify/resume/heartbeat/poll/close, event/opcode/sequence extraction, selected READY/message fields, prefix parsing, and bounded in-memory cooldown maps.

This is a stdlib client/helper layer, not a managed bot framework. Applications still own permission checks, command registration policy, event dispatch, heartbeat scheduling, reconnect/backoff policy, durable cooldowns, and handling Discord permission/rate-limit failures. `discord_gateway_poll` performs one bounded poll; it does not run a background Gateway supervisor. See `examples/discord_bot.llir` for a small token-from-environment example and `crates/llirc/tests/discord_tests.rs` for mock REST/Gateway contract coverage. Do not claim production deployment readiness solely from these offline tests.

### JSON & Polymorphic Collections (`JDec`, `JEnc`, `V`, `M`, `Each`)
| Opcode | Description | Example |
| :--- | :--- | :--- |
| `(JDec <json>)` | Decode JSON into `Dyn` (`Map`/`Vec`/primitive) | `(Set d (JDec (ReqBody)))` |
| `(JEnc <val>)` | Encode `Map`/`Vec`/`Dyn` as JSON `Str` | `(JEnc (M "ok" 1 "msg" "hi"))` |
| `(JGet <json_or_dyn> <path>)` | Dot/index path extract as `Str` | `(JGet d "items.0.title")` |
| `(JPath <json_or_dyn> <path>)` | Dot/index path extract as `Dyn` | `(JPath d "data.items")` |
| `(V <items>...)`, `(M <k> <v>...)` | Literal `DynVec` / `DynMap` constructors | `(M "a" 1 "b" (V 10 20))` |
| `(Vec <n>)`, `(Push v x)`, `(VGet v i)`, `(VSet v i x)`, `(VLen v)` | Mutable vectors (`Int` or auto-promoted `DynVec`) | `(Push items "hello")` |
| `(Map <n>)`, `(MSet m k v)`, `(MGet m k)`, `(MDel m k)`, `(MHas m k)`, `(MKeys m)` | HashMaps (`Str` or auto-promoted `DynMap`) | `(If (MHas cfg "host") ...)` |
| `(Each <var> <col> <body>...)` | Iterate `Vec`, `DynVec`, `Map`, `DynMap`, or `Dyn` | `(Each row rows (P (Str row)))` |

### Parameterized SQLite (`SQL`, `SQLExec`, `SQLId`)
| Opcode | Description | Example |
| :--- | :--- | :--- |
| `(SQL <db> <sql> [params...])` | Safe `?`-bound query returning JSON `Str` (`libsqlite3.so` on Linux, `winsqlite3.dll` on Windows) | `(SQL db "SELECT * FROM notes WHERE id = ?" nid)` |
| `(SQLExec <db> <sql> [params...])` | Safe `?`-bound write returning rows changed (`Int`) | `(SQLExec db "INSERT INTO notes(t) VALUES(?)" title)` |
| `(SQLId [db])` | Last inserted SQLite rowid (`Int`) | `(SQLId)` |

### Strings, Numbers, Time, System & Control
| Opcode | Description | Example |
| :--- | :--- | :--- |
| `(Cat ...)`, `(Len s)`, `(EqS a b)`, `(Has s sub)` | String concat, length, compare, search | `(Cat "hi " name)` |
| `(Sub s start [len])`, `(Idx s sub)`, `(Trim s)`, `(Lower s)`, `(Upper s)`, `(Rep s o n)`, `(Starts s p)`, `(Ends s p)`, `(UrlEnc s)` | String slicing, case, replace, URL encoding | `(Trim (Lower s))` |
| `(Split s sep)`, `(Words s)`, `(Join vec sep)` | Split/join to/from `DynVec` | `(Join (Split a ",") "\|")` |
| `(Str x)`, `(Int x)`, `(Flt x)`, `(Round x [digits])` | Numeric/string casts & rounding | `(Round (/ 7.0 2.0) 2)` |
| `(Epoch)`, `(TParse s [fmt])`, `(TFmt ep [fmt [tz]])` | Unix time, ISO parse, UTC/`"IST"`/`+min` format | `(TFmt (Epoch) "%Y-%m-%d %H:%M" "IST")` |
| `(Env name [default])`, `(Sh cmd [args...])`, `(Err)`, `(ErrClr)` | Env vars, non-shell subprocesses, error state | `(Env "PORT" "8089")` |
| `(Fn name (params...) body...)`, `(Call name args...)`, `(Do ...)`, `(If c t [e])`, `(While c ...)`, `(For i s e ...)`, `(Loop ...)`, `(Break)`, `(Continue)`, `(Import "<f>")`, `(Ret [v])` | Functions (type-inferred), imports, loop control, loops | `(For i 0 5 (P i))` |
| `(FW p s)`, `(FA p s)`, `(FR p)`, `(FE p)`, `(Mkdir p)`, `(Dir p)` | File write/append/read/exists, mkdir, directory listing | `(FA "app.log" "ok\n")` |
| `(SHA256 s)`, `(HMAC key s)` | FIPS SHA-256 & HMAC-SHA256 lowercase hex | `(HMAC secret payload)` |
| `(WSConnect url)`, `(WSSend ws msg)`, `(WSRecv ws)`, `(WSClose ws)` | RFC 6455 `ws://` & `wss://` WebSocket client (`libssl` TLS) | `(WSSend ws "{\"op\":1}")` |
| `(GPUAvailable)`, `(GPUInfo)`, `(GPUAdd a b)`, `(GPUMul a b)`, `(GPUDot a b)`, `(GPUMatMul a b m k n)`, `(GPUKernel src fn a [b])` | OpenCL 1.2 GPU compute (`OpenCL.dll`/`libOpenCL.so.1`) + CPU fallback | `(GPUMatMul a b 2 2 2)` |
| `(RxMatch pat s)`, `(RxFind pat s)`, `(RxRep pat s repl)` | ReDoS-guarded regex match, capture vector, and replace (`$1`..`$9`) | `(RxFind "(\\w+)=(\\d+)" txt)` |
| `(CSVDec csv)`, `(CSVEnc rows)` | RFC-4180 CSV parser (`DynVec` of rows) & encoder | `(CSVDec (FR "data.csv"))` |

### Real Native Desktop & Terminal UI Widgets (Win32 on Windows, ncurses TUI on Linux)
| Opcode | Description | Example |
| :--- | :--- | :--- |
| `(Win <title> <w> <h> [widgets...])` | Native OS window hosting controls & event loop | `(Win "App" 480 340 ...)` |
| `(UILabel [var] <text> x y w h)` | Native static label (optional handle var) | `(UILabel status "Ready" 16 14 300 22)` |
| `(UIInput var <text> x y w h)`, `(UIText var <text> x y w h)` | Single-line & multi-line scrollable text inputs | `(UIInput box "" 16 44 260 26)` |
| `(UIButton <label> x y w h <on_click>...)` | Native button executing callback statements on click | `(UIButton "Save" 290 44 90 26 (UISet status (UIGet box)))` |
| `(UICheck var <label> <0\|1> x y w h [on_toggle...])` | Native checkbox (`UIChecked var` -> `0`/`1`) | `(UICheck hi "Priority" 1 16 78 120 22)` |
| `(UIList var x y w h [on_select...])` | Scrollable listbox (`UIAdd`, `UIClear`, `UIGet`) | `(UIList items 16 110 440 160 ...)` |
| `(UIGet w)`, `(UISet w val)`, `(UIAdd w val)`, `(UIClear w)`, `(UIEnable w 0\|1)` | Read/update/append/clear/enable controls live | `(UIAdd items (UIGet box))` |

## Performance, memory, and service rollout

- Profile a named workload before changing the compiler or runtime. Keep correctness checks and performance measurements separate, and report medians, spread, machine/compiler versions, and peak RSS where available.
- Run `python scripts/benchmark_m6.py --smoke` for benchmark wiring. The `json_encode` workload covers repeated JSON string encoding. Use several warm runs for performance comparisons and avoid general speed claims from one fixture.
- For service comparisons, validate every response's status, correlation ID, and exact body. Keep integer behavior equivalent across languages, read HTTP requests using bounded framing, record the actual source and compiler-binary hashes plus tool versions, and prefer the process high-water RSS metric over periodic RSS samples. A fixed offered load measures behavior at that load point, not saturation capacity.
- For runtime C changes, edit `crates/llirc/src/rt/*.c` and keep declarations in `rt_prelude.h` and `runtime_fwd.h` aligned. Require C11 `-Wall -Wextra -Werror` and sanitizer coverage on supported platforms.
- Treat service rollout as a separate gate. Verify the exact candidate binary and service-specific mock E2E test first. Back up the active binary, replace it atomically, restart only the affected PM2 process, then verify health, process identity, RSS, swap, and connections. Keep a rollback path and never print or copy secret environment values into logs or documentation.
- Match Linux compiler builds to the oldest target glibc, or test a static musl compiler on the host. `llirc --version` alone is insufficient; compile and run a small native probe on the target before rebuilding services.
- Record live deployment results in an operational note that excludes credentials and private message contents. Offline tests cannot verify live upstream model latency or prove a production release ready.

For current engineering status and baseline limits, read [`docs/LLIR_PERFORMANCE_MATURITY_ROADMAP.md`](../../../docs/LLIR_PERFORMANCE_MATURITY_ROADMAP.md) and [`docs/SERVICE_ROLLOUT_GUIDE.md`](../../../docs/SERVICE_ROLLOUT_GUIDE.md).
