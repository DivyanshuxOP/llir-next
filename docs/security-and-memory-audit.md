# LLIR Security, Stability, and Memory Leak Audit

**Target Repository:** `d:\Projects\APP DEV\llir`  
**Scope:**
- `crates/llir-syntax/src/` (`lib.rs`, `ast.rs`, `lexer.rs`, `parser.rs`)
- `crates/llirc/src/` (`lib.rs`, `codegen.rs`, `main.rs`)

**Audit Date:** 2026-11-29  
**Test Suite Added:** [`crates/llirc/tests/security_audit_tests.rs`](file:///d:/Projects/APP%20DEV/llir/crates/llirc/tests/security_audit_tests.rs)

---

## 1. Executive Summary

LLIR compiles S-expression scripts into native C (`crates/llirc/src/codegen.rs`) and invokes `clang` (Windows) or `gcc` (POSIX). Because `codegen.rs` lowers AST nodes via direct string interpolation with minimal arity, type, identifier, bounds, or resource-lifetime checks, both the **compiler itself** and the **emitted C binaries** exhibit severe security vulnerabilities, crash vectors, undefined behavior (UB), and resource leaks.

| Severity | Count | Primary Categories |
| --- | ---: | --- |
| **Critical** | 5 | Arbitrary C code injection, OS command injection (`Http`/`Exec`), stack buffer overflow (`Arr`/`Put`/`Get`), type-confusion arbitrary pointer dereference (`Write`), path traversal & key truncation (`KVSet`/`KVGet`) |
| **High** | 7 | Compiler panics on malformed ASTs, stack-overflow DoS in parser/codegen, division-by-zero / signed-overflow UB, thread handle/stack leaks & broken nested threads, socket/FD leaks & missing error checks, `Http` shell buffer truncation, type confusion in `MsgBox`/`FileRead`/`FileWrite` |
| **Medium** | 6 | Predictable temp files & overwriting user `.c` files, uninitialized `sockaddr_in` & unchecked `bind`/`listen`/`accept`, double evaluation in `Close`, Win32 GUI class re-registration & `GetMessageA` infinite loop, variable scope/redeclaration bugs, unimplemented `Read` opcode |
| **Low** | 3 | `INT32_MIN` (`-2147483648`) C type/format mismatch, negative/overflow `Sleep` UB, silent dropping of malformed `Fn` definitions & missing input size limits |

---

## 2. Dynamic Sanitizer Availability

Dynamic sanitizers were verified with minimal C test programs both locally on Windows and on the remote Linux VPS `dzai`.

| Environment | Tool / Flags | Status | Observed Verification Output |
| --- | --- | --- | --- |
| **Local Windows** | `clang` 22.1.7 (`x86_64-w64-windows-gnu`, llvm-mingw) `-fsanitize=address` | **Working** (catches heap OOB; LSan not enabled by default on Windows) | `==13292==ERROR: AddressSanitizer: heap-buffer-overflow` (`EXIT:1`) |
| **Local Windows** | `clang` 22.1.7 `-fsanitize=undefined` | **Working** | `runtime error: division by zero`, `SUMMARY: UndefinedBehaviorSanitizer: undefined-behavior` (`EXIT:-1073741676`) |
| **Linux VPS `dzai`** | `gcc` 11.4.0 (Ubuntu 22.04) `-fsanitize=address,undefined -g` | **Working** (includes ASan, UBSan, and LeakSanitizer) | `==204203==ERROR: AddressSanitizer: heap-buffer-overflow` and `==204267==ERROR: LeakSanitizer: detected memory leaks` (`64 byte(s) leaked`) |
| **Linux VPS `dzai`** | `valgrind` | **Not Installed** | `bash: line 1: valgrind: command not found` |

> [!TIP]
> For CI and local hardening verification, run emitted C code through `clang -fsanitize=address,undefined -Wall -Wextra -Werror` on Windows and `gcc -fsanitize=address,undefined -g -Wall -Wextra -Werror` on Linux (`dzai`) to catch both memory corruption and leaks automatically.

---

## 3. Detailed Findings

### Critical Severity

#### [CRIT-01] Arbitrary C Code Injection via Unvalidated Identifiers and `Bind` IP String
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

---

#### [CRIT-03] Unchecked Stack Buffer Overflow (OOB Read/Write) and Invalid VLA in `Arr` / `Put` / `Get`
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
- **Locations:**
  - `crates/llir-syntax/src/parser.rs:25-43` (`parse_expr` recurses on every `(`)
  - `crates/llirc/src/codegen.rs:119-173` (`lower_expr` recursive descent)
  - `crates/llirc/src/codegen.rs:398, 401, 414, 425` (`lower_stmt` recursive descent in `If`, `While`, `Loop`)
- **Root Cause:** No recursion depth bound is enforced. Deeply nested parentheses or control-flow blocks exhaust the Rust thread stack and abort the process.
- **Reproduction Input:** `((((` repeated 20,000 times followed by matching `))))`.
- **Concrete Fix:** Pass a `depth: usize` parameter to `parse_expr`, `lower_expr`, and `lower_stmt`, failing cleanly with `ParseError` / `CodegenError` when `depth > MAX_DEPTH` (e.g. `256` or `512`).

---

#### [HIGH-03] Division by Zero and Signed Integer Overflow Undefined Behavior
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

---

#### [HIGH-06] Silent Command Truncation in `Http`
- **Locations:** `crates/llirc/src/codegen.rs:243-244, 250-251`
- **Root Cause:** `snprintf` writes into fixed buffers (`_cmd[4096]` or `_cmd[2048]`) and ignores the return value. Long URLs or JSON payloads are silently truncated, executing an incomplete `curl` command (possibly leaving quotes unclosed and altering shell parsing).
- **Concrete Fix:** Check `snprintf` return value (`n < 0 || (size_t)n >= sizeof(_cmd)`) or avoid shell string formatting entirely by passing `argv` directly to `execvp`/`CreateProcess`.

---

#### [HIGH-07] Type Confusion (`int` Passed as `char*`) in `MsgBox`, `FileRead`, `FileWrite`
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

#### [MED-01] Predictable Temp Files & Destructive Overwrite of Existing `.c` Files
- **Locations:**
  - `crates/llirc/src/main.rs:77-86` (`llir_run_{nanos}.exe` in `env::temp_dir()`)
  - `crates/llirc/src/codegen.rs:523-524, 540-541` (`temp_c = out_path.with_extension("c")`)
- **Root Cause:**
  1. `compile_to_binary` writes to `out_path.with_extension("c")` and deletes it afterwards (`codegen.rs:541`). If a user compiles `app.llir` to `app.exe` in a directory that already contains `app.c`, **`app.c` is silently overwritten and deleted**!
  2. If `cmd.output()?` fails at line `540` (e.g., `clang`/`gcc` missing), `temp_c` is leaked on disk.
  3. `llirc run` places `llir_run_{nanos}.exe` in shared `/tmp` (`env::temp_dir()`) using a predictable timestamp name without exclusive creation (`create_new(true)`), enabling symlink/TOCTOU race attacks on multi-user POSIX systems (and erroneously uses `.exe` on Linux).
- **Concrete Fix:** Create an exclusive private temporary directory (e.g., `tempfile::TempDir` or `OpenOptions::create_new(true)` with CSPRNG/PID+counter) for both intermediate `.c` files and `llirc run` binaries, and use an RAII drop guard to clean up even on error.

---

#### [MED-02] Uninitialized `sockaddr_in`, Unchecked `inet_addr`, & Silently Ignored Non-Literal `Bind` Args
- **Locations:** `crates/llirc/src/codegen.rs:441-468`
- **Root Cause:**
  1. `struct sockaddr_in addr;` (`codegen.rs:461`) is not zero-initialized (`sin_zero` contains uninitialized stack memory).
  2. `inet_addr()` (`codegen.rs:464`) treats invalid IP strings as `INADDR_NONE` (`255.255.255.255`) without error checking.
  3. Non-constant `ip` or `port` expressions (e.g., `(B last port_var)`) are **silently ignored** and replaced with `"0.0.0.0"` and `8888` (`codegen.rs:446, 455`)! `port` is also not validated for `1..=65535` (or `0..=65535`).
- **Concrete Fix:** Zero-initialize `struct sockaddr_in addr = {0};`, use `inet_pton` and check `== 1`, support or explicitly reject non-constant IP/port arguments, and validate `0 <= port <= 65535`.

---

#### [MED-03] Double Evaluation of Socket Expression in `Close`
- **Locations:** `crates/llirc/src/codegen.rs:501-508`
- **Root Cause:** `codegen.rs:504` embeds `{}` (`sock`) twice (`shutdown(sock, ...); closesocket(sock);`). If `sock` has side effects (e.g., `(C (Call get_next_fd))`), it is evaluated twice, operating on two different descriptors. Also does not guard `sock >= 0`.
- **Concrete Fix:** Bind to a temporary local: `int _s = (sock); if (_s >= 0) { shutdown(_s, ...); close(_s); }`.

---

#### [MED-04] Win32 GUI `RegisterClassA` Re-Registration, Null `HWND`, & `GetMessageA` Infinite Loop
- **Locations:** `crates/llirc/src/codegen.rs:366-385`
- **Root Cause:**
  1. `RegisterClassA` failure is ignored (fails on second `Win` call) and `UnregisterClassA` is never called.
  2. `_hwnd` (`CreateWindowExA`) is never checked for `NULL`; if window creation fails, `GetMessageA` hangs forever.
  3. `while (GetMessageA(&_msg, NULL, 0, 0))` loops infinitely if `GetMessageA` returns `-1` on error (`while (GetMessageA(...) > 0)` is required).
- **Concrete Fix:** Check `_hwnd != NULL`, use `while ((_ret = GetMessageA(&_msg, NULL, 0, 0)) > 0)`, and register a unique class or ignore `ERROR_CLASS_ALREADY_EXISTS` cleanly.

---

#### [MED-05] Variable Scope Leaks, Redeclaration Errors, and Internal Name Collisions
- **Locations:**
  - `crates/llirc/src/codegen.rs:197-225` (`Set`, `Arr`)
  - `crates/llirc/src/codegen.rs:394-429` (`If`, `While`, `Loop`)
  - `crates/llirc/src/codegen.rs:472-483` (`Accept`)
- **Root Cause:**
  1. `vars: &mut HashSet<String>` is shared linearly across `If`/`Else`/`While` blocks. `(If 1 (Set x 1) (Set x 2))` emits `int x = 1;` inside the `if` block and `x = 2;` in the `else` block -> C compile error (`undeclared identifier 'x'`).
  2. `Arr` unconditionally emits `int arr[size] = {0};` even if `arr` is already in `vars` -> C redefinition error.
  3. `Accept` inserts `var_name` into `vars` without emitting `int var_name = ...;` -> C undeclared identifier error if `var_name` wasn't previously `Set`.
  4. User variables named `_cmd`, `_kfname`, `_kf`, `_f`, `_buf`, `_n`, `addr`, `_msg`, `last`, `client` collide with codegen temporaries.
- **Concrete Fix:** Maintain scoped variable tables (pre-declare block/function locals or track per-C-block scopes) and namespace user identifiers (e.g., `llir_v_<name>`) so they can never shadow or collide with C keywords or runtime temporaries.

---

#### [MED-06] `Read` (`R`) and `Syscall` Opcodes Are Silent No-Ops
- **Locations:**
  - `crates/llir-syntax/src/ast.rs:9, 65`
  - `crates/llir-syntax/src/parser.rs:54`
  - `crates/llirc/src/codegen.rs:509`
- **Root Cause:** `(R ...)` is lexed and parsed into `Opcode::Read`, but `codegen.rs` has no `Opcode::Read` arm, silently dropping it to `String::new()`. `Opcode::Syscall(u32)` is similarly unimplemented.
- **Concrete Fix:** Implement `Opcode::Read` safely (bounded `recv` into an explicit buffer) or return `Err(CodegenError::CompileError("Unsupported opcode"))` instead of silently emitting nothing.

---

### Low Severity

#### [LOW-01] `INT32_MIN` (`-2147483648`) Literal Causes C Type Promotion / `printf` Format Mismatch
- **Locations:** `crates/llir-syntax/src/lexer.rs:71-83`, `crates/llirc/src/codegen.rs:121, 311`
- **Root Cause:** `i32::MIN` is emitted verbatim as `-2147483648`. In C, decimal literal `2147483648` exceeds `INT_MAX` and takes type `long` (LP64) or `long long` (Windows LLP64), causing `printf("%d\n", -2147483648)` to violate `%d` (`int`) format expectations (UB).
- **Concrete Fix:** Emit `i32::MIN` as `(-2147483647 - 1)` (matching `<limits.h>` `INT_MIN`).

#### [LOW-02] Negative or Overflowing `Sleep` Duration UB
- **Locations:** `crates/llirc/src/codegen.rs:430-437`
- **Root Cause:** `usleep((ms) * 1000)` overflows signed `int` for `ms > 2147483` (C UB) and wraps negative `ms` to huge unsigned values; on Windows `Sleep((DWORD)-1)` (`INFINITE`) hangs the thread permanently.
- **Concrete Fix:** Clamp/validate `ms >= 0` and use `nanosleep` on POSIX (`tv_sec = ms / 1000`, `tv_nsec = (ms % 1000) * 1000000L`).

#### [LOW-03] Silent Dropping of Malformed `Fn` Definitions & Missing Input Size Cap
- **Locations:** `crates/llirc/src/codegen.rs:43-57`, `crates/llirc/src/main.rs:101`
- **Root Cause:** `(Fn f ())` with empty body (`list.len() <= 3`) or non-ident params are silently dropped instead of returning an error, and duplicate param names cause raw C errors. `main.rs` reads arbitrarily large files into memory with no size bound.
- **Concrete Fix:** Validate `Fn` structure, parameter uniqueness, and return `CodegenError::CompileError` on malformed definitions.

---

## 4. Verification Status

- New test suite: [`crates/llirc/tests/security_audit_tests.rs`](file:///d:/Projects/APP%20DEV/llir/crates/llirc/tests/security_audit_tests.rs)
- Active tests verify existing safe behavior (e.g., lexer rejecting integer overflow / unterminated strings, `Print` escaping `%s` safely).
- Tests covering unfixed findings are marked `#[ignore = "Pending security hardening: <reason>"]` so `cargo test --workspace` continues to pass cleanly until the hardening phase resolves each item.
