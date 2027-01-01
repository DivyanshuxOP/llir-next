# LLIR v1.0.0 Offline Reference Bundle

---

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

---

# LLIR ↔ LLH source conversion protocol

**Status: Implemented (S1–S5).** `llirc convert` and direct `.llh` compilation are implemented in `llir-syntax` and `llirc`.

## Contract

- `.llir` names the compact agent format. `.llh` names the readable format. Both produce the existing LLIR syntax tree and use the same name resolution, type checking, capabilities, and C emitter.
- `llirc convert INPUT --to human|compact (-o OUTPUT | --stdout) [--force]` converts a single source file. Select the input grammar by extension. Parse and validate before writing. Refuse to overwrite a file by default (require `--force`). Commit file output with an atomic temp+rename write.
- Conversion does not execute the program or resolve imports by loading their contents. Preserve standard library imports (`std/...`) and rewrite relative file imports if the output moves, so they still resolve to the same source file.
- Preserve comments, escaped strings, evaluation order, explicit types, integer and float values, error handling, and module paths. Canonical formatting may change. Uses a lossless token and comment CST layer around the shared syntax tree.
- Reserve `@Op(...)` for forms without dedicated LLH syntax, such as `@Resp(200, "text/plain", "ok")` or `@VGet(nums, 0)`. Dedicated LLH syntax covers `fn`, `let`/reassignment, `if`/`else`, `while`, `for i in a..b`, `for x in col`, `return`, `break`, `continue`, `print(...)`, `import "..."`, `[...]` (`V`), `{k: v}` (`M`), and `&&`/`||`/`!`/arithmetic/comparison operators.
- Top-level statements (outside `Import`/`Fn`) are wrapped in `fn main() -> Int { ... }` when converting `.llir -> .llh`, and unwrapped back to top-level statements on `.llh -> .llir` when no `Call main` is present.

## Milestones & Verified Measurements

The converter also supports `else if`, `loop { ... }`, and compound assignments to identifiers. Use `llirc fmt FILE.llh --check` to check formatting. Project test discovery accepts `test_*.llh` and `*_test.llh`. Projects without an explicit entry use `src/main.llh` when that file exists and `src/main.llir` does not.

The [editor package](../editors/vscode/README.md) provides highlighting and language configuration for both extensions. The repository also ships optional Windows and Linux file association scripts. GitHub highlighting uses the Scheme and Rust aliases configured in [`.gitattributes`](../.gitattributes).

| Milestone | Deliverable | Status / Verification |
|---|---|---|
| S1 | Freeze grammar for expressions, bindings, functions, calls, and control flow | Implemented in `crates/llir-syntax/src/convert.rs` |
| S2 | Implement both converter directions and `@Op(...)` fallback | Verified via `crates/llir-syntax/tests/convert_tests.rs` |
| S3 | Comments, escapes, import relocation, and diagnostics | Verified via `convert_tests.rs` and `convert_cli_tests.rs` |
| S4 | Direct `.llh` builds and CLI parity (`--force`, atomic write) | Verified via `crates/llirc/tests/convert_cli_tests.rs` (Windows); WSL Cargo unavailable in current env |
| S5 | Measure agent compactness and compiler costs | Measured `o200k_base` tokens, `llirc check` time, and compiler peak RAM across CLI, HTTP, and desktop fixtures (table below) |

### S5 Measurements (`o200k_base`, `llirc check` median of 5 alternating runs, Windows)

Measured on Windows with `target/release/llirc.exe`:

| Fixture | `.llir` / `.llh` tokens (`ratio`) | `llirc check` median (`.llir` / `.llh`) | Compiler peak RAM (`.llir` / `.llh`) |
|---|---|---|---|
| CLI (`benchmarks/app_compare/sales_total/main.llir`) | `74` / `89` (`0.83x`) | `11.28 ms` / `11.72 ms` | `5.54 MiB` / `5.59 MiB` |
| HTTP (`examples/web_server.llir`) | `122` / `150` (`0.81x`) | `10.88 ms` / `11.17 ms` | `5.41 MiB` / `5.48 MiB` |
| Desktop (`examples/desktop_notes.llir`) | `404` / `439` (`0.92x`) | `11.13 ms` / `12.47 ms` | `5.55 MiB` / `5.64 MiB` |
| Earlier CLI fixtures (`collatz` / `word_count`) | `82`/`99` (`0.83x`), `32`/`42` (`0.76x`) | — | — |

Use the shared runtime performance program for generated binaries. The syntax experiment needs no new runtime subsystem. [Runtime optimization goals](RUNTIME_EFFICIENCY_PLAN.md)

---

# LLIR runtime efficiency plan

**Status: Proposed targets.** Establish a baseline before changing defaults. Compare successful work under the same inputs, C/Rust settings, CPU budget, and connection limits on Windows and Linux.

## Goals

| Area | First measurable goal |
|---|---|
| Text CLI | Reduce incremental peak memory for the word-count fixture by at least 50% against its current build. Define incremental memory as fixture peak working set minus matching empty-program peak. Keep the fixture's exact answer |
| Allocation | Record allocations, allocated bytes, arena slab high-water marks, retained capacity, and peak RSS for CLI, JSON, and HTTP. Lower the measured hotspot's transient allocations by at least 25% |
| HTTP efficiency | Reduce CPU per successful request by at least 15% on one named HTTP workload. Keep p95 and p99 within 5% of baseline and retain successful throughput |
| Memory under load | Lower peak RSS by at least 20% on the mixed-route fixture under a fixed CPU and connection budget. Preserve response order and bound all queues and retained buffers |
| Regression gate | Use repeat trials and reject a reproducible slowdown above 5% in a critical fixture unless the trade-off is explicitly approved |

The Windows app comparison previously measured 12.63 MiB peak working set for LLIR word count and 5.47 MiB for Rust because LLIR materialized a vector of words. Adding `empty_control` and specializing `(VLen (Words expr))` to a streaming `llir_str_word_count` scan cut `word_count` on Windows (15 alternating runs) from `12.04 MiB` (`7.14 MiB` incremental) to `4.96 MiB` (`0.06 MiB` incremental vs Rust's `0.05 MiB`), `41.67` → `13.33 Mcycles`, and `16.38` → `6.94 ms`. [Comparison fixtures](../benchmarks/app_compare/README.md)

## Work order

1. **Measure.** Extend the paired harness to report process wall time, peak RSS, CPU time or cycles, bytes allocated, and bytes copied. Separate startup from steady-state work. Measure an empty runtime control. Save raw samples and record the build revision and host limits.
2. **Avoid temporary collections.** Prototype a word-count scan that follows the existing `Words` rules. Only specialize `VLen (Words ...)` if allocation and failure semantics remain valid. Compare it with an explicit count primitive if specialization would change behavior. Apply the same measurement approach to split-and-sum and JSON.
3. **Reduce retained memory.** Profile slab use, large allocations, and promotion across request and task boundaries. Keep small buffers lazy, and experiment with trimming large buffers only after they are idle. Measure low traffic, sustained traffic, and recovery after bursts.
4. **Tune networking under fixed budgets.** Use a matrix of one-core and two-core quotas, idle connections, fresh requests, keep-alive, mixed fast and blocking routes, and slow clients. Compare Windows IOCP and its fallback and Linux epoll. Tune each threshold independently before testing their interaction.
5. **Publish and decide.** Record medians, latency tails, errors, timeouts, CPU cost, peak memory, binary size, and the conditions where the candidate loses. Run workspace and strict C11 sanitizer checks on both platforms before adopting defaults.

## Network thresholds and checks

| Control | Trial plan | Required evidence |
|---|---|---|
| Worker pool, `LLIR_SERVE_WORKERS` | Compare 1, 2, 4, and the existing default under fixed CPU quotas | CPU per request, queue wait, and fast-route latency while slow handlers run |
| Event queue, `LLIR_QUEUE_CAP` | Compare the default with smaller bounded queues at the same offered load. The legacy queue uses the compile-time `LLIR_SERVE_QUEUE_CAP` | Predictable overload behavior, recovery time, and no unbounded latency growth |
| Connection and keep-alive limits, `LLIR_MAX_CONNS` and `LLIR_KEEPALIVE_TIMEOUT_MS` | Measure idle socket cost, burst reuse, and reconnect cost. Sweep around the existing defaults | Lower idle RSS without sacrificing successful requests or increasing tail latency beyond the gate |
| Request limits, `LLIR_MAX_HDR`, `LLIR_MAX_BODY`, and phase timeouts | Test below, at, and above current limits. Compare timeout candidates against slow clients and valid large bodies | Consistent rejection, safe cleanup, and no truncation of valid bodies |
| Fast path, `LLIR_EV_FAST_PATH` | Compare enabled and disabled with the same middleware and blocking route mix | Identical outputs, order, and bounds alongside measured handoff and copy savings |

Before tuning, estimate peak memory as baseline runtime memory plus active connection buffers, active worker arenas, queued request storage, retained caches, and pending response bytes. Validate the estimate with measurements at saturation. Keep hard limits explicit and preserve request containment, TLS checks, and HTTP response ordering throughout.

## Measured Phase A2–A4 findings (Windows, 2026-12-14)
- **A3 (`LLIR_ALLOC_STATS=1` + slab trimming):** `word_count` dropped to `1` arena alloc (`4,096` bytes), while `sales_total` still makes `20,543` arena allocs (`1,501,826` bytes) due to `(Split ...)` inside `Each`. `llir_req_arena_reset()` in `rt_core.c` now frees oversized request slabs (`> LLIR_REQ_INIT_BLOCK`, 16 KiB) instead of retaining `ra->head` when the last slab was large.
- **A4 (`scripts/benchmark_http_a4.py`, 800 keep-alive reqs, 8 clients on `http_api.llir`):**
  - `default`: `9,080 req/s`, `p50=0.62 ms`, `p95=1.52 ms`, `p99=2.77 ms`, `117.83 Mcycles`, `6.54 MiB`, `0` errors.
  - `LLIR_SERVE_WORKERS=1`: `11,256 req/s` (+24%), `p50=0.57 ms`, `p95=1.50 ms`, `p99=2.22 ms` (-20%), `102.24 Mcycles` (-13.2% CPU), `5.78 MiB` (-11.6% peak RAM), `0` errors.
  - `LLIR_EV_FAST_PATH=0` dropped to `158 req/s` (`275.14 Mcycles`, `1` error), confirming the fast path is critical for non-blocking routes; `LLIR_KEEPALIVE_TIMEOUT_MS=2000` hurt tail latency (`p99=20.46 ms`).

---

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

---

# Android Local Networking & Discovery Contract (A7)

**Status:** UDP/protocol contract and Java/JNI `NsdManager` resolution callback path are implemented in the experimental Android template. API 37 permission behavior and multi-device Wi-Fi discovery/audio remain open. The standalone C NSD validation helper does not perform discovery by itself.

## Protocol Bounds & Replay Rules

- **Peer identity (`peer_id`):** `1..=64` UTF-8 bytes, excluding `|`, `\r`, `\n`.
- **Room/channel filter (`room`):** `1..=64` UTF-8 bytes, excluding `|`, `\r`, `\n`.
- **Datagram limit:** `1,400` bytes maximum (`LLIR_ANDROID_UDP_MAX_BYTES`) to avoid IP fragmentation on standard 1,500-byte Wi-Fi MTUs.
- **Timeout:** `1..=30,000` ms per receive/poll operation; zero-blocking or unbounded waits are rejected.
- **Replay protection:** Frames carry a monotonic non-negative `seq` integer per peer; `android_net_should_accept_frame` rejects frames whose `room` does not match `expected_room` or whose `seq <= last_seq`.

## API 36 vs. API 37+ Permission Path

- **API <= 36:** Requires app manifest `INTERNET`, `ACCESS_NETWORK_STATE`, and `CHANGE_WIFI_MULTICAST_STATE` (for mDNS/NSD), plus active local interface readiness.
- **API 37+:** Broad local UDP or mDNS/NSD access requires runtime `android.permission.ACCESS_LOCAL_NETWORK` grant before opening sockets or starting NSD discovery (per Android's local-network permission guidance).
- **Fail-closed guarantee:** When permission is denied or revoked (`has_local_net_perm == 0`), every UDP and NSD entry point returns `LLIR_ANDROID_NET_ERR_PERMISSION_DENIED` (`-10`) immediately, performs zero socket/NSD syscalls, and never falls back to WAN routing.

---

# Android Bounded Audio Contract (A8)

**Status:** The Android template contains an AAudio adapter with bounded capture and playback queues and explicit C host APIs. The queues are host-tested, including concurrent SPSC stress under ASan+UBSan, and separate input/output smoke probes have run on one API 36 arm64 phone. ABI v2 can carry bounded byte values and opaque native handles, but the current generated LLIR module does not yet expose a reusable typed audio-stream API. Its ownership, lifecycle, permission, and foreground-service contract remains to be designed. Peer discovery, network transport, and codec negotiation are outside this adapter.

## NDK Audio Backend Selection

| Backend | API Floor | License / Footprint | Notes |
|---|---|---|---|
| **AAudio** (Selected) | API 27+ (within `minSdk = 29`) | NDK system library (`libaaudio.so`, Apache-2.0) | Low-latency MMAP/shared C11 API, no external C++ dependency |
| OpenSL ES | API 9–29 | Deprecated in API 30 | Avoided for new `minSdk = 29` targets |
| Oboe | API 16+ | Apache-2.0 (external C++ lib) | Unnecessary wrapper when `minSdk = 29` guarantees AAudio |

## Stream Parameters & Bounded Ownership

- **Sample format:** `PCM_I16` (signed 16-bit little-endian).
- **Sample rates:** `16,000 Hz` or `48,000 Hz`.
- **Channels:** `1` (mono) or `2` (stereo).
- **Frame duration:** `20 ms` (`640` bytes @ 16 kHz mono; `3,840` bytes @ 48 kHz stereo).
- **Queue capacity:** Separate fixed `16`-frame capture and playback rings (`LLIR_ANDROID_AUDIO_QUEUE_CAP`), with zero dynamic allocation per audio frame. Capture overflow counts frames dropped by the input callback. Playback overflow reports rejected host/network frames. Playback underrun counts output-callback requests without a queued frame.
- **Queue concurrency:** Capture is input callback → host/network consumer. Playback is host/network producer → output callback. Each ring is single-producer/single-consumer and uses acquire/release atomic head/tail counters. Never add a second producer or consumer to either ring. Stream lifecycle calls must be serialized on a control thread and must not race each other.
- **Callback sizing:** Capture accumulates device callback chunks into complete 20 ms frames. Playback stages a complete frame and can render it over multiple smaller AAudio callback buffers. The staging frame is included in `llir_android_audio_playback_pending_frames` until fully copied to output buffers.
- **Permission & foreground gate:** Microphone capture requires both `RECORD_AUDIO` granted and `is_foreground == 1`. Permission revocation or backgrounding immediately stops capture and returns a typed error.
- **AAudio lifecycle:** The Android template owns the AAudio streams and closes them during stop/reconfigure/shutdown. Permission revocation and foreground loss stop capture and clear queued microphone frames. Existing stopped streams are restarted on a subsequent start request. Playback permission and background-service policy remain the Android host's responsibility.
- **Playback queue latency metric:** Android builds record average and maximum time from a PCM frame entering the playback queue until the AAudio output callback begins consuming it. This is software queue-to-callback latency, not acoustic one-way latency or network round-trip time.
- **Known scope limit:** The C adapter exposes explicit `capture_read_frame` and `playback_write_frame` endpoints for a host/JNI networking layer. The generated LLIR ABI does not yet expose native handles or audio buffers, so these are not direct `std/android` opcodes and do not implement peer transport.

## Host API ownership

| API | Caller role | Buffer ownership | Queue endpoint |
|---|---|---|---|
| `llir_android_audio_capture_read_frame` | Host/network consumer | Copies one complete PCM frame into caller storage | Capture callback → host |
| `llir_android_audio_playback_write_frame` | Host/network producer | Copies one complete PCM frame from caller storage | Host → playback callback |
| `llir_android_audio_capture_queued_frames` | Observer | Returns a bounded, approximate concurrent snapshot | Capture queue |
| `llir_android_audio_playback_queued_frames` | Observer | Returns a bounded, approximate concurrent snapshot | Playback queue |
| `llir_android_audio_playback_pending_frames` | Observer | Includes frames in the output callback's partial-frame staging buffer | Playback queue and staging buffer |
| `llir_android_audio_playback_callbacks` | Observer | Monotonic count of output callbacks observed since init | Playback callback |
| `llir_android_audio_playback_latency_avg_ns` / `..._max_ns` | Observer | Queue-enqueue to first output-callback consumption timing; Android only | Playback queue |
| `llir_android_audio_stop_capture` / `stop_playback` | Serialized control thread | Closes that stream and clears its queued PCM data | One direction |
| `llir_android_audio_stop` / `shutdown` | Serialized control thread | Stops both streams and clears both queues | Both directions |

One stream object must have one serialized lifecycle owner. Start, stop, reconfigure, and shutdown must not run concurrently. Frame read/write calls may run on the respective queue endpoints while the stream remains active. The C adapter currently receives PCM16 frames only. Codec, packet framing, jitter buffering, encryption, peer discovery, and network backpressure belong to the higher-level transport.

`std/android.llir` provides matching pure helpers for the supported PCM format, frame duration, queue capacity, maximum frame size, and status codes. They let LLIR application logic validate transport framing against the native adapter constants. Native stream handles and frame buffers still cross through the host/JNI C API because the current LLIR-facing audio module does not yet expose a typed stream-handle API.

Playback queue depth and queue-to-callback average/maximum are diagnostic software metrics. They do not measure acoustic one-way latency or network round-trip time. A user-facing LLIR audio API should expose these only after its handle ownership, thread-safety, permission, foreground-service, and shutdown semantics are finalized.

---

# LLIR Codebase Scorecard and Engineering Checklist

**Review date:** 2026-12-18
**Scope:** the checked-out LLIR compiler/runtime, standard library, Android template, web examples, website source, documentation, and benchmark evidence.
**Decision:** this review records current maturity and work priorities. It does not certify a production release or claim general superiority over another language.

**Path to 5/5:** see [LLIR 5/5 Maturity Program](LLIR_5_OF_5_PROGRAM.md) for acceptance gates and sequenced work.

## Rating method

Scores use a 1–5 scale. `1` means a small or fragile prototype, `2` means useful but experimental, `3` means implemented with meaningful tests and important gaps, `4` means mature for the stated scope with repeatable evidence, and `5` means independently validated, broadly supported, and production-proven. Ratings are engineering judgments, not a single composite grade. Confidence describes how much repository evidence supports each rating.

| Area | Score | Confidence | Evidence and current limit |
|---|---:|---|---|
| Compiler and language foundation | 3/5 | Medium | Parser, type/lowering, diagnostics, CLI, LSP, `.llir`/`.llh`, and a large cross-platform test corpus exist. The language specification and compatibility policy still need consolidation. |
| Correctness and regression testing | 4/5 | Medium-high | Windows and WSL workspace suites have passed on recent trees, with C sanitizers and platform E2E coverage. Tests do not prove every unsafe interop, OS, or workload edge case. |
| Runtime memory behavior | 3/5 | Medium | Arenas, scratch reuse, loop reclamation, and allocation-focused tests exist. The new Linux open-loop fixture reports 2,816 KiB peak RSS, close to its bare Rust fixture and below Go, Node, and Python for that workload. Representative JSON, SQLite, TLS, large-response, and one-CPU reports remain open. |
| Runtime performance | 3/5 | Medium | The 10-round Linux open-loop mixed HTTP report adds CPU/request, RSS, and tail-latency evidence. LLIR used less CPU per successful request than Go in that run, while Rust and Go had lower p50/p95/p99. Existing matched Linux keep-alive results also show LLIR behind the custom Rust fixture. These are fixture-specific results. |
| Security and containment | 3/5 | Medium | Capability restrictions, filesystem-root containment, request limits, adversarial tests, and security audits exist. Production deployment configuration and broader independent testing remain open. |
| Web framework | 3/5 | Medium | W1–W5 helpers and starter applications exist with local E2E/security tests. Coverage across deployment, streaming, observability, sessions, and real reverse-proxy/TLS staging is incomplete. |
| Android framework | 2/5 | Medium | ABI v2, Android build template, selected JNI/platform bridges, and a single API 36 physical-device probe exist. The probe's cached APK reported ABI v1, so it is limited integration evidence. Android remains experimental pending two-device, lifecycle, API-version, and repeatable release tests. |
| Standard library and external ecosystem | 3/5 | Medium | Useful modules cover HTTP, SQLite, filesystem, crypto, FFI, concurrency, Discord, UI, and Android. Semver/deprecation and dependency policies plus a pinned native FFI adapter example are documented. Compatibility and maintenance evidence remain incomplete. |
| Documentation and website | 4/5 | Medium | A machine-readable capability manifest, generated docs/skill bundle, and CI checks for status drift and local links are present. Benchmark provenance still needs exact source revisions, and clean-environment install/recovery plus accessibility checks remain open. |
| Separate project/repository boundaries | 3/5 | Medium-low | Repository boundaries and split criteria are documented, and the public-history/hygiene audit is recorded. Components remain together because core release units are coupled. Separate ownership and release workflows are not established. |

## Implemented checklist in the reviewed tree

- [x] C11 runtime modules and thin/standalone runtime assembly share the documented runtime source model.
- [x] Request arenas, scratch allocation, escape promotion, and selected loop reclamation are present and covered by tests.
- [x] Filesystem-root checks and platform-specific containment paths have regression coverage.
- [x] HTTP keep-alive/event-loop/IOCP paths and opt-outs have named benchmark reports.
- [x] Web framework W1–W5 helpers and starter examples are present. Local E2E coverage includes forms, CSRF validation, HTML escaping, SQLite, health routes, and static assets.
- [x] Android ABI v2 preserves the public value layout and supports bounded binary values, opaque handles, lifecycle gating, and handle borrow/release.
- [x] Android Java/JNI template work connects lifecycle and permission callbacks, NSD resolution, and dirty-mask UI changes. Android remains experimental.
- [x] Capability diagnostics include source locations, and an authoring task corpus records token counts and subprocess timings.
- [x] Benchmark reports disclose workload, fixture, sample count, and important limitations rather than asserting one language-wide ranking.
- [x] The website, capability inventory, Android docs, and LLIR skill now describe web and Android maturity more accurately than the prior stale wording.
- [x] Run full Windows and WSL workspace suites after the ABI implementation and test changes.
- [x] Add a CI/docs check for key capability-status drift, generated skill parity, and local website links.
- [x] Add a machine-readable capability manifest and CI status/link consistency checks. The inventory and site rows are checked against manifest markers, though they are not fully generated from it yet.
- [ ] Record exact source revisions alongside every published raw benchmark result. The Linux open-loop raw JSON and report are checked in, but the JSON currently lacks a source revision field.
- [x] Add a deterministic Linux open-loop mixed-load comparison with client and server CPU placement recorded. See the 2026-12-18 report and raw JSON below.
- [ ] Complete real TLS/reverse-proxy staging and production-style configuration exercises for web deployment.
- [ ] Complete Android multi-device audio/discovery, API 37+ permission behavior, lifecycle recovery, and supported-device matrix.
- [ ] Define which stable components merit independent repositories. Keep application ports, server data, binaries, and secrets out of public repositories.

## Benchmark comparison, limited to measured fixtures

| Workload | LLIR result | Comparison | Interpretation |
|---|---|---|---|
| WSL matched HTTP, keep-alive | Median `20,583 req/s` | Go `29,214`, Node `21,743`, custom Rust `34,947` | LLIR trails Go and custom Rust and is near Node on this fixture. Only three runs were recorded. See [v1.0 matched HTTP report](performance/v1.0-matched-http-benchmark-2026-12-02.md). |
| WSL mixed HTTP, keep-alive fast route | `14,451 req/s` | Go `17,673`, custom Rust `18,630`, Node `12,227`, Python `5,143` | LLIR is behind Go/Rust and ahead of Node/Python in this short closed-loop test. The Python fixture and short scoring windows limit interpretation. See [mixed HTTP report](performance/mixed-http-two-cpu-2026-12-03.md). |
| Windows IOCP, `/bench` `/json` `/echo 4 KiB` | `10,038` / `9,230` / `10,724 req/s` | Go `9,381` / `10,194` / `9,097`; Node `12,166` / `11,957` / `10,209`; custom Rust `7,463` / `8,375` / `9,351` | LLIR wins some fixture rows and loses others. Closed-loop loopback test with a Python generator consuming about one CPU core. Not a general ranking. See [Windows IOCP comparison](performance/windows-iocp-comparison-2026-12-03.md). |
| Windows mixed open-loop, 3,000 offered req/s | Fast-route p95 `1.53 ms`; slow-route p95 `528.86 ms`; `604` HTTP 503s | Go had no HTTP errors and slow-route p95 about `21.76 ms` in this run | This is useful overload/queueing evidence that identifies a real capacity and tail-latency gap. It is not a sustainable-capacity SLO. See [Windows mixed open-loop report](performance/windows-mixed-open-comparison-2026-12-03.md). |
| WSL Linux open-loop, 300 offered req/s, 80/20 fast/work, 10 rounds | LLIR p50/p95/p99 `1.739/2.274/2.787 ms`; `0.0822 ms` CPU/OK request; `2,816 KiB` peak RSS; no errors/drops | Rust had lower latency and RSS (`0.601/0.988/1.262 ms`, `2,176 KiB`); Go had lower latency but higher CPU/request and RSS; Node/Python used more RSS | One-CPU server, four-CPU load generator, connection-close fixture. Useful comparative evidence for this workload, not a general ranking or sustained-capacity SLO. See [Linux open-loop report](performance/open-loop-linux-2026-12-18.md) and [raw JSON](performance/open-loop-linux-2026-12-18.json). |
| Matrix and parser/LLM authoring tasks | Several strong task-specific CPU, RSS, or token results | Different tasks, runtimes, sample designs, and process-startup costs | Keep performance, memory, startup, and token count as separate axes. Do not combine these into one score. |

## Priority work, in order

### P0 — Correctness and lifecycle

1. **Complete:** full Windows and WSL workspace suites passed after the ABI implementation and regression tests. WSL ran from a fresh ext4 copy.
2. **Complete:** ABI concurrency tests cover shutdown while a borrow is held, close/deferred destruction, and repeated lifecycle transitions. The contract requires caller serialization for legacy raw `resolve`; concurrent callers use `borrow`/`release_borrow`.
3. **Complete:** ABI tests cover null payloads, no-destructor handles, table pressure, generation retirement, allocation failure, and repeated init/shutdown barriers.
4. **Complete for current matrix:** generated C passed strict Windows checks and Linux ASan/UBSan in the reported workspace runs. Preserve the documented unload rule that the host must stop calls and join threads before unloading the shared library.

### P1 — Evidence-quality performance work

1. **Complete for one named workload:** the 2026-12-18 Linux report provides ten scored rounds with separate server/load-generator CPU placement, correctness checks, latency, CPU/request, RSS, and raw samples. Add exact source revision metadata and more workloads.
2. Extend the one-CPU comparison to JSON, SQLite, TLS, large responses, and mixed traffic, recording completed requests, dropped requests, 503s, p50/p95/p99, CPU/request, RSS, and checksums.
3. Compare equivalent maintained implementations, including a clearly named Rust server stack, Go `net/http`, Node `http`, and a named Python ASGI server. State where custom fixtures are used.
4. Add web cases for fresh connections, keep-alive, small/large responses, TLS, SQLite, JSON sizes, slow clients, and overload recovery.
5. Measure compiler parse throughput, peak RSS, allocation counts, cache effects, cold/warm CLI startup, and representative source/token corpora separately.

### P1 — Production usability and security

1. Exercise W1–W5 behind a real reverse proxy with TLS, request-size and timeout limits, rooted static files, database backup/restore, and log rotation.
2. Complete a threat-model review for ABI handles, FFI lifetime, process execution, filesystem containment, TLS configuration, and dependency updates.
3. Add generated/contract-based tests for malformed HTTP, path encodings, oversized bodies, timeouts, partial writes, and shutdown under load.
4. Keep production approval separate from local test completion. Record operator-owned live checks as evidence with dates and environment identifiers that contain no secrets.

### P2 — Ecosystem boundaries and maintainability

1. Keep compiler, runtime, standard library, package manager metadata, and language documentation together while their interfaces change together.
2. Evaluate the website as an independent repository only if it has separate contributors, release cadence, deployment, and issue ownership. Make a migration checklist before moving files.
3. Consider an Android framework repository after the JNI/ABI surface and support policy stabilize. Keep the current template available in the compiler repository as an integration fixture.
4. Keep benchmarks and application examples separated by folder and ownership. Do not publish Oracle service ports, deployment credentials, databases, generated binaries, or machine-local state.
5. Add compatibility/versioning rules for stdlib modules and external C libraries before expanding the package surface.

## Separate repository recommendation

The current evidence supports documenting repository boundaries before creating or moving repositories. Recommended eventual layout:

| Candidate | Initial placement | Split condition |
|---|---|---|
| LLIR compiler, syntax, C runtime, standard library | Existing LLIR repository | Keep together while compiler/runtime/stdlib release as one versioned unit. |
| Website | `website/` in the existing repository for now | Split only after it has independent deployment ownership and release automation. |
| Android framework | `templates/android/`, `std/android.llir`, Android bridge modules in core for now | Split after API stability, device support, and a supported-target decision. |
| Benchmark fixtures and reports | `benchmarks/`, `scripts/`, `docs/performance/` | Split only when independent maintenance requires its own toolchain and cadence. Keep reports linked to exact compiler revisions. |
| Oracle service ports and server data | Private deployment workspace, outside the public LLIR repository | Never move secrets, service tokens, databases, production state, or server binaries into a public language repository. |

## External library integration policy

Prefer established native libraries when they provide mature platform behavior that LLIR should not recreate. Keep the LLIR API small and typed, and keep foreign ABI details behind one adapter.

1. Record the upstream project, exact version, license, supported platforms, security-update path, and build/link requirements in `docs/LLIR_DEPENDENCY_INVENTORY.md`.
2. Make optional integrations opt-in at build or capability selection. A project that does not use SDL, OpenCL, SQLite, or libcurl should not inherit that dependency accidentally.
3. Keep C ABI values and handle ownership explicit. Do not retain pointers into request arenas, temporary scratch, or caller buffers after a call returns. Use generation-checked handles and borrow/release for concurrent resource lifetimes.
4. Wrap each library behind a narrow module with a small contract test, malformed-input tests, failure injection where feasible, and one platform build test per supported target.
5. Prefer upstream-maintained implementations for codecs, cryptography, TLS, audio, and platform APIs. LLIR should own the language-facing contract and safety checks while the established library owns the specialized implementation.
6. Add a dependency only when it reduces maintenance or expands a supported capability. Compare runtime footprint, static/dynamic linking options, startup cost, license, and update burden before adoption.

Current adapters already use native dependencies for areas such as SQLite, libcurl, SDL3, OpenCL, and Android NDK services. The inventory is the source of truth for each dependency's target and link behavior.

## Review limitations

- The benchmark comparisons use different machines, server backends, fixture implementations, and load models. Their reports state these differences. This document quotes those measurements without pooling them.
- Ratings are rubric-based maintainer assessments and are not derived from a formal certification or user survey.
- Full Windows and WSL workspace suites passed after the ABI implementation and regression tests. The WSL verification used a fresh ext4 copy under `/tmp/llir_review_2026_12_18`; Windows used the checked-out workspace. Website bundle regeneration and its `--check` were run afterward.
- Repository splitting and GitHub publication were not performed. The local checkout has an `origin` remote configured. The available GitHub connector has no repository-creation operation, and the `gh` CLI is unavailable. No external artifact was published.

---

# LLIR 5/5 Maturity Program

**Purpose:** move each scorecard area from a subjective estimate toward a repeatable, evidence-backed 5/5.  
**Rule:** raise a rating only when its acceptance evidence is checked in or independently observed. A higher score never means universal correctness or a guarantee for every workload.

## Definition of 5/5

For this program, 5/5 means the capability has a stable, documented contract, automated regression coverage on supported platforms, reproducible evidence, no known high-severity blocker in its declared scope, and an owner for maintenance. Platform-specific or operator-owned gates remain explicit. A capability can reach 5/5 for its supported scope while another experimental target remains below 5/5.

## Scorecard gates

| Area | Current score | Evidence required for 5/5 | Main work |
|---|---:|---|---|
| Compiler and language foundation | 3 | Versioned language/reference specification; compatibility tests for every documented form; minimized parser fuzz corpus; stable diagnostics and import semantics; release migration policy; Windows/Linux builds from clean checkout | Freeze semantics, make tests traceable to spec sections, then fuzz parser/type/lowering boundaries and publish compatibility guarantees. |
| Correctness and regression testing | 4 | Required CI passes from clean checkouts on Windows and Linux; deterministic race/shutdown tests; sanitizer coverage for generated C; fault-injection coverage for allocation/I/O failures; no unresolved P1/P2 issues within declared supported scope | Close ABI, concurrency, generated-C, and error-path cases, then require independent review for release changes. |
| Runtime memory behavior | 3 | Fixed representative workloads and baseline metadata; peak RSS, retained heap, allocations/request, and leak evidence; the agreed 4x reduction goal on named workloads without correctness regressions; bounded duration-limited stress evidence on supported service workloads | Add allocation/RSS instrumentation and representative mixed traffic. Compare LLIR and Rust/Go baselines with identical work and limits. |
| Runtime performance | 3 | Reproducible open-loop and closed-loop results for named CLI, JSON, HTTP, SQLite, TLS, and mixed traffic workloads; correctness checksums; p50/p95/p99, throughput, CPU/op, RSS; results at one-CPU and normal budgets; acceptance thresholds set before each run | Build Linux open-loop harness first, then repeat Windows and Linux comparisons using maintained equivalent frameworks. Optimize only after per-route profiling. |
| Security and containment | 3 | Threat models for compiler, FFI, runtime, web, and package inputs; no open high-severity findings; fuzzing and adversarial suites in CI; dependency update and disclosure policy; documented deployment boundary and operator checklist | Close parser/runtime/ABI review items, add malformed-input and failure-injection tests, and obtain independent security review before production claims. |
| Web framework | 3 | Stable API and compatibility policy; full route/form/session/streaming/asset/error/observability coverage; load and memory budgets; real TLS/reverse-proxy staging; backup/restore and rollback exercise; operator docs validated by a second person | Add the missing framework contracts, run representative open-loop and slow-client tests, then complete staging checks. |
| Android framework | 2 | Supported-device/API matrix; physical-device build/install; lifecycle/recreation and permission allow/deny/revoke tests; two-device offline discovery and PTT audio; API 37+ local-network permission tests; measured latency, battery, and memory; documented support policy | One API 36 arm64 device was probed, but the cached APK reported ABI v1. Keep experimental until repeatable two-device and API 37+ evidence exists. |
| Standard library and external ecosystem | 3 | Semver and deprecation policy; dependency inventory with license/version/update owner; optional-link behavior verified; API contract tests per module; documented package discovery, locking, and reproducible builds; at least one maintained external module example | Policy and pinned FFI adapter example are present. Expand compatibility tests and maintenance ownership for modules and integrations. |
| Documentation and website | 4 | Single capability source of truth; automated consistency/link checks; every benchmark linked to its raw data and revision; install and recovery instructions exercised from clean environments; accessibility and responsive-site checks | `docs/CAPABILITY_MANIFEST.json` and CI consistency checks exist. Add exact source revisions to benchmark artifacts, clean-environment recovery checks, and accessibility/responsive checks. |
| Project/repository boundaries | 3 | Ownership and release boundaries documented; independent tests/builds for any split project; no private service state or secrets in public history; migration/rollback plan; GitHub repositories and release automation exist only for components with stable interfaces and separate maintenance needs | Boundary and hygiene policies are documented. Keep coupled compiler/runtime/stdlib together until independent ownership and release needs justify a split. |

## Work order

### Gate 0 — Make the scorecard reliable

- [x] Define rating semantics and keep scores evidence-based.
- [x] Correct stale web and Android status claims found in the 2026-12-18 review.
- [x] Create a machine-readable capability manifest shared by the docs inventory and website.
- [x] Add CI checks for key status drift, local website links, and generated bundle freshness.
- [x] Add a machine-readable feature manifest and validate benchmark provenance against exact source revisions and raw result files.
- [ ] Separate current verification results from historical release reports.

### Gate 1 — Close correctness and ABI lifetime gaps

- [x] Add atomic admission/drain and a handle borrow/release contract to ABI v2.
- [x] Add regression cases for close-deferred destruction and shutdown waiting on a live borrow.
- [x] Test null payloads, no-destructor handles, table exhaustion, generation retirement, allocation failures, and repeated lifecycle transitions under deterministic barriers.
- [x] Test Windows strict C and Linux ASan/UBSan against the same generated ABI fixtures.
- [x] Get a separate reviewer to approve the final ABI contract and generated header.

### Gate 2 — Build useful performance evidence before tuning

- [x] Add a Linux open-loop mixed HTTP comparison with separate pinned server/load-generator CPUs, fixed offered rate, request validation, and per-sample JSON output.
- [x] Keep the one-CPU server budget separate from the load-generator budget.
- [x] Include warm-up, 10 scored rounds, latency percentiles, errors, drops, CPU, RSS, kernel, and runtime settings. Exact source revision is still missing from raw JSON.
- [x] Compare checked-in Rust, Go, Node, and Python fixtures. Document each fixture and its limits in [the report](performance/open-loop-linux-2026-12-18.md).
- [ ] Add one-CPU memory and CPU-per-successful-request reports for JSON, SQLite, TLS, large responses, and mixed traffic.
- [ ] Profile hot functions and memory allocation before changing code. Preserve A/B result artifacts, including negative results.

### Gate 3 — Production web and security

- [x] Complete a threat-model review for imports, compiler inputs, FFI, process execution, filesystem root, HTTP/TLS, package manifests, and dependencies.
- [x] Add bounded fuzzing and fault-injection CI jobs for parser, JSON, HTTP framing, ABI handles, file operations, and shutdown.
- [ ] Exercise the W1–W5 starter behind a real TLS reverse proxy with size/time limits, rooted assets, backups, restore, and rollback.
- [ ] Verify response ordering, mixed traffic, tail latency, resource recovery, and logs under overload.
- [ ] Keep production approval separate from local CI success. Record real staging evidence without secrets.

### Gate 4 — Stable ecosystem and repository shape

- [x] Define stdlib semver, deprecation, dependency-update, license, and package-lock policies.
- [x] Add a small third-party native library example with pinned version, optional linking, a typed LLIR wrapper, and platform CI.
- [x] Keep compiler, syntax, runtime, and stdlib in the existing repository while their release units remain coupled.
- [x] Evaluate the website for a standalone repository after independent CI, asset URLs, deployment ownership, and release cadence are established.
- [x] Consider an Android repository only after its API support policy and device matrix stabilize.
- [x] Audit the public Git history and ignore rules for service ports, binaries, databases, API tokens, environment files, and generated benchmark outputs before publishing any split.

### Gate 5 — Android support decision

- [ ] Add physical-device coverage for at least two Android versions and architectures that the project intends to support.
- [ ] Validate permission grant, denial, revocation, background/foreground transitions, and process recreation.
- [ ] Complete two-device Wi-Fi peer discovery, group selection, PTT send/receive, loss/reconnect, and shutdown tests with measured latency and battery.
- [ ] Decide explicitly whether Android becomes supported or remains experimental. A 5/5 score requires a support matrix and a repeatable release path.

## Current start point

The 2026-12-18 evidence includes Windows and WSL workspace test passes, ABI-focused tests with Linux sanitizers, capability-manifest consistency checks, a ten-round Linux open-loop HTTP comparison, and one API 36 physical-device probe. The Android APK probe reported ABI v1 from the cached compiler output, so it does not verify the current ABI v2 package path. Remaining blockers include broader memory/performance workloads and benchmark revision metadata, TLS reverse-proxy staging with overload and rollback checks, and two-device/API 37+ Android coverage. Do not change a score until its listed evidence is recorded.

---

# LLIR 5/5 Engineering Handoff Plan

> **For agentic workers:** Use task-by-task execution with an independent reviewer for each completed gate. Keep tasks small and preserve the user's uncommitted work. Do not commit, push, publish, deploy, or change live services unless separately instructed.

**Goal:** Bring each LLIR scorecard area to an evidence-backed 5/5 for a clearly stated supported scope, while keeping experimental and operator-owned limits visible.

**Architecture:** Keep the compiler, syntax crate, C runtime, standard library, and Android integration together while they share release contracts. Use separate workstreams for language correctness, runtime measurement, web/security staging, Android hardware, ecosystem policy, documentation, and repository boundaries. A score only changes after its acceptance evidence is checked in and independently reviewed.

**Tech Stack:** Rust workspace (`llir-syntax`, `llirc`), emitted C11, Clang/GCC strict builds, ASan/UBSan, Windows and Linux CI, Python/Go benchmark harnesses, Android NDK/Gradle/ADB, static documentation and website checks.

**Source of truth:** [Codebase scorecard](../../LLIR_CODEBASE_SCORECARD_2026-12-18.md), [5/5 maturity program](../../LLIR_5_OF_5_PROGRAM.md), [capability manifest](../../CAPABILITY_MANIFEST.json), [language compatibility matrix](../../LANGUAGE_COMPATIBILITY_MATRIX.md), and [contributor handoff](../../CODEX_HANDOFF.md).

## Scope and baseline

This handoff uses the checked-in scorecard ratings as its baseline. The latest recorded ratings are compiler/language 3, correctness 4, memory 3, performance 3, security 3, web 3, Android 2, standard library/ecosystem 3, docs/website 4, and repository boundaries 3. These are maintainer assessments, not certifications.

Evidence already recorded includes full Windows and WSL workspace passes on recent trees, strict C/sanitizer coverage, ABI v2 lifetime tests, a ten-round Linux open-loop HTTP fixture comparison, an API 36 Android probe, a capability manifest, docs consistency checks, semver/dependency policy, and a pinned FFI adapter example. The Android probe used a cached APK whose generated module reported ABI v1. The benchmark raw JSON lacks an exact source-tree revision. The real TLS reverse-proxy staging and two-device Android tests remain open.

The tracked Linux open-loop result shows LLIR below the Rust and Go fixture latencies, near the Rust fixture's RSS, and below Go/Node/Python RSS for that specific workload. This is a useful baseline. It does not establish a language-wide performance ranking or a production capacity guarantee.

## Global engineering rules

- Preserve all existing uncommitted changes and inspect the worktree before editing.
- Keep `crates/llirc/src/rt/*.c`, `rt_prelude.h`, and `runtime_fwd.h` declarations consistent. Thin and standalone builds must both compile.
- Never read an allocation header from an arbitrary pointer. Verify arena ownership first.
- Every C change must pass `-std=c11 -Wall -Wextra -Werror`. Run sanitizers on Linux and the supported Clang/Windows path where feasible.
- Run `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace -- --test-threads=4` on Windows for source changes. Run the locked equivalents on WSL/Linux for cross-platform/runtime changes.
- Benchmark optimizations with an unchanged baseline and candidate, equivalent fixtures, correctness checks, raw samples, and negative results retained. Do not accept a speedup that regresses memory, correctness, or tail latency without an explicit tradeoff decision.
- Do not put private service code, credentials, databases, binaries, or machine-local deployment state in the public repository.
- Keep production approval separate from local CI success. Record dates and environment identifiers, never secrets.

## Review focus

Each implementation task must test the relevant boundary in addition to its happy path.

1. Parser/type/codegen changes must include malformed, oversized, boundary, and compatibility cases.
2. Runtime ownership and shutdown changes must include allocation failure, stale handle, race, and cleanup cases.
3. Network changes must include slow, truncated, malformed, overloaded, and disconnected clients.
4. Security behavior must test both enabled and disabled policy paths, with explicit capability/configuration expectations.
5. Android changes must separate host simulation from physical-device evidence and identify API-level behavior.

## Workstream order

### Gate 0 — Freeze the evidence baseline

**Purpose:** make the scorecard and benchmark artifacts auditable before making performance or support claims.

**Files:** `docs/LLIR_CODEBASE_SCORECARD_2026-12-18.md`, `docs/LLIR_5_OF_5_PROGRAM.md`, `docs/CAPABILITY_MANIFEST.json`, `docs/performance/open-loop-linux-2026-12-18.json`, `scripts/benchmark_open_loop_linux.py`, `scripts/check_docs_consistency.py`, `scripts/build_llir_docs_bundle.py`.

- [ ] Add benchmark provenance fields to future run output. Capture Git HEAD, dirty-worktree state, a deterministic digest of benchmark-relevant source/fixture files, compiler and runtime versions, OS/kernel, CPU placement, and harness version. Never retroactively assign a revision to a historical run whose exact tree cannot be reconstructed.
- [ ] Make the capability manifest the generator input for capability rows in `docs/LLIR_CAPABILITY_INVENTORY.md` and website docs, or explicitly narrow the claim to validation-only if generation is not adopted.
- [ ] Separate current verification status from historical reports. Current status must link to the exact report and command that produced it.
- [ ] Run the docs bundle generator and consistency checks. Add a negative test that deliberately changes one generated status marker and confirms CI fails.

**Acceptance:** clean `--check` passes, generated status rows are derived from one source or the docs clearly state they are only cross-checked, every current benchmark has raw data and provenance, and historical data is labeled historical.

### Gate 1 — Normative language and compiler compatibility

**Purpose:** raise language foundation maturity by stabilizing what valid LLIR means and mapping it to executable contracts.

**Files:** `docs/DUAL_SOURCE_SYNTAX.md`, `docs/LANGUAGE_COMPATIBILITY_MATRIX.md`, `docs/llir-v0.2-spec.md`, new versioned v1 language reference, `crates/llir-syntax/src/parser.rs`, `crates/llir-syntax/src/lexer.rs`, `crates/llirc/src/codegen/typecheck.rs`, parser/conversion/codegen tests.

- [ ] Create a normative v1.0 language reference covering tokens, literals, identifiers, imports, expressions, statements, functions, types, control flow, errors, effects/capabilities, and `.llh` conversion guarantees.
- [ ] For each documented form, add a stable reference ID and map it to positive and negative regression tests in `LANGUAGE_COMPATIBILITY_MATRIX.md`.
- [ ] Define compatibility rules for grammar, type inference, diagnostics, standard-library APIs, and converter round trips. Specify deprecation periods and what requires a major version.
- [ ] Expand bounded fuzz/property tests to parser, formatter, importer, typechecker, and source converter. Save minimized regressions in checked-in corpora.
- [ ] Verify import cycle, root confinement, total byte/token/depth bounds, malformed UTF-8, integer boundaries, deeply nested input, and deterministic diagnostics.

**Acceptance:** the normative reference is versioned, documented forms have test links, conversion round trips are deterministic, fuzz failures are minimized and retained, and CI passes from clean Windows and Linux checkouts.

### Gate 2 — Correctness, generated C, and lifetime assurance

**Purpose:** make correctness claims traceable across generated C, runtime modules, and OS-specific behavior.

**Files:** `crates/llirc/src/codegen.rs` and submodules, `crates/llirc/src/rt/`, `runtime_fwd.h`, `rt_prelude.h`, `crates/llirc/tests/`, `.github/workflows/ci.yml`.

- [ ] Maintain the full Windows and WSL workspace suites as required CI gates, with the same source revision and recorded compiler/toolchain versions.
- [ ] Add deterministic fault injection for allocation failures, partial socket writes, TLS provider symbol absence/failure, shutdown races, SQLite failures, FFI stale handles, and filesystem errors.
- [ ] Extend sanitizer coverage over generated standalone C and thin runtime builds. Preserve `-Werror` and include both C headers in parity tests.
- [ ] Add race tests for thread slots, request shutdown, ABI borrow/release, callbacks, and worker cancellation. Tests must use barriers or bounded completion conditions rather than timing-only sleeps.
- [ ] Obtain independent review for C pointer ownership, cross-thread lifetime, dynamic library unload, and failure cleanup.

**Acceptance:** all supported CI targets pass, every fixed P1/P2 has a named regression, sanitizer jobs run in CI, and no unresolved P1/P2 remains in the declared supported scope. This is evidence for stated scope, not a proof of absence of bugs.

### Gate 3 — Memory and runtime performance

**Purpose:** reach reproducible workload-specific CPU, memory, throughput, and tail-latency budgets before accepting optimizations.

**Files:** `benchmarks/`, `scripts/benchmark_open_loop_linux.py`, `benchmarks/http/windows/`, `docs/performance/`, `crates/llirc/src/rt/`, `crates/llirc/src/codegen/analysis.rs`.

- [ ] Upgrade benchmark metadata with exact source provenance using Gate 0. Retain every sample and report warm-up, variance, generator schedule lag, dropped arrivals, errors, and incomplete work.
- [ ] Add one-CPU open-loop workloads for JSON parse/encode at small, typical, and large sizes; SQLite reads and writes; TLS; large response streaming; fresh connections; keep-alive; and mixed fast/slow traffic.
- [ ] Compare LLIR against clearly identified Rust server implementations, Go `net/http`, Node `http`, and a named Python ASGI/stdlib server. Match payloads, connection behavior, timeouts, request validation, and CPU limits. Label custom fixtures accurately.
- [ ] Measure peak RSS, retained RSS after drain, allocation count or bytes/request where instrumentable, CPU/successful request, throughput, p50/p95/p99, error rates, and checksums.
- [ ] Profile hot paths and allocation sources before changing code. For each optimization, save a baseline/candidate report and accept only if correctness is unchanged and predeclared resource/latency thresholds improve.
- [ ] Re-evaluate the requested fourfold RAM reduction on named workloads. If the evidence does not support 4x, report the achieved ratios and identify which workload prevents the target.

**Acceptance:** each published claim has raw data, reproducible commands, source provenance, machine/runtime metadata, and a stated workload. LLIR is not called faster than Rust unless comparable results show that for the named workload and budget.

### Gate 4 — Security, web deployment, and operational readiness

**Purpose:** validate the W1–W5 application behind an actual TLS proxy and make deployment recovery reproducible.

**Files:** `examples/web_htmx_starter/`, `docs/WEB_DEPLOYMENT_OPERATIONS.md`, `scripts/staging_exercise.py`, a new TLS proxy staging harness/config, `crates/llirc/src/rt/rt_ws.c`, `rt_http_client.c`, `rt_net_sql.c`, `crates/llirc/tests/security_*`.

- [ ] Keep the new TLS 1.2 fail-closed behavior and add runtime fault injection for both missing `SSL_CTX_ctrl` and a control call that returns failure. Verify TLS client and `ServeTLS` both fail closed.
- [ ] Decide and document the SSRF policy for `LLIR_BLOCK_PRIVATE_NET`. Preserve localhost/private-network use cases explicitly. Web applications must not accept arbitrary user URLs without a separate allowlist or equivalent policy.
- [ ] Stage the web starter in an isolated environment behind a maintained proxy such as Nginx or Caddy. Bind the app to loopback and use synthetic secrets and disposable data.
- [ ] Enforce and test TLS, request-body size, header/read/write timeouts, connection limits, static-root traversal rejection, forwarded-header handling, security headers, request IDs, and access/error logs.
- [ ] Run slow/trickle clients, malformed requests, overload, mixed fast/work routes, and recovery. Record response order, status/error counts, p50/p95/p99, CPU, RSS, and log behavior.
- [ ] Exercise database backup, restore, secret rotation, binary/config rollback, health/readiness checks, and restart after failure. Keep a copy of the prior executable and config inside the isolated staging boundary.
- [ ] Have a second reviewer follow the operator guide from a clean staging environment. Record proxy/app versions and sanitized results.

**Acceptance:** staging passes the exact documented matrix, restore and rollback are demonstrated, the proxy config is versioned with secrets excluded, security review has no open P1/P2 for the declared web scope, and production approval remains a separate decision by the operator.

**External dependency:** current WSL lacks Nginx/Caddy/Docker and non-interactive `sudo`. Use a provided staging machine or make an approved local proxy binary available. Do not substitute a homemade proxy and call it production proxy evidence.

### Gate 5 — Android framework support decision

**Purpose:** establish repeatable support for declared Android devices and API levels, or keep Android experimental with explicit scope.

**Files:** `templates/android/`, `crates/llirc/tests/android_*`, `std/android.llir`, `std/android/audio.llir`, `docs/ANDROID_SUPPORT_DECISION.md`, `docs/ANDROID_LOCAL_NET_CONTRACT.md`, `docs/ANDROID_AUDIO_CONTRACT.md`.

- [ ] Rebuild with the current installed compiler and verify generated module ABI v2 in the APK before installing. Record APK hash, compiler path/version, NDK, Gradle, SDK, API level, and architecture.
- [ ] Define a support matrix with at least two physical devices and two API levels, including API 37+ when that behavior is in supported scope. Add architecture coverage only where hardware/builds can be repeated.
- [ ] On devices, test permission grant, deny, revoke, partial grant, app background/foreground, Activity recreation, process death, Wi-Fi loss, hotspot transition, and service shutdown.
- [ ] Use two physical devices to test local peer discovery, channel/group selection, PTT send/receive, reconnect, loss, and shutdown with recorded latency, dropped frames, CPU, memory, and battery.
- [ ] Retest accessibility and lifecycle behavior after process recreation. Keep host contract tests, emulator tests, and physical-device observations labeled separately.
- [ ] Decide supported versus experimental based on matrix completion. If critical hardware cases remain unavailable, keep Android experimental and publish the limitation.

**Acceptance:** a reproducible API/device matrix and two-device offline communication evidence exist for every claimed support tier, the packaged ABI is v2, and CI/build/release instructions work from a clean checkout.

**External dependency:** this environment previously had one API 36 device. A second physical device and API 37+ test target are required for the full gate.

### Gate 6 — Standard library, dependencies, and external modules

**Purpose:** make the standard library and native adapters stable enough for independent users and contributors.

**Files:** `std/`, `docs/ECOSYSTEM_AND_SEMVER_POLICY.md`, `docs/LLIR_DEPENDENCY_INVENTORY.md`, `examples/ffi_pinned_adapter/`, package manifest/lock code and tests.

- [ ] Inventory each shipped or optional library with exact version, license, supported platforms, linkage mode, security-update path, and maintenance owner.
- [ ] Add module contract tests for input bounds, error behavior, optional linking, and capability gating. Include Windows and Linux builds for each supported adapter.
- [ ] Test dependency resolution and lockfile verification from clean offline and online environments. Reject path escape, malformed revisions, and content drift.
- [ ] Document how a third party authors, pins, builds, and updates an adapter without depending on LLIR private implementation details.
- [ ] Publish semver/deprecation guarantees for stable modules and mark prototype modules clearly.

**Acceptance:** every dependency has an owner and license record, adapters can be independently built and tested within the supported matrix, and package lock behavior is deterministic.

### Gate 7 — Documentation, website, and installation experience

**Purpose:** keep product claims synchronized with verified behavior and make a clean installation and recovery understandable.

**Files:** `docs/CAPABILITY_MANIFEST.json`, `docs/LLIR_CAPABILITY_INVENTORY.md`, `website/`, `.agents/skills/llir/SKILL.md`, `scripts/build_llir_docs_bundle.py`, `scripts/check_docs_consistency.py`, CI.

- [ ] Generate capability inventory and website capability rows from the manifest. Remove phrase-only duplicated status text where generated rows can replace it.
- [ ] Add automated checks for local links, generated artifact freshness, status provenance, and performance report/source-revision consistency.
- [ ] Exercise install, upgrade, uninstall, cache recovery, PATH repair, and clean build instructions from clean Windows and Linux environments.
- [ ] Run accessibility checks for keyboard navigation, contrast, heading structure, and screen-reader labels. Test narrow desktop, common desktop, and mobile widths.
- [ ] Make every benchmark page link the harness, raw data, source revision/tree hash, and fixture description. Clearly label superseded and historical results.
- [ ] Review release/docs status together before each release and keep current results separate from historical reports.

**Acceptance:** docs are generated or checked from a defined source, clean install/recovery instructions pass, the website accessibility/responsive checks are recorded, and no stale capability or release status remains.

### Gate 8 — Repository and release boundaries

**Purpose:** establish useful ownership boundaries without splitting coupled code prematurely.

**Files:** `docs/ECOSYSTEM_AND_SEMVER_POLICY.md`, repository history and ignore rules, website workflow, CI and release automation.

- [ ] Keep compiler, syntax, runtime, standard library, and language reference together while they ship and test as one unit.
- [ ] Decide whether the website merits a separate repository only when it has an independent maintainer, deploy pipeline, issue ownership, and versioned interface to compiler docs.
- [ ] Keep Android template and contracts together until support scope and release ownership stabilize.
- [ ] Audit current and historical public repository contents for service binaries, databases, secrets, personal deployment scripts, and generated machine-local outputs before any split or release.
- [ ] For any approved split, write a file mapping, history strategy, license check, redirect/link update, CI plan, release ownership, and rollback path before moving files.

**Acceptance:** each repository has an owner and release cadence, its own clean-checkout CI, dependency/license inventory, and migration/rollback record. If these needs do not exist, the correct outcome is to keep components together and document why.

## Final 5/5 sign-off

- [ ] Every scorecard area has a named owner, current evidence link, supported scope, and no unaddressed gate that contradicts a 5/5 rating.
- [ ] A reviewer who did not implement the work checks the raw benchmark methodology, security findings, Android matrix, and deployment/rollback evidence.
- [ ] Windows and Linux formatting, strict Clippy, full workspace tests, C warning/sanitizer tests, docs checks, and relevant Android build/tests pass on the release candidate tree.
- [ ] Scores are updated only after evidence is present. Any area with missing hardware, operator, or reproducibility evidence stays below 5/5.
- [ ] Release decision, artifact hashes, source revision, and known limitations are recorded. This plan itself is not production approval.

## Handoff checklist for the next engineer

1. Read this plan, the scorecard, the maturity program, and the capability manifest.
2. Inspect `git status` and preserve all existing changes. Do not assume the worktree is clean.
3. Start with Gate 0 and Gate 1 documentation/provenance tasks, then take one independent implementation task at a time.
4. Before each C runtime edit, identify both runtime assembly modes and the tests that compile each path.
5. Keep host-only, emulator, physical-device, local-staging, and production evidence distinct.
6. Run the task-specific test first, then the full Windows suite. Run the matching Linux suite after C/runtime/platform changes.
7. Update the scorecard, maturity program, docs bundle, and release notes only with the evidence generated by that exact tree.
8. Keep external actions, commits, pushes, production deployment, and device purchases outside this plan unless separately authorized.

## Estimated sequencing

This is a dependency sequence rather than a promised date. Gate 0 is a short audit/documentation task. Gates 1, 6, and 7 can proceed in parallel after source ownership is assigned. Gate 2 requires repeated benchmark runs and profiling before any optimization claim. Gate 4 depends on access to a maintained proxy and an isolated staging environment. Gate 5 depends on physical devices and API-level coverage. Gate 8 follows the ownership decisions from Gates 6 and 7. Final sign-off follows all chosen supported-scope gates.
