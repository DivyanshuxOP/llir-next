# LLIR Security, Stability, and Memory Leak Audit

**Target Repository:** LLIR source repository
**Scope:**
- `crates/llir-syntax/src/` (`lib.rs`, `ast.rs`, `lexer.rs`, `parser.rs`)
- `crates/llirc/src/` (`lib.rs`, `codegen.rs`, `main.rs`)

**Audit Date:** 2026-12-01 (current-source status review)
**Test Suite Added:** [`crates/llirc/tests/security_audit_tests.rs`](file:///d:/Projects/APP%20DEV/llir/crates/llirc/tests/security_audit_tests.rs)

---

## 1. Executive Summary

LLIR compiles S-expression scripts into native C (`crates/llirc/src/codegen.rs`) and invokes `clang` (Windows) or `gcc` (POSIX). The original audit identified compiler and emitted-binary vulnerabilities. The findings below retain that historical scope and now record source-reviewed fixes, remaining gaps, and the current verification status.

| Severity | Count | Primary Categories |
| --- | ---: | --- |
| **Critical** | 5 | Arbitrary C code injection, OS command injection (`Http`/`Exec`), stack buffer overflow (`Arr`/`Put`/`Get`), type-confusion arbitrary pointer dereference (`Write`), path traversal & key truncation (`KVSet`/`KVGet`) |
| **High** | 7 | Compiler panics on malformed ASTs, stack-overflow DoS in parser/codegen, division-by-zero / signed-overflow UB, thread handle/stack leaks & broken nested threads, socket/FD leaks & missing error checks, `Http` shell buffer truncation, type confusion in `MsgBox`/`FileRead`/`FileWrite` |
| **Medium** | 6 | Predictable temp files & overwriting user `.c` files, uninitialized `sockaddr_in` & unchecked `bind`/`listen`/`accept`, double evaluation in `Close`, Win32 GUI class re-registration & `GetMessageA` infinite loop, variable scope/redeclaration bugs, unimplemented `Read` opcode |
| **Low** | 3 | `INT32_MIN` (`-2147483648`) C type/format mismatch, negative/overflow `Sleep` UB, silent dropping of malformed `Fn` definitions & missing input size limits |

The severity table records the original audit findings. It is not a count of currently open findings; see the current-source statuses below.

### Resolved follow-ups from the 2026-12-01 network review

- WinHTTP (`g_llir_wh`), SQLite (`g_llir_s3`), OpenSSL (`g_llir_ssl`), OpenCL (`g_llir_gpu`), and the Vulkan device-count cache now use blocking platform once primitives: `InitOnceExecuteOnce` on Windows and `pthread_once` on POSIX. A strict C11 ASan+UBSan harness races 32 first callers and checks that initialization runs once; it passed on Windows and WSL. The full workspace passed 140/140 on Windows and 139/139 on Ubuntu 24.04 WSL, both with four test threads.

### Open follow-ups

- The POSIX `--fs-root` directory/ancestor concurrent-rename limitation remains documented in [`docs/CODEX_HANDOFF.md`](CODEX_HANDOFF.md); its operational acceptance is still a release gate.

The WinHTTP total-deadline issue was fixed in the current worktree: each blocking operation receives a timeout no larger than the remaining monotonic deadline, timeout setup failure aborts the request, and a Windows slow-trickle integration regression verifies bounded completion.

---

## 2. Dynamic Sanitizer Availability

Dynamic sanitizers were verified with minimal C test programs both locally on Windows and on the Ubuntu Linux test host.

| Environment | Tool / Flags | Status | Observed Verification Output |
| --- | --- | --- | --- |
| **Local Windows** | `clang` 22.1.7 (`x86_64-w64-windows-gnu`, llvm-mingw) `-fsanitize=address` | **Working** (catches heap OOB; LSan not enabled by default on Windows) | `==13292==ERROR: AddressSanitizer: heap-buffer-overflow` (`EXIT:1`) |
| **Local Windows** | `clang` 22.1.7 `-fsanitize=undefined` | **Working** | `runtime error: division by zero`, `SUMMARY: UndefinedBehaviorSanitizer: undefined-behavior` (`EXIT:-1073741676`) |
| **Ubuntu Linux test host** | `gcc` 11.4.0 (Ubuntu 22.04) `-fsanitize=address,undefined -g` | **Working** (includes ASan, UBSan, and LeakSanitizer) | `==204203==ERROR: AddressSanitizer: heap-buffer-overflow` and `==204267==ERROR: LeakSanitizer: detected memory leaks` (`64 byte(s) leaked`) |
| **Ubuntu Linux test host** | `valgrind` | **Not Installed** | `bash: line 1: valgrind: command not found` |

> [!TIP]
> For CI and local hardening verification, run emitted C code through `clang -fsanitize=address,undefined -Wall -Wextra -Werror` on Windows and `gcc -fsanitize=address,undefined -g -Wall -Wextra -Werror` on Linux to catch both memory corruption and leaks automatically.

---

## 3. Detailed Findings

### Critical Severity

#### [CRIT-01] Arbitrary C Code Injection via Unvalidated Identifiers and `Bind` IP String
- **Current source status:** Generated identifiers pass `validate_ident`, which limits names to ASCII C-compatible identifiers, rejects reserved/internal prefixes, and rejects C keywords/runtime names. String literals use `escape_c_string`; embedded NUL is rejected, and control characters use fixed-width octal escapes over their UTF-8 bytes so a following hexadecimal character cannot extend a C `\\x` escape. Constant `Bind` addresses are parsed as IPv4 and dynamic ones are checked with `inet_pton` at runtime. Regression coverage passed in the current Windows and Ubuntu workspace runs recorded below.
- **Locations:**
  - `crates/llir-syntax/src/lexer.rs:85-92`
  - `crates/llir-syntax/src/parser.rs:84`
  - `crates/llirc/src/codegen.rs:44-56` (`Fn` name & params), `125` (`Expr::Ident`), `158-161` (`Call`), `199-205` (`Set`), `215-218` (`Arr`), `464` (`Bind` IP), `474-476` (`Accept`)
- **Root Cause:** Any token without whitespace, `(`, `)`, `;`, or `"` is accepted as `Expr::Ident(s)` and interpolated verbatim into the generated C source. Furthermore, `Bind` at `codegen.rs:464` interpolates the `ConstStr` IP directly into `inet_addr("{}")` with **zero escaping**.
- **Impact:** Untrusted LLIR source (e.g., LLM-generated or user-supplied scripts) can inject arbitrary C code at compile time, bypassing any LLIR-level opcode restrictions or sandboxing. Even benign LLIR names containing `-` (e.g. `my-var`) or C keywords (`int`, `return`) break compilation or silently alter semantics.
- **Reproduction Input:**
  ```lisp
  (Set x=0,y[1] 1)
  (S)
  (B last "127.0.0.1\");puts(\"injected\");//" 8080)
  ```
- **Concrete Fix:**
  1. Enforce strict identifier validation in `codegen.rs` (`^[A-Za-z_][A-Za-z0-9_]*$`), reject C reserved keywords (`int`, `return`, `main`, etc.) and compiler-internal prefixes (`_`, `llir_`), and return `Err(CodegenError::CompileError(...))`.
  2. Escape all string literals through one shared helper (escaping `\`, `"`, `\n`, `\r`, `\t`, and rejecting/escaping embedded NUL or control characters), and validate `Bind` IP strings (e.g., `std::net::Ipv4Addr::from_str`).

---

#### [CRIT-02] OS Command Injection in `Http` and `Exec`
- **Locations:**
  - `crates/llirc/src/codegen.rs:236-259` (`Http`)
  - `crates/llirc/src/codegen.rs:295-302` (`Exec`)
- **Root Cause:**
  - `Http` formats `curl -s -X %s ... -d '%s' %s` or `curl -s %s` into `_cmd` and passes it to `system(_cmd)`. Any shell metacharacter (`$(...)`, `` `...` ``, `;`, `|`, `&`, `'`, `"`, `\n`) in `method`, `payload`, or `url` executes arbitrary shell commands. Even valid JSON payloads containing `'` break out of `'%s'`.
  - `Exec` passes any expression directly to `system(cmd)`.
  - Additionally, neither checks that arguments are strings—passing an `int` variable or integer literal causes `snprintf(..., "%s", int_val)` or `system(int_val)` (**type confusion / invalid pointer dereference**).
- **Reproduction Input:**
  ```lisp
  (Http "GET" "http://127.0.0.1/$(whoami)")
  (Http "POST" "http://127.0.0.1/api" "{\"msg\":\"it's broken\"}")
  (Set n 42)
  (Exec n)
  ```
- **Concrete Fix:**
  1. Replace `system()` in `Http` with direct `execvp` / `posix_spawn` (POSIX) or `CreateProcessA` / WinHTTP (Windows) passing `curl` arguments as an `argv` array without a shell, or validate/reject shell metacharacters and require string-typed operands.
  2. Enforce static type checking so `Http` and `Exec` reject integer expressions at compile time with `CodegenError::CompileError`.

- **Current source status:** The `Http` codegen path now calls `llir_http_exec_ex`; the runtime uses the native HTTP clients/argv-based fallback, not `system()`. The curl fallback uses `--data-raw`, preventing an HTTP body beginning with `@` from being interpreted as a local file upload. Windows WinHTTP and WinSQLite system libraries are loaded with `LOAD_LIBRARY_SEARCH_SYSTEM32`. `Exec` still intentionally calls `system()` and is classified as the `shell` capability. The CLI currently starts with `Capabilities::all()`, so callers compiling untrusted LLIR must explicitly restrict capabilities. `LLIR_BLOCK_PRIVATE_NET=1` checks resolved IPv4 and IPv6 destinations, including IPv4-mapped/NAT64/6to4 addresses and special-use ranges; within `2001::/23`, it blocks non-global space while allowing the IANA-registered globally reachable suballocations. It also checks IPv4 DNS answers to catch DNS64 synthesis of private IPv4 destinations. Sanitizer regression coverage passed in the current cross-platform workspace runs. The historical finding should not describe `Http` as shell-interpolated, while shell-enabled `Exec` remains a deliberate trust boundary.

---

#### [CRIT-03] Unchecked Stack Buffer Overflow (OOB Read/Write) and Invalid VLA in `Arr` / `Put` / `Get`
- **Current source status:** `Arr` lowers to a heap-backed runtime array with a positive-size/10,000,000-element cap. `Put` and `Get` check indices before access; malformed array operands are rejected by type inference. Runtime invalid sizes and request-arena allocation failures set `Err` and return `NULL` instead of aborting the server; `Get`/`Put` on that failed array return safely and preserve the first error. Array-size, bounds, and request-OOM recovery regressions passed in the current Windows and Ubuntu WSL workspace runs.
- **Locations:**
  - `crates/llirc/src/codegen.rs:152-156` (`Get`)
  - `crates/llirc/src/codegen.rs:213-225` (`Arr`)
  - `crates/llirc/src/codegen.rs:226-235` (`Put`)
- **Root Cause:**
  1. `Put` emits `arr[idx] = val;` and `Get` emits `arr[idx]` with **no bounds checking** (`idx < 0 || idx >= size`). Negative or over-range indices read/overwrite arbitrary stack frames (saved `rbp`/return address).
  2. `Arr` emits `int arr[size] = {0};` on the stack with no validation that `size` is positive (`size > 0`), bounded (e.g. `<= 65536`), or compile-time constant. Passing a runtime variable `(Arr a n)` emits an illegal C VLA with an initializer (`error: variable-sized object may not be initialized`), while a large constant `(Arr a 100000000)` causes immediate stack overflow.
  3. `Put`/`Get` do not check that the target identifier was declared via `Arr` (type confusion).
- **Reproduction Input:**
  ```lisp
  (Arr buf 4)
  (Put buf 100 1337)
  (P (Get buf -4))
  (Arr huge 100000000)
  ```
- **Concrete Fix:**
  1. Track array symbols and their lengths in compiler symbol metadata (`HashMap<String, usize>` or runtime `struct { int* data; size_t len; }`).
  2. Require `size > 0` and cap stack arrays (or allocate via `calloc` with cleanup), and emit explicit runtime bounds checks (`if ((unsigned)idx >= len) { fprintf(stderr, "OOB\n"); abort(); }`).

---

#### [CRIT-04] Type Confusion & Arbitrary Pointer Dereference in Socket `Write`
- **Current source status:** `(W sock payload)` requires an `Int` socket and `Str` payload and lowers to `llir_sock_write`; non-string expressions fail compilation. `test_socket_write_rejects_integer_payload` passed in both current workspace runs.
- **Locations:**
  - `crates/llirc/src/codegen.rs:484-500` (specifically lines `492-495`)
- **Root Cause:** When the second argument to `(W sock expr)` is not a `ConstStr`, `codegen.rs:494` emits:
  ```c
  send(sock, (char*)data, sizeof(data), 0);
  ```
  Because LLIR variables and expressions are `int`, casting an `int` (e.g. `42`) to `(char*)42` passes an arbitrary invalid pointer to `send()` (`EFAULT` / `SIGSEGV`), and `sizeof(data)` evaluates to `sizeof(int)` (4).
- **Reproduction Input:**
  ```lisp
  (S)
  (W last 42)
  ```
- **Concrete Fix:** Restrict `W` to string expressions (or format integer expressions into a stack buffer with `snprintf` before calling `send`), and verify `sock >= 0` and `send` return value / partial writes.

---

#### [CRIT-05] Path Traversal, Key Truncation, and Type Confusion in `KVSet` / `KVGet` (and Unsandboxed `FW` / `FR`)
- **Current source status:** KV keys are restricted by `llir_kv_valid_key` and path formatting is checked; file operands are statically type-checked. When `--fs-root` is configured, file operations use rooted containment. Without a configured root, granting the `fs` capability intentionally permits filesystem access available to the process; the CLI defaults to all capabilities, so untrusted LLIR must be compiled with restricted `--cap` and a root when filesystem access is needed. This is an explicit capability policy, not a traversal bypass.
- **Locations:**
  - `crates/llirc/src/codegen.rs:260-294` (`KVSet`, `KVGet`)
  - `crates/llirc/src/codegen.rs:318-353` (`FileWrite`, `FileRead`)
- **Root Cause:**
  1. `KVSet`/`KVGet` format `"kv_%s.dat"` into a 256-byte buffer (`char _kfname[256]`) without validating `key` or checking `snprintf` return value. Keys containing `/` or `\` or `..` (when a `kv_<dir>` directory exists) traverse directories; keys longer than 247 bytes silently truncate `.dat`, causing key collisions or writing outside `.dat` files.
  2. Passing an integer expression as `key`/`val` in `KVSet`/`KVGet` or `path`/`content` in `FW`/`FR` passes an `int` where `const char*` is expected -> **segfault / UB**.
  3. `KVGet` (`2048` bytes) and `FR` (`4096` bytes) silently truncate files larger than their fixed stack buffers and ignore `ferror` / `fputs` / `fclose` failures.
- **Reproduction Input:**
  ```lisp
  (KVSet "../../etc/passwd" "x")
  (KVSet 123 "x")
  (FR 123)
  ```
- **Concrete Fix:**
  1. Restrict `KVSet`/`KVGet` keys to safe characters (`[A-Za-z0-9_-]`, max length e.g. 128) and reject `/` `\` `..` and non-string expressions at compile time (and runtime if dynamic).
  2. Check `snprintf` return value (`n < 0 || (size_t)n >= sizeof(_kfname)`).
  3. Enforce string type checking for `FW`/`FR` operands and handle files > 4 KiB via chunked `fread` loops (or explicit error on truncation).

---

### High Severity

#### [HIGH-01] Compiler Panic (DoS) on Malformed AST Arity in `lower_expr`
- **Current source status:** Expression and statement lowering validate arity before indexing operands and return `CompileError` for malformed forms. The binary-expression, `Get`/`Call`, and statement-arity regression tests passed in both current workspace runs.
- **Locations:**
  - `crates/llirc/src/codegen.rs:132, 135, 138, 141, 144, 147, 150` (`Add`, `Sub`, `Mul`, `Div`, `Eq`, `Lt`, `Gt` index `&list[1]` and `&list[2]`)
  - `crates/llirc/src/codegen.rs:153-154` (`Get` indexes `&list[1]` and `&list[2]`)
  - `crates/llirc/src/codegen.rs:158, 163` (`Call` indexes `&list[1]` and `&list[2..]`)
- **Root Cause:** `lower_expr` only checks `if list.is_empty()` (`codegen.rs:127`) and then performs unchecked indexing on `list[1]` and `list[2]`. Any malformed expression with fewer than the required operands panics the `llirc` compiler process.
- **Note:** Meanwhile, `lower_stmt` (`codegen.rs:197-508`) silently emits `String::new()` on malformed arity for `Set`, `Arr`, `Put`, `Http`, `KVSet`, `KVGet`, `Exec`, `Print`, `FW`, `FR`, `MsgBox`, `If`, `While`, `Sleep`, `Write`, `Close`, masking syntax/semantic bugs.
- **Reproduction Input:**
  ```lisp
  (P (+))
  (P (+ 1))
  (P (Get arr))
  (Set r (Call))
  ```
- **Concrete Fix:** Change `lower_expr` and `lower_stmt` to return `Result<String, CodegenError>`, validate `list.len()` for every opcode, and return `Err(CodegenError::CompileError(...))` on arity mismatches.

---

#### [HIGH-02] Stack Overflow Crash (DoS) via Unbounded Recursion in Parser and Codegen
- **Current source status:** Parser nesting is capped at 512 and codegen recursive lowering uses `MAX_CODEGEN_DEPTH` guards. The 20,000-level nested-parentheses regression returned a parse error in both current workspace runs rather than overflowing the process stack.
- **Locations:**
  - `crates/llir-syntax/src/parser.rs:25-43` (`parse_expr` recurses on every `(`)
  - `crates/llirc/src/codegen.rs:119-173` (`lower_expr` recursive descent)
  - `crates/llirc/src/codegen.rs:398, 401, 414, 425` (`lower_stmt` recursive descent in `If`, `While`, `Loop`)
- **Root Cause:** No recursion depth bound is enforced. Deeply nested parentheses or control-flow blocks exhaust the Rust thread stack and abort the process.
- **Reproduction Input:** `((((` repeated 20,000 times followed by matching `))))`.
- **Concrete Fix:** Pass a `depth: usize` parameter to `parse_expr`, `lower_expr`, and `lower_stmt`, failing cleanly with `ParseError` / `CodegenError` when `depth > MAX_DEPTH` (e.g. `256` or `512`).

---

#### [HIGH-03] Division by Zero and Signed Integer Overflow Undefined Behavior — Implemented and Verified
- **Locations:**
  - `crates/llirc/src/codegen.rs:140-142` (`Div`)
  - `crates/llirc/src/codegen.rs:131-139` (`Add`, `Sub`, `Mul`)
- **Root Cause:** `(/ a b)` emits `(a / b)` directly with `int` arithmetic. Dividing by `0` or computing `INT32_MIN / -1` triggers hardware traps (`SIGFPE` / `0xC0000094`) and C Undefined Behavior (confirmed with local Clang UBSan). Signed addition/subtraction/multiplication overflows are also C UB.
- **Reproduction Input:**
  ```lisp
  (P (/ 10 0))
  (P (/ -2147483648 -1))
  ```
- **Concrete Fix:** Emit safe inline helper functions in the generated C preamble (e.g. `llir_div(int a, int b)` guarding `b == 0` and `(a == INT_MIN && b == -1)`, and using `int64_t` / unsigned arithmetic or overflow-checked helpers for `+`, `-`, `*`).

- **Current source status:** Integer codegen calls the runtime `llir_add`/`llir_sub`/`llir_mul`/`llir_div`/`llir_mod` helpers. Division and modulo reject zero and `INT_MIN / -1`; add/subtract/multiply use unsigned 32-bit arithmetic and map the result to `int32_t` without an out-of-range signed conversion. Floating-point division handles zero explicitly. Arithmetic sanitizer regressions passed in both current workspace runs.

---

#### [HIGH-04] Thread Resource/Handle Leaks, Premature Exit, and Broken Nested Threads
- **Locations:**
  - `crates/llirc/src/codegen.rs:35-92` (top-level `Thread` pre-scan)
  - `crates/llirc/src/codegen.rs:386-393` (`Opcode::Thread` lowering)
- **Root Cause:**
  1. **Win32 `HANDLE` leak (`codegen.rs:390`):** `CreateThread(...)` return value is discarded instead of closing with `CloseHandle` (or storing to `WaitForSingleObject`).
  2. **POSIX `pthread_t` leak (`codegen.rs:390`):** `pthread_create` creates a joinable thread that is never `pthread_join`ed or `pthread_detach`ed, leaking thread stacks and kernel descriptors on every thread exit.
  3. **Premature termination:** `main()` returns immediately without waiting for active threads, terminating background I/O mid-operation.
  4. **Broken nested threads:** The pre-scan at `codegen.rs:35-92` only inspects top-level expressions in `program.exprs`, while `lower_stmt` increments `thread_idx` for nested `Thread`s (inside `If`, `While`, `Loop`, `Fn`, or `Thread`), calling undeclared `llir_thread_N` functions or mismatched thread IDs!
- **Reproduction Input:**
  ```lisp
  (If 1 (T (Sleep 10)))
  ```
- **Concrete Fix:** Collect all `Thread` bodies recursively during a pre-scan pass assigning stable IDs, store spawned thread handles/IDs or call `pthread_detach`/`CloseHandle` (when fire-and-forget) or join at `main` exit, and check `CreateThread`/`pthread_create` failure.

- **Current source status:** Both thin and standalone code generation now emit `void` worker functions and call the runtime `llir_thread_spawn` manager. The runtime reaps completed threads, closes Windows handles, joins POSIX threads, waits at main cleanup, and records context-allocation/thread-creation failures in the LLIR error state. Standalone no longer emits references to undeclared thread-array bookkeeping. Windows legacy `Serve` also waits for all pool workers before destroying its stack-owned pool and lock, and the Linux `libcurl` function table now initializes through `pthread_once` so requests cannot observe a partial table. Shutdown and concurrent cold-initialization regressions passed in the current workspace runs.

---

#### [HIGH-05] Socket & File Descriptor Leaks and Missing Error Handling in Networking
- **Locations:**
  - `crates/llirc/src/codegen.rs:97, 115` (`WSAStartup` without `WSACleanup`)
  - `crates/llirc/src/codegen.rs:438-440` (`Socket`)
  - `crates/llirc/src/codegen.rs:469-471` (`Listen`)
  - `crates/llirc/src/codegen.rs:472-483` (`Accept`)
- **Root Cause:**
  1. Calling `(S)` overwrites `last` without closing any prior valid socket held in `last`, leaking descriptors.
  2. Neither `socket()`, `bind()`, `listen()`, nor `accept()` checks for error returns (`-1` / `INVALID_SOCKET`). In a `(Loop (A last client) ...)` server, a failed `socket`/`bind`/`accept` causes `accept(-1, ...)` to spin in a busy loop at 100% CPU.
  3. `(A last client)` overwrites `client` (or `var_name`) without closing any prior unclosed descriptor, and `main()` exits without closing `last`/`client` or calling `WSACleanup()`.
- **Reproduction Input:**
  ```lisp
  (S)
  (S) ; leaks first socket fd
  (B last "127.0.0.1" 80) ; fails if unprivileged, ignored
  (L last)
  (A last client) ; fails immediately, client == -1
  ```
- **Concrete Fix:** Check `< 0` (`INVALID_SOCKET` on Win32) on `socket`, `bind`, `listen`, `accept`; close prior valid descriptors before reassigning or track/close on error; call `WSACleanup()` on Windows shutdown.

- **Current source status:** Generated raw-socket code closes the previous socket before replacement, predeclares `Accept` targets, and closes the tracked client/listener on main exit. Raw socket create/bind/listen/accept/read/write failures now populate the LLIR error state; Bind/Listen retain their stderr diagnostics. Read arguments are checked before calling the OS, and `llir_sock_accept` sleeps for 1 ms before returning `-1` on invalid sockets or accept errors, preventing failing loops from spinning at full CPU. Raw POSIX sends use `MSG_NOSIGNAL` when available so a disconnected peer does not terminate the process. Server response I/O avoids surfacing expected peer-disconnect errors as stale handler errors. OS error details are not yet included. Cross-platform workspace regression coverage passed.

---

#### [HIGH-06] Silent Command Truncation in `Http`
- **Current source status:** HTTP no longer builds shell command strings; it uses `llir_http_exec_ex`. The shared URL parser now bounds the request-target copy and rejects paths that do not fit its fixed buffer instead of accepting a truncated path. URL fragments are removed from HTTP request targets. The C ASan/UBSan regression harness for long targets and fragment handling passed in the current workspace runs.
- **Locations:** `crates/llirc/src/codegen.rs:243-244, 250-251`
- **Root Cause:** `snprintf` writes into fixed buffers (`_cmd[4096]` or `_cmd[2048]`) and ignores the return value. Long URLs or JSON payloads are silently truncated, executing an incomplete `curl` command (possibly leaving quotes unclosed and altering shell parsing).
- **Concrete Fix:** Check `snprintf` return value (`n < 0 || (size_t)n >= sizeof(_cmd)`) or avoid shell string formatting entirely by passing `argv` directly to `execvp`/`CreateProcess`.

---

#### [HIGH-07] Type Confusion (`int` Passed as `char*`) in `MsgBox`, `FileRead`, `FileWrite`
- **Current source status:** File and message opcodes validate operand types before emitting C, including `Str` path/content operands for file operations. `test_string_opcodes_reject_integer_operands` covers `FR`, `FW`, and `Msg` and passed in both current workspace runs.
- **Locations:**
  - `crates/llirc/src/codegen.rs:318-353` (`FileWrite`, `FileRead`)
  - `crates/llirc/src/codegen.rs:354-365` (`MsgBox`)
- **Root Cause:** Operands are lowered via `lower_expr` with no type check. Passing an integer literal or `int` variable to `Msg`, `FW`, or `FR` passes an integer to `MessageBoxA`, `printf("%s", ...)`, `fopen(...)`, or `fputs(...)`, causing immediate segfault / UB.
- **Reproduction Input:**
  ```lisp
  (Msg 1 2)
  (FR 123)
  (FW "out.txt" 123)
  ```
- **Concrete Fix:** Enforce type checking in `codegen.rs` so string-taking opcodes reject non-string expressions at compile time.

---

### Medium Severity

#### [MED-01] Temporary Files & Destructive Overwrite of Existing `.c` Files — Resolved in Current Source

- **Historical locations:** `crates/llirc/src/main.rs` run-mode temporary executable creation and `crates/llirc/src/codegen.rs` compiler intermediates.
- **Current evidence:** `main.rs::create_unique_run_path` uses a PID/time/counter name, the platform-correct executable suffix, and `OpenOptions::create_new(true)`, with `TempRunGuard` cleanup. `codegen.rs::create_unique_temp_file` also uses `create_new(true)` and an RAII `TempFileGuard`; compiler C intermediates go through stdin for non-TCC compilers or a unique guarded `.c` file for TCC. Runtime cache modules and archives use the same helper.
- **Status:** The stale `out_path.with_extension("c")` overwrite/leak path and predictable run-file path described in the original audit are absent from the current source. No code change was needed for this finding.

---

#### [MED-02] `Bind` Address Validation — Resolved in Current Source

- **Current evidence:** Codegen rejects invalid constant IPv4 addresses and out-of-range constant ports, supports dynamic Str IP/Int port expressions, and generated standalone C checks dynamic port bounds. Both generated C and `llir_sock_bind` zero-initialize `sockaddr_in` and require `inet_pton(...) == 1` before binding.
- **Status:** The uninitialized address, unchecked `inet_addr`, ignored dynamic argument, and port-range findings in the historical audit are resolved.

---

#### [MED-03] Double Evaluation of Socket Expression in `Close` — Resolved in Current Source

- **Current evidence:** `Close` emits one call to `llir_sock_close(sock_expression)`. The runtime receives the resulting descriptor once and returns immediately for negative handles.
- **Status:** The double-evaluation path described in the historical audit is absent.

---

#### [MED-04] Standalone Win32 GUI Lifecycle — Resolved in Current Source

- **Current evidence:** Both thin binaries and standalone `-c` output use the shared `llir_win_create` / UI runtime instead of separate `DefWindowProcA` loops. The UI procedure handles `WM_DESTROY` with `PostQuitMessage`; `CreateWindowExA` failure returns an error; `RegisterClassA` accepts only a verified existing LLIR window class; and `GetMessageA` loops only while its result is positive.
- **Status:** The previous standalone loop could hang after window close; the generated special case has been removed. The process-wide UI class is reused when the existing window procedure matches.

---

#### [MED-05] Variable Scope Leaks, Redeclaration Errors, and Internal Name Collisions — Resolved in Current Source
- **Current evidence:** `collect_locals` validates and predeclares `Set`, `Arr`, `Accept`, and widget targets before statement lowering. `Arr` lowers to assignment into its declared runtime array object, and `Accept` assigns to the predeclared target. `c_var_name` namespaces user variables as `llir_v_<name>`; `validate_ident` rejects reserved/internal prefixes, preventing collisions with generated temporaries. Function, route, request-worker, and callback bodies build their own local scopes.
- **Status:** The original `vars`-set lowering described here is no longer present. Cross-platform workspace regression tests passed for the current worktree.

---

#### [MED-06] `Read` (`R`) and `Syscall` Opcodes Are Silent No-Ops — Resolved in Current Source
- **Current evidence:** `lower_stmt` returns `CompileError("Unsupported statement opcode ...")` for opcodes without a statement implementation. `lower_expr` similarly returns `CompileError("Unsupported or non-value expression ...")` for unsupported value opcodes. Thus parsed `Read`/`Syscall` forms fail compilation instead of being silently discarded.
- **Status:** Unsupported opcodes fail closed. Cross-platform workspace regression tests passed for the current worktree.

---

### Low Severity

#### [LOW-01] `INT32_MIN` (`-2147483648`) Literal Causes C Type Promotion / `printf` Format Mismatch — Resolved in Current Source
- **Current evidence:** `format_c_i32` emits `i32::MIN` as `(-2147483647 - 1)`.
- **Status:** The generated C expression has `int` type and avoids the out-of-range positive decimal literal.

#### [LOW-02] Negative or Overflowing `Sleep` Duration UB — Resolved in Current Source
- **Current evidence:** `llir_sleep` returns for `ms <= 0`; positive values are passed directly to Windows `Sleep` or split into seconds and nanoseconds for POSIX `nanosleep`, avoiding multiplication overflow.
- **Status:** Negative durations cannot become unsigned infinite sleeps, and large positive `int` durations do not overflow an intermediate millisecond-to-microsecond multiplication.

#### [LOW-03] Silent Dropping of Malformed `Fn` Definitions & Missing Input Size Cap — Resolved in Current Source
- **Current evidence:** Function collection rejects definitions without a body, malformed names/parameter lists, non-identifier parameters, and duplicate parameters. File parsing and `parse_with_imports` enforce one 16 MiB source-byte budget across the root and its imports; the public in-memory `parse` / `parse_with_spans` APIs reject a single input over 16 MiB before tokenizing. The lexer also stops after 262,144 tokens cumulatively across the root and distinct imports to bound AST expansion. The no-span `parse()` API does not allocate a temporary `SpanNode` tree. Files are read through a bounded reader with a one-byte overflow probe, so metadata races cannot bypass the file limit.
- **Status:** The byte and token caps apply cumulatively to distinct imported files; duplicate imports are skipped and do not consume either budget twice. Direct and imported source-limit regression coverage passed in the current Windows and Ubuntu workspace runs.

---

## 4. Verification Status

- New test suite: [`crates/llirc/tests/security_audit_tests.rs`](file:///d:/Projects/APP%20DEV/llir/crates/llirc/tests/security_audit_tests.rs).
- The current v1.0 worktree was verified on 2026-12-01 with `cargo test --workspace --locked -- --test-threads=4`: Windows **140/140** and Ubuntu 24.04 WSL **139/139**. The suites include strict-warning and ASan+UBSan C harnesses where configured; see [`docs/CODEX_HANDOFF.md`](CODEX_HANDOFF.md) for the full snapshot and remaining release gates.
- The `Resolved in Current Source` labels above describe the reviewed fixes. Cross-platform regression coverage passed in the workspace runs listed above; hosted CI and long-duration soak/benchmark gates remain pending.
- LOW-03's bounded source loading and regression coverage passed in both workspace runs.
