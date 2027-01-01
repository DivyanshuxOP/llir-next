---
name: llir
description: Use when generating, compiling, or running ultra-compact native systems code in LLIR (Low-Level Intermediate Representation) without Python or Electron bloat
---

# LLIR v1.0 (Low-Level Intermediate Representation)

LLIR is a compact, statically type-checked systems language and native compiler for Windows and Linux. It parses both compact S-expression **`.llir`** (agent-friendly) and readable brace-syntax **`.llh`** (human-friendly) into one shared AST, runs static type/capability checks, emits C11, and links native binaries with an explicit arena/scratch runtime and generation-checked handles. Because emitted code links a C runtime, LLIR does **not** claim a language-wide memory-safety guarantee. Binary size and latency depend on selected runtime features, C toolchain, target, and workload.

- **Exact stdlib API (459 functions / 40 modules):** [stdlib-reference.md](stdlib-reference.md) — regenerate via `python scripts/generate_llir_api_reference.py`.
- **Paired `.llir` ↔ `.llh` examples & common mistakes:** [examples-and-errors.md](examples-and-errors.md).
- **Normative spec:** [`docs/LLIR_V1_LANGUAGE_REFERENCE.md`](../../../docs/LLIR_V1_LANGUAGE_REFERENCE.md) · **Compatibility matrix:** [`docs/LANGUAGE_COMPATIBILITY_MATRIX.md`](../../../docs/LANGUAGE_COMPATIBILITY_MATRIX.md) · **Dual-source protocol:** [`docs/SOURCE_CONVERSION_PROTOCOL.md`](../../../docs/SOURCE_CONVERSION_PROTOCOL.md).

## CLI Commands & Flags (`llirc`)

```bash
llirc <input.llir|.llh> [-o <out>] [--fast|-O0] [--gui] [--cap=<caps>] [--timings=json] [--diagnostics=json]
llirc check [input.llir|.llh] [--cap=<caps>] [--fs-root=<path>] [--timings=json] [--diagnostics=json]
llirc build [--target=host|android] [--fast] [--cap=<caps>] [--locked] [--diagnostics=json]
llirc run <input.llir|.llh> [--target=host|android] [--fast] [--cap=<caps>]
llirc watch <input.llir|.llh> [--gui]
llirc fmt <input.llir> [--check] [--stdout] [--diagnostics=json]
llirc convert <input.llir|.llh> --to <human|compact> (-o <out> | --stdout) [--force]
llirc test [path] [--filter=<substr>] [--cap=<caps>] [--json]
llirc inspect --ast <input.llir|.llh>
llirc inspect --memory <input.llir|.llh> [--json]
llirc inspect --ownership <input.llir|.llh> [--json]   # Opt-in advisory StrBuf/Mutex/Channel/FFI pass
llirc effects <input.llir|.llh>                        # Direct/transitive capability JSON
llirc explain <error-code>
llirc verify [input.llir|.llh] [--cap=<caps>] [--json] # Check + link without running
llirc bench [input.llir|.llh] [--iterations=N] [--cap=<caps>] [--json]
llirc lsp                                              # Stdio LSP (LLIR_LSP_OWNERSHIP=1 opt-in)
llirc <input.llir|.llh> -c [-o <output.c>] [--cap=<caps>]
llirc init --android [<dir>] [--llh] [--force]
llirc <module.llir|.llh> -c --library --target=android --header <module.h> -o <module.c>
llirc --version | -v
llirc --help | -h
```

- **Capabilities (`--cap`):** `net`, `sqlite`, `gpu`, `sh`, `fs`, `ffi`, `env`, `all`, `none`. Disabled operations fail at compile time with source-located `E_CAPABILITY`.
- **Android (`--target=android`, Experimental):** ABI v2 provides bounded `Bytes` (max `4 MiB`, embedded NULs permitted), generation-checked `LlirAbiHandle`, lifecycle admission/drain, and explicit borrow/release. The Gradle/NDK template (`templates/android/`) connects Activity lifecycle and permission callbacks, NSD resolution, and dirty-mask UI updates via Java/JNI with selected audio, network, storage, notification, and job-service bridge paths. Two-device discovery/audio, API 37+ behavior, lifecycle recovery, broader device coverage, and reusable high-level LLIR APIs remain open. **Keep Android experimental** until those device and release gates pass. See [`docs/ANDROID_SUPPORT_DECISION.md`](../../../docs/ANDROID_SUPPORT_DECISION.md) and [`docs/ANDROID_MODULE_ABI_V2.md`](../../../docs/ANDROID_MODULE_ABI_V2.md).

## Grammar: `.llir` (Compact) & `.llh` (Human)

### `.llir` rules
- Prefix S-expressions `(...)`; `;` starts a line comment; UTF-8 strings with `\n`, `\r`, `\t`, `\"`, `\\`.
- User identifiers in either syntax are at most 64 characters and match `[A-Za-z][A-Za-z0-9_]*`. The compiler reserves C keywords, the `llir_` prefix, and names such as `send`, `recv`, `close`, and `exit`. Use descriptive names like `recv_result`.
- Static inferred types: `Int`, `Flt`, `Str`, `Void`, `Arr`, `Vec`/`DynVec`, `Map`/`DynMap`, `Struct`, `Enum`, `Result`, `Dyn`, plus ABI v2 `Bytes` / `LlirAbiHandle`.
- Imports: `(Import "std/http.llir")` resolves embedded `std/**/*.llir` modules (no download) or project-confined relative paths (no `..` escape, no cycles, max depth `16`). Source budget: `16 MiB` cumulative bytes.
- Typed functions: `(Fn name ((a Int) (b Int)) -> Int (Ret (+ a b)))`. Untyped `(Fn name (a b) ...)` is also inferred. Call with `(Call name args...)`.
- **`Result` discipline:** every `Result`-returning expression must be handled via `Set`, `Ret`, `Try`, `IsOk`, `ResultValue`, `ResultError`, or `UnwrapOr` (unused `Result` fails compile with `E_RESULT`).
- **`P` arity:** `(P expr)` takes **one** argument. Combine strings with `(Cat ...)` and convert values with `(Str x)`.
- **Process output:** `Sh` starts an executable directly and returns its captured output as a string. The executable must exist on `PATH` or be named by path. Shell built-ins, pipes and redirection are unavailable through direct invocation. Clear the error before the call with `ErrClr`, then check `Err` to distinguish process failure from empty output.

### `.llh` rules
- Readable brace syntax lowered into the exact same AST and C11 backend: `fn name(a: Int, b: Int) -> Int { return a + b; }`, `let x = 1;`, `if (c) { ... } else { ... }`, `while (c) { ... }`, `for i in 0..10 { ... }`, `loop { break; }`, `return expr;`.
- Always include **parameter types (`x: Int`)**, **return type (`-> Int`)** when returning a value, **parentheses around `while (cond)`**, and **semicolons (`;`)** on statements.
- Invoke built-in opcodes with `@Op(...)` (e.g., `@P(@Cat("sum=", @Str(x)));`, `@SBNew()`, `@ChanNew(4)`). Do **not** invent dotted method syntax (`x.push(...)`).
- Convert either way with `llirc convert` to inspect canonical spelling.

## Diagnostic Codes (`llirc explain <code>`)

| Code | Meaning |
| :--- | :--- |
| `E_SYNTAX` | Parse error (parens, escapes, missing `:`, `->`, `(`, `;`, or invalid import) |
| `E_RESULT` | Unhandled `Result` value (use `Set`, `Ret`, `Try`, `IsOk`, `ResultValue`, `ResultError`, or `UnwrapOr`) |
| `E_TYPE` | Incompatible types (use `(Str x)` to convert numbers to text) |
| `E_ARITY` | Wrong number of arguments for function or opcode |
| `E_UNBOUND` | Undefined variable/function (check spelling, scope, imports, and `Set`) |
| `E_CAPABILITY` | Opcode requires disabled `--cap=<name>` (never auto-granted) |
| `E_IO` | File access failed or exceeded `16 MiB` limit |
| `E_NATIVE` | C compilation/linking failed |
| `E_CODEGEN` | Lowering error (inspect with `llirc inspect --ast`) |
| `E_CLI` | Invalid CLI command/flag combination |
| `E_OWN_DOUBLE_FREE` | Opt-in ownership pass: handle freed more than once on a path |
| `E_OWN_USE_AFTER_FREE` | Opt-in ownership pass: handle used after release (`SBFree`, `MutexDrop`, `ChanDrop`, `FFIClose`) |
| `E_OWN_LEAK` | Opt-in ownership pass: handle acquired without release/return |

## Complete Opcode Reference (221/221 Opcodes)

Every opcode symbol accepted by `crates/llir-syntax/src/parser.rs` (`symbol_to_expr`) is listed below. Internal AST variants not spelled as keywords: `ConstI32`, `ConstF64`, `ConstStr`, `Syscall`.

### Control Flow, Functions, Declarations & Imports (`--cap=none`; `Import` checks `fs`)
| Opcodes | Purpose |
| :--- | :--- |
| `Fn`, `Export`, `Call`, `Ret` | Function declaration, Android ABI export, invocation, return |
| `Set`, `Do`, `If`, `Import` | Variable bind/assign, sequence block, conditional branch, module import |
| `Loop`, `While`, `For`, `Break`, `Continue` | Loops (`(For i s e body...)`, `(While cond body...)`) and loop control |
| `Sleep`, `Err`, `ErrClr`, `P` | Millisecond sleep, last error read/clear, single-arg print |
| `ArgCount`, `ArgGet` | Process CLI argument count and indexed value (`Str`) |
| `Env` (`--cap=env`) | `(Env name [default])` environment variable read |
| `Sh` (`--cap=sh`) | Direct child process execution with captured output. See the process example for platform details. |
| `Exec` (`--cap=sh`) | Runs a command string through the system shell as a statement. It returns no captured string. |

### Arithmetic, Comparisons & Logic (`--cap=none`)
| Opcodes | Purpose |
| :--- | :--- |
| `+`, `-`, `*`, `/`, `%` | Add, subtract, multiply, divide, modulo |
| `==`, `!=`, `<`, `<=`, `>`, `>=` | Numeric/value comparisons |
| `And`, `Or`, `Not` | Short-circuit boolean logic |

### Types, Structs, Enums, Results & Fixed Arrays (`--cap=none`)
| Opcodes | Purpose |
| :--- | :--- |
| `Struct`, `New`, `Field`, `FieldSet` | Struct declaration, allocation, field read, field write |
| `Enum`, `Variant`, `Match` | Tagged union declaration, constructor, exhaustiveness-checked match |
| `Ok`, `Fail`, `Result`, `IsOk`, `ResultValue`, `ResultError`, `Try`, `UnwrapOr` | Explicit error handling & propagation (`Result` type) |
| `Arr`, `Put`, `Get` | Fixed-size array allocation, indexed write, indexed read |

### Strings, Bytes, Formatting & `StrBuf` (`--cap=none`)
| Opcodes | Purpose |
| :--- | :--- |
| `Cat`, `Len`, `EqS`, `EqSCT`, `Has` | Concat, byte length, compare, constant-time compare, substring test |
| `Sub`, `Idx`, `Starts`, `Ends`, `Trim`, `Lower`, `Upper`, `Rep` | Slicing, index lookup, prefix/suffix, trim, case, replace |
| `Split`, `Words`, `Join` | Split/tokenize/join with `DynVec` |
| `Str`, `Int`, `Flt`, `Round` | Conversions and rounding |
| `ByteAt`, `Chr` | Byte read (`0..255` or `-1`) and single-byte string constructor |
| `UrlEnc`, `UrlDec`, `B64Enc`, `B64Dec` | URL percent-coding and Base64 encode/decode |
| `SBNew`, `SBPush`, `SBStr`, `SBLen`, `SBFree` | Generation-checked mutable `StrBuf` (do **not** invent `StrBuf`) |

### Dynamic Collections, JSON, Regex, CSV & Time (`--cap=none`)

For populated collections, use `(M "k" "value")` and `(V 10 20)` in `.llir`, or `{"k": "value"}` and `[10, 20]` in `.llh`. The LLH opcode forms `@M("k", "value")` and `@V(10, 20)` also work. `(Map labels)` and `(Vec numbers)` initialize empty collections in named variables, as do `@Map(labels);` and `@Vec(numbers);` in `.llh`.

| Opcodes | Purpose |
| :--- | :--- |
| `Vec`, `V`, `Push`, `VGet`, `VSet`, `VLen` | Mutable vector / `DynVec` literal and operations |
| `Map`, `M`, `MSet`, `MGet`, `MDel`, `MHas`, `MKeys` | Hash map / `DynMap` literal and operations |
| `Each` | `(Each var col body...)` iteration over `Vec`/`Map`/`Dyn` |
| `JDec`, `JEnc`, `JGet`, `JPath` | JSON decode, encode, string path extract, dynamic path extract |
| `RxMatch`, `RxFind`, `RxRep` | ReDoS-guarded regex match, capture vector, replace (`$1`..`$9`) |
| `CSVDec`, `CSVEnc` | RFC-4180 CSV decode and encode |
| `Epoch`, `TParse`, `TFmt`, `UUID` | Unix epoch, time parse/format (UTC/`"IST"`/`+min`), UUID v4 |
| `SHA256`, `HMAC` | FIPS SHA-256 and HMAC-SHA256 lowercase hex |

### Filesystem & Key-Value Storage (`--cap=fs`)
| Opcodes | Purpose |
| :--- | :--- |
| `FW`, `FR`, `FA`, `FE` | File write, read, append, exists (do **not** invent `WF`/`RF`) |
| `FSumInts` | Streaming integer sum (`64 KiB` stack buffer, `0` B temp heap, returns `Result`) |
| `Mkdir`, `Dir` | Create directory, list directory entries |
| `KVSet`, `KVGet` | Persistent key-value store read/write |
| `RespFile` | Stream rooted static file HTTP response (`fs`-gated) |

### SQLite Database (`--cap=sqlite`)
| Opcodes | Purpose |
| :--- | :--- |
| `SQL`, `SQLExec`, `SQLId` | Parameterized `?`-bound query (JSON `Str`), write (rows changed), last insert rowid |
| `SQLTxBegin`, `SQLTxExec`, `SQLTxQuery`, `SQLTxCommit`, `SQLTxRollback` | Explicit transactional SQLite workflow |

### HTTP, Raw Sockets & WebSockets (`--cap=net`)
| Opcodes | Purpose |
| :--- | :--- |
| `Serve`, `ServeTLS`, `Route`, `Param` | Concurrent HTTP/1.1 & TLS (`libssl`) server, routing (`{param}`), param read |
| `ReqMethod`, `ReqPath`, `ReqBody`, `ReqQuery`, `ReqHeader`, `ReqId` | HTTP request metadata, query arg, header, correlation ID |
| `Resp`, `RespHeader` | Send HTTP response, set bounded response header (not `RespHdr`) |
| `Http`, `HttpStatus`, `HttpHeader`, `HttpRespHeader` | Non-shell HTTP/HTTPS client, status, request header helper, response header |
| `S`, `B`, `L`, `A`, `W`, `R`, `C`, `ReadReq` | Raw socket: socket, bind, listen, accept, write, read, close, read request |
| `WSConnect`, `WSSend`, `WSRecv`, `WSPoll`, `WSEof`, `WSCloseCode`, `WSClose` | RFC 6455 `ws://` / `wss://` WebSocket client |

### Concurrency, Shared Ownership & Sync (`--cap=none`)
| Opcodes | Purpose |
| :--- | :--- |
| `T`, `WaitTasks` | Spawn thread/task, wait for spawned tasks |
| `Shared`, `Share`, `Weak`, `Upgrade`, `SharedGet`, `Drop` | Reference-counted shared/weak values |
| `MutexNew`, `MutexLock`, `MutexUnlock`, `MutexDrop` | OS mutex (do **not** invent `Mutex`) |
| `ChanNew`, `ChanSend`, `ChanRecv`, `ChanClose`, `ChanDrop` | Bounded thread-safe channel (do **not** invent `Channel`) |

### FFI & SDL3 2D Graphics (`--cap=ffi`)
| Opcodes | Purpose |
| :--- | :--- |
| `FFIOpen`, `FFISym`, `FFICall0`, `FFICall1`, `FFICall2`, `FFIClose` | Dynamic native C library loading and calls |
| `SdlOpen`, `SdlPollQuit`, `SdlClear`, `SdlRect`, `SdlText`, `SdlPresent`, `SdlClose` | SDL3 window, clear, rectangle, text, frame present, close |
| `SdlSetVsync`, `SdlMouseX`, `SdlMouseY`, `SdlMouseDown`, `SdlWheel`, `SdlEdit`, `SdlKeyDown` | VSync, pointer/wheel, text edit, and keyboard input |

### Native Desktop & Terminal UI (`--cap=none`; Win32 on Windows, ncurses on Linux)
| Opcodes | Purpose |
| :--- | :--- |
| `Msg`, `Win` | Message box, native window host loop |
| `UILabel`, `UIInput`, `UIText`, `UIButton`, `UICheck`, `UIList` | Native controls |
| `UIGet`, `UISet`, `UIAdd`, `UIClear`, `UIEnable`, `UIChecked` | Live widget state getters/mutators |

### OpenCL GPU Compute (`--cap=gpu`, Experimental; CPU Fallback)
| Opcodes | Purpose |
| :--- | :--- |
| `GPUAvailable`, `GPUInfo`, `GPUAdd`, `GPUMul`, `GPUDot`, `GPUMatMul`, `GPUKernel` | OpenCL 1.2 compute (`OpenCL.dll`/`libOpenCL.so.1`) with CPU fallback |

## Standard Library & Frameworks (40 Modules, 459 Functions)

Import explicitly; all modules are embedded by `llir-syntax`. See [stdlib-reference.md](stdlib-reference.md) for every signature.

- **Core & CLI:** `std/cli.llir` (4), `std/cli/args.llir` (2), `std/env.llir` (3), `std/fs.llir` (7), `std/path.llir` (3), `std/strings.llir` (3), `std/result.llir` (2), `std/json.llir` (5), `std/crypto.llir` (6), `std/log.llir` (4), `std/metrics.llir` (3), `std/test.llir` (3).
- **Concurrency & FFI:** `std/channel.llir` (5), `std/sync.llir` (4), `std/task.llir` (1), `std/ffi.llir` (6).
- **Networking, HTTP & Database:** `std/net.llir` (4), `std/http.llir` (17), `std/http/sse.llir` (3), `std/http_client.llir` (3), `std/sqlite.llir` (17), `std/db/migrate.llir` (4).
- **Web Framework (W1–W5):** `std/web/cookie.llir` (7), `std/web/form.llir` (7), `std/web/html.llir` (16), `std/web/http.llir` (3), `std/web/jobs.llir` (6), `std/web/middleware.llir` (4), `std/web/openapi.llir` (4), `std/web/security.llir` (4), `std/web/session.llir` (6), `std/web/static.llir` (3).
- **Discord REST v10, Gateway & Framework:** `std/discord.llir` (129), `std/discord/framework.llir` (16). Note: `std/discord.llir` sends the required `DiscordBot (https://github.com/DivyanshuxOP/llir-next, 1.0)` `User-Agent` header (without it, Discord returns `HTTP 403` on `/channels/*`).
- **Desktop & SDL3:** `std/ui.llir` (35), `std/ui/layout.llir` (9), `std/ui/state.llir` (6), `std/ui_sdl3.llir` (14).
- **Android (Experimental, ABI v2):** `std/android.llir` (64), `std/android/audio.llir` (17).

### Discord Quick Example (`--cap=net,env`)
```llir
(Import "std/discord.llir")
(Import "std/env.llir")
(Fn send_hello ((channel_id Str)) -> Result
    (Set token (Env "DISCORD_TOKEN" ""))
    (If (== (Len token) 0) (Ret (Fail "Set DISCORD_TOKEN first")))
    (Set bot (Call discord_client token))
    (Ret (Call discord_send_message bot channel_id "Hello from LLIR")))
(Set res (Call send_hello "CHANNEL_ID"))
(If (Not (IsOk res)) (P (ResultError res)))
```
Keep tokens out of source, examples, logs, and commits. Applications still own permissions, event dispatch, heartbeat scheduling, reconnect/backoff, and durable cooldowns (`discord_gateway_poll` performs one bounded poll).

## Runtime & Compiler Environment Variables

- **Compiler / LSP:** `LLIR_CC`, `LLIR_FAST_TCC`, `LLIR_LSP_OWNERSHIP` (`=1` opt-in advisory ownership diagnostics).
- **Filesystem & Core:** `LLIR_FS_ROOT`, `LLIR_FS_TEST_FAULT`, `LLIR_ALLOC_STATS`, `LLIR_REQ_MEMORY_LIMIT`, `LLIR_SECURITY_LOG`.
- **SQLite:** `LLIR_SQL_REUSE_READ_DB`, `LLIR_SQL_REUSE_WRITE_DB` (preserves `synchronous=FULL` unless `WEB_ENABLE_WAL=1`), `LLIR_SQL_STMT_CACHE`, `LLIR_SQLITE_BUSY_TIMEOUT_MS`, `WEB_BUSY_TIMEOUT_MS`, `WEB_ENABLE_WAL`.
- **HTTP / TLS Server & Client:** `LLIR_ACCESS_LOG`, `LLIR_METRICS`, `LLIR_SERVE_WORKERS`, `LLIR_MAX_CONNS`, `LLIR_QUEUE_CAP`, `LLIR_MAX_HDR`, `LLIR_MAX_BODY`, `LLIR_INGRESS_BUFFER_MAX`, `LLIR_RESP_BUFFER_MAX`, `LLIR_RESP_FILE_MAX`, `LLIR_TLS_HANDSHAKE_TIMEOUT_MS`, `LLIR_HEADER_TIMEOUT_MS`, `LLIR_BODY_TIMEOUT_MS`, `LLIR_KEEPALIVE_TIMEOUT_MS`, `LLIR_WRITE_TIMEOUT_MS`, `LLIR_ALLOWED_ORIGIN`, `LLIR_REQUIRE_ORIGIN`, `LLIR_BLOCK_PRIVATE_NET`, `LLIR_HTTP_MAX_BODY`, `LLIR_EV_FAST_PATH`, `LLIR_LEGACY_SERVE`, `LLIR_REUSEPORT`, `LLIR_WIN_IOCP`, `LLIR_TEST_FAIL_RESP_ALLOC`.
- **SDL3 / GPU:** `LLIR_SDL3_PATH`, `LLIR_SDL3_HIDDEN`, `LLIR_SDL3_BENCH`, `LLIR_SDL3_FRAME_PROFILE`, `LLIR_GPU_DEVICE_INDEX`, `LLIR_GPU_BENCH`, `LLIR_GPU_MATMUL`, `LLIR_GPU_MATMUL_MIN_OPS`.

## Security, Process Execution & Rollout Rules

- `Sh`/`Exec` (`--cap=sh`) spawn child processes without an OS sandbox. Never pass user text, model output, or network input as executable paths or shell args. Use fixed paths, allowlists, finite timeouts, bounded output, and least-privilege accounts.
- For runtime C changes, edit `crates/llirc/src/rt/*.c` and keep `rt_prelude.h` and `runtime_fwd.h` aligned; build with C11 `-Wall -Wextra -Werror` and sanitizers where supported.
- Before claiming service performance, record compiler/binary SHA-256, validate status/correlation/body, prefer high-water RSS over sampled RSS, and run `python scripts/benchmark_m6.py --smoke` to verify benchmark wiring.
- For Oracle/production rollouts: verify candidate binary and mock E2E first, back up active binary, replace atomically, restart only the target service, verify health/RSS/connections, and keep rollback intact. Never print secrets.

## Current Verified Status (2026-12-24)

- **Oracle A3 write-reuse loopback TLS (`docs/audit/a3/write-reuse-full.txt`):** `270,000/270,000` peak (`0` errors, `0` drops, `p50=0.98 ms`, `p95=2.96 ms`, `p99=7.80 ms`, `0.243 ms` CPU/req, `4.80 MiB` peak sampled RSS, `0.570 s` restore of `70,600` rows, `0.017 s` distinct-binary rollback). External alert delivery (`alert_delivered: false`) and fresh-host DR remain open.
- **Discord live round-trip (`docs/performance/BOT06_LIVE_MESSAGE_ROUNDTRIP_2026-12-23.md`):** Gateway login/heartbeat/reconnect/resume (`probe_ok: true`) and REST send/verify/delete (`status: "ok"`).
- **Ownership analysis M1–M10 (`docs/performance/M10_MEMORY_BUDGET_REPORT_2026-12-22.md`):** 10K-stmt peak RSS `107.48 → 16.99 MiB` (`-84.2%`); 30-min Windows soak (`3,600` edits, `56` handles flat, `21.37 MiB` peak edit RSS, `6.86 MiB` after close). Remains opt-in/advisory.
- **D2 Antigravity evaluation:** source-synced skill v2 scored `175/180` on the frozen 180-attempt run (`.llir` `88/90`, `30/30` tasks ≥2/3; `.llh` `87/90`, `29/30` tasks ≥2/3). This passed the `27/30` per-format target with zero unsafe, runtime, or wrong-output failures. The five compile failures all passed separate targeted one-shot retests; these do not change the frozen score. See [`docs/audit/d2-antigravity-v2-skill-full.md`](../../../docs/audit/d2-antigravity-v2-skill-full.md) and [`docs/audit/d2-antigravity-v2-five-retest.md`](../../../docs/audit/d2-antigravity-v2-five-retest.md). A fresh held-out split remains tracked as DEV08.
- **Open/deferred boundaries:** Code signing deferred (`REL05`/`C1` open); human security review (`SEC07`) waived by owner; Android & GPU remain experimental; `llirc` remains Rust (`FUT05` not pursued).
- Roadmaps: [`docs/LLIR_PERFORMANCE_MATURITY_ROADMAP.md`](../../../docs/LLIR_PERFORMANCE_MATURITY_ROADMAP.md) · [`docs/SERVICE_ROLLOUT_GUIDE.md`](../../../docs/SERVICE_ROLLOUT_GUIDE.md) · [`docs/audit/README.md`](../../../docs/audit/README.md).
