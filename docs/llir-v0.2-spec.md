# LLIR v0.2 Language & Parity Specification

> Historical draft. For the current contract-to-test map, see [Language compatibility and regression matrix](LANGUAGE_COMPATIBILITY_MATRIX.md). This draft is not a complete normative reference for v1.0.0.

**Date:** 2026-11-29  
**Status:** Draft Specification  
**Target Compatibility:** 100% backwards-compatible superset of LLIR v0.1

---

## 1. Overview & Motivation

LLIR v0.1 proved sub-15 KB native binary compilation and ultra-dense raw TCP socket loops via S-expression opcodes. However, real-world backend services and automation jobs require:

1. **Dynamic UTF-8 Strings** (concatenation, slicing, splitting, URL-encoding, int/float conversion) without manual fixed-byte buffers.
2. **Growable Collections** (`Vec` and `Map`) with bounds-checked access and compact literal forms.
3. **Structured JSON Parsing & Serialization** with dot-path extraction and RFC 8259 escaping.
4. **Embedded Parameterized SQLite** with connection pooling, `last_insert_rowid`, and SQL-injection-safe `?` parameter binding.
5. **Declarative HTTP Server & Routing** (`Serve`, `Route`, `ReqMethod`, `ReqPath`, `ReqQuery`, `ReqBody`, `ReqHeader`, `Resp`) alongside header-aware HTTP/HTTPS client requests.
6. **Deterministic Memory Safety** via explicit linear bump arenas, scoped arenas, per-request automatic arena reset, and panic-free bounds semantics.

LLIR v0.2 preserves all v0.1 opcodes (`Fn`, `Call`, `While`, `Loop`, `If`, `Sleep`, `Ret`, `Arr`, `Put`, `Get`, `Exec`, `Msg`, `Win`, `FW`, `FR`, `S`, `B`, `L`, `A`, `W`, `R`, `C`, `T`, `Http`, `KVSet`, `KVGet`, `Set`, `+`, `-`, `*`, `/`, `==`, `<`, `>`, `P`) while extending the language for feature coverage for common native and web-service workloads.

---

## 2. Lexical Rules & Value Model

### 2.1 Lexical Extensions (from v0.1)
- **S-Expressions**: `(Opcode arg1 arg2 ...)`, whitespace-independent, `;` line comments.
- **Integers**: Signed 64-bit integers (`i64`), widened from v0.1 `i32` to represent Unix timestamps, byte counts, and SQLite row IDs without overflow.
- **String Literals**: `"..."` supporting `\n`, `\r`, `\t`, `\"`, `\\`.

### 2.2 Runtime Value Types (`Val`)
All v0.2 dynamic values share a uniform tagged 64-bit representation (with Cranelift lowering unboxed `i64`/`f64` fast paths where statically known):

| Tag | Representation | Truthiness | Zero/Empty Sentinel |
| :--- | :--- | :--- | :--- |
| `Int` | Signed 64-bit integer (`i64`) | `0` is falsy; non-zero is truthy | `0` |
| `Flt` | IEEE-754 double (`f64`) | `0.0` is falsy; non-zero is truthy | `0.0` |
| `Str` | Arena-allocated `(ptr, len)` UTF-8 slice | `""` is falsy; non-empty is truthy | `""` |
| `Vec` | Arena-backed growable array of `Val` | Always truthy (check `(VLen v)` for emptiness) | Empty `Vec` |
| `Map` | Arena-backed insertion-ordered `Str -> Val` map | Always truthy (check `(VLen (MKeys m))` for emptiness) | Empty `Map` |
| `Nil` | Absent / out-of-bounds sentinel | Falsy | `Nil` (coerces to `0` / `0.0` / `""` when read as scalar) |

---

## 3. Complete v0.2 Opcode Reference

### 3.1 Dynamic Strings
All string results are allocated in the currently active arena. Strings are immutable UTF-8 slices.

| Opcode | Signature | Semantics & Return Value | `o200k_base` Notes |
| :--- | :--- | :--- | :--- |
| `Cat` | `(Cat a b ...)` | Concatenates 2 or more `Str` values (auto-coercing `Nil` to `""`). Returns new `Str`. | Variadic avoids nested `(Cat ... (Cat ...))` |
| `Len` | `(Len s)` | Returns UTF-8 byte length (`Int`) of `s` (or `0` if `Nil`). | 4 tokens for `(Len s)` |
| `EqS` | `(EqS a b)` | Returns `1` if `a` and `b` are byte-identical strings, else `0`. | Safe against `Nil` |
| `EqSCT` | `(EqSCT a b)` | Constant-time content comparison for equal-length `Str` values; length is public and a mismatch returns `0`. Use fixed-length values for digest/MAC checks. | Requires `Str` operands |
| `Has` | `(Has s sub)` | Returns `1` if `sub` is a substring of `s`, else `0`. | Returns `1` when `sub` is `""` |
| `Str` | `(Str n)` | Formats `Int`, `Flt`, or `Str` into a decimal `Str` (`Nil` -> `""`). | 3 tokens for `(Str n)` |
| `Int` | `(Int s)` | Parses decimal `Str` (or truncates `Flt`) to `i64`. Returns `0` and sets `(Err)` on invalid input. | Clamps/errors cleanly |
| `Flt` | `(Flt s)` | Parses `Str` (or promotes `Int`) to `f64`. Returns `0.0` and sets `(Err)` on invalid input. | Used for metrics & `/proc/loadavg` |
| `Sub` | `(Sub s start len)` | Bounds-safe substring starting at byte `start` for up to `len` bytes. Clamped to `[0, Len(s)]`; negative `start`/`len` returns `""` and sets `(Err)`. | Never panics on OOB |
| `Split` | `(Split s sep)` | Splits `s` on exact delimiter `sep`, returning a `Vec` of `Str`. | Preserves empty fields for path splitting |
| `Words` | `(Words s)` | Splits `s` on runs of ASCII whitespace (`' '`, `'\t'`, `'\r'`, `'\n'`), returning a `Vec` of non-empty `Str`. | Ideal for `/proc/meminfo`, `df`, `/proc/loadavg` |
| `Starts` | `(Starts s prefix)` | Returns `1` if `s` starts with `prefix`, else `0`. | Replaces regex prefix matching |
| `Trim` | `(Trim s)` | Strips leading and trailing ASCII whitespace, returning new `Str`. | Zero-copy slice when possible |
| `UrlEnc` | `(UrlEnc s)` | RFC 3986 percent-encodes `s` for URL query parameters. | Safe for spaces/unicode |
| `B64Enc` | `(B64Enc text)` | Encodes the UTF-8 bytes of `text` using padded RFC 4648 Base64 with the standard alphabet. Returns `Str`. |
| `B64Dec` | `(B64Dec base64)` | Strictly decodes canonical padded RFC 4648 Base64 as NUL-free UTF-8 text. Returns `""` and sets `(Err)` for malformed Base64, embedded NUL, or invalid UTF-8; success clears `(Err)`. |

### 3.2 Vectors & Maps
Collections allocate their backing storage inside the active arena and preserve insertion order.

| Opcode | Signature | Semantics & Return Value |
| :--- | :--- | :--- |
| `Vec` | `(Vec name)` | Allocates a new empty `Vec`, binds it to variable `name`, and returns it. |
| `V` | `(V val...)` | Literal constructor: allocates an anonymous `Vec` containing 0 or more `val...` elements. |
| `Push` | `(Push v val...)` | Appends 1 or more `val...` elements to `Vec` `v`. Returns new `VLen`. |
| `VGet` | `(VGet v i)` | Bounds-safe read at index `i`. Returns `Nil` and sets `(Err)` if `i < 0` or `i >= VLen(v)`. |
| `VSet` | `(VSet v i val)` | Bounds-safe overwrite at index `i`. Safe no-op and sets `(Err)` if out of bounds. |
| `VLen` | `(VLen v)` | Returns number of elements in `Vec` `v` (`0` if `Nil`). |
| `Each` | `(Each col item body...)` | Iterates over each element of `Vec` `col` (or each key of `Map` `col`), binding `item` in each iteration and executing `body...`. |
| `Map` | `(Map name)` | Allocates a new empty insertion-ordered `Map`, binds it to `name`, and returns it. |
| `M` | `(M k1 v1 ...)` | Literal constructor: allocates an anonymous `Map` from 0 or more `key val` pairs. |
| `MSet` | `(MSet m k1 v1 ...)` | Inserts/updates 1 or more `k v` string-keyed entries in `Map` `m`. Returns `m`. |
| `MGet` | `(MGet m k)` | Looks up string key `k` in `Map` `m`. Returns `Nil` if absent (does not set error). |
| `MHas` | `(MHas m k)` | Returns `1` if key `k` is present in `Map` `m`, else `0`. |
| `MKeys` | `(MKeys m)` | Returns a `Vec` of all keys in `Map` `m` in insertion order. |

### 3.3 JSON (Zero-Reflection Streaming Parser & Encoder)

| Opcode | Signature | Semantics & Return Value |
| :--- | :--- | :--- |
| `JGet` | `(JGet json key)` | Extracts a field from a JSON `Str`, decoded `Map`, or `Vec` using a single key or dot-separated path (e.g. `"_embedded.nextepisode.airstamp"`). Returns `Nil` if missing; sets `(Err)` if `json` is malformed JSON text. |
| `JDec` | `(JDec str)` | Parses a JSON `Str` into native LLIR values (`Map`, `Vec`, `Str`, `Int`, `Flt`, `Nil`; JSON booleans decode to `1`/`0`). Returns `Nil` and sets `(Err)` on syntax error. |
| `JEnc` | `(JEnc val)` | Serializes `Map`, `Vec`, `Str`, `Int`, `Flt`, or `Nil` to a compact RFC 8259 JSON `Str` with full string escaping. |

### 3.4 SQLite (Embedded Parameterized Engine)
Connections are pooled by `db_path` and guarded by a per-database mutex for safe multi-threaded access inside `(Serve ...)`.

| Opcode | Signature | Semantics & Return Value |
| :--- | :--- | :--- |
| `SQL` | `(SQL db_path query)` | Opens/reuses pooled SQLite connection at `db_path` and executes non-parameterized SQL/DDL (supports multi-statement schema init). Returns `0` on success, `-1` and sets `(Err)` on failure. |
| `SQLExec` | `(SQLExec db query args...)` | Prepares `query` and binds `?` placeholders safely via `sqlite3_bind_*`. Accepts variadic scalar `args...` or a single `Vec` unpacked as parameters. For `SELECT`/`RETURNING`, returns a `Vec` of `Map` rows. For `INSERT`/`UPDATE`/`DELETE`, returns integer `sqlite3_changes`. Sets `(Err)` on failure. |
| `SQLId` | `(SQLId db)` | Returns `sqlite3_last_insert_rowid` (`i64`) from the most recent `INSERT` on `db`. |

### 3.5 HTTP Server, Routing & Client

| Opcode | Signature | Semantics & Return Value |
| :--- | :--- | :--- |
| `Serve` | `(Serve port handler...)` | Binds `127.0.0.1:<port>` (or `"host:port"` if `Str`), accepts HTTP/1.1 requests concurrently, binds `req` (and `last`) to the request context, executes `handler...` inside a **per-request arena**, and auto-resets that arena once the request finishes. |
| `Route` | `(Route method pattern body...)` | Declarative route matcher valid inside `Serve`. Matches `method` (`"GET"`, `"POST"`, `"DELETE"`, `"PUT"`, `"*"`) and `pattern` (exact path or `:name` parameter captures such as `"/notes/:id"` or `"/kv/:key"`). On match, executes `body...` and short-circuits remaining handlers. |
| `Param` | `(Param name)` | Returns URL-decoded captured `:name` path parameter from the active `Route`, or `""`. |
| `ReqMethod` | `(ReqMethod)` | Returns current request HTTP method (`"GET"`, `"POST"`, etc.). |
| `ReqPath` | `(ReqPath)` | Returns current request URL path without query string (e.g. `"/notes/42"`). |
| `ReqQuery` | `(ReqQuery name)` | Returns URL-decoded query string parameter `name` (e.g. `?search=...`), or `""` if absent. |
| `ReqBody` | `(ReqBody)` | Returns raw HTTP request body `Str`. |
| `ReqHeader` | `(ReqHeader name)` | Case-insensitive lookup of request header `name` (e.g. `"X-API-Key"`), returning `""` if absent. |
| `Resp` | `(Resp sock status content_type body)` | Sends HTTP/1.1 response with `status` code, `Content-Type`, `Content-Length`, `Connection: close`, and `body` over `sock` (`req` or `last`), marking the request complete. |
| `Http` | `(Http method url body [headers...])` | Extends v0.1 `(Http m u b)` with optional header strings (e.g. `"Content-Type: application/json"`). Performs HTTP/HTTPS request and returns response body `Str` (sets `(HttpStatus)` and `(Err)` on transport failure). |
| `HttpStatus` | `(HttpStatus)` | Returns integer HTTP status code from the last `(Http ...)` call (`0` on connection/TLS failure). |

### 3.6 OS, Environment, Shell & Time

| Opcode | Signature | Semantics & Return Value |
| :--- | :--- | :--- |
| `Env` | `(Env name default)` | Reads OS environment variable `name`; returns `default` if unset or empty. |
| `Sh` | `(Sh cmd)` | Spawns system shell command and returns captured stdout `Str`. Sets `(Err)` if spawn fails or exit code is non-zero. |
| `Now` | `(Now)` | Returns current UTC ISO-8601 timestamp `Str` (`YYYY-MM-DDTHH:MM:SSZ`). |
| `Epoch` | `(Epoch)` | Returns current UTC Unix epoch seconds (`i64`). |
| `TParse` | `(TParse iso)` | Parses ISO-8601 timestamp (supporting `Z` and `+HH:MM` offsets) to UTC Unix epoch seconds (`i64`). Returns `0` and sets `(Err)` on failure. |
| `TFmt` | `(TFmt epoch offset_sec fmt)` | Formats `epoch + offset_sec` (e.g. `19800` for IST `+05:30`) using `strftime`-compatible `fmt`. |

### 3.7 Control Flow, Logic & Math Extensions

| Opcode | Signature | Semantics & Return Value |
| :--- | :--- | :--- |
| `Do` | `(Do expr...)` | Evaluates 1 or more expressions sequentially, returning the value of the last expression. |
| `If` | `(If cond then [else])` | Conditional branch. In v0.2, `else` is optional (defaults to `0`). |
| `And` | `(And a b ...)` | Short-circuiting logical AND: returns first falsy operand, or last operand if all truthy. |
| `Or` | `(Or a b ...)` | Short-circuiting logical OR: returns first truthy operand, or last operand (enables concise fallback chains). |
| `Not` | `(Not a)` | Returns `1` if `a` is falsy (`0`, `0.0`, `""`, `Nil`), else `0`. |
| `!=` | `(!= a b)` | Numeric inequality (`1` if `a != b`, else `0`). |
| `<=` | `(<= a b)` | Less-than-or-equal comparison. |
| `>=` | `(>= a b)` | Greater-than-or-equal comparison. |
| `%` | `(% a b)` | Integer modulo. `% a 0` returns `0` and sets `(Err)` instead of trapping. |
| `Round` | `(Round x digits)` | Rounds numeric `x` to `digits` decimal places (returns `Int` when `digits == 0`, `Flt` when `digits > 0`). |

---

## 4. Error Handling, Bounds Safety & Explicit Arena Cleanup

LLIR v0.2 maintains **zero garbage collection** and **zero runtime exceptions** while guaranteeing memory safety across all string, collection, JSON, SQL, and HTTP primitives.

### 4.1 Safe Bounds Semantics
Every memory, collection, string, and arithmetic boundary is checked at runtime:

| Operation | Out-of-Bounds / Invalid Condition | Safe Runtime Behavior |
| :--- | :--- | :--- |
| `(VGet v i)` / `(Get arr i)` | `i < 0` or `i >= len` | Returns `Nil` (or `0` for raw `Arr`) and sets `(Err)` |
| `(VSet v i x)` / `(Put arr i x)` | `i < 0` or `i >= len` | Safe no-op and sets `(Err)` |
| `(Sub s start len)` | `start < 0`, `len < 0`, or `start >= Len(s)` | Clamped to `[0, Len(s)]`; negative bounds return `""` and set `(Err)` |
| `(MGet m k)` / `(JGet j k)` | Missing key or path | Returns `Nil` (no crash, no panic) |
| `(/ a 0)` / `(% a 0)` | Divisor is zero | Returns `0` and sets `(Err)` instead of `SIGFPE` |
| `(Int s)` / `(Flt s)` / `(TParse s)` | Unparseable input | Returns `0` / `0.0` and sets `(Err)` |
| `(JDec s)` | Malformed JSON | Returns `Nil` and sets `(Err)` |

### 4.2 Error Register (`Err` / `ErrClr`)
- `(Err)`: Returns `""` (falsy) if the last fallible operation succeeded, or a non-empty error `Str` (truthy) if it failed.
- `(ErrClr)`: Explicitly clears the thread-local error register. Successful fallible operations also reset `(Err)` to `""` automatically.

### 4.3 Explicit Arena Cleanup (`Arena`, `AReset`, `AFree`, `Scope`)
All dynamic strings, `Vec`s, `Map`s, JSON trees, and SQLite result sets allocate via O(1) pointer-bump from the active **Linear Bump Arena**:

| Opcode | Signature | Semantics |
| :--- | :--- | :--- |
| `Arena` | `(Arena name)` | Creates (if absent) and activates named bump arena `name`. |
| `AReset` | `(AReset name)` | O(1) bulk-frees all allocations inside `name` by resetting its bump offset to `0`, keeping backing pages mapped for fast reuse in loops. |
| `AFree` | `(AFree name)` | Destroys arena `name` and returns all backing OS pages via `munmap`/`VirtualFree`. |
| `Scope` | `(Scope body...)` | Pushes an anonymous lexical bump arena for `body...` and automatically resets/releases it on exit. Scalar `Int`/`Flt` results pass through unboxed; `Str` results are copied to the parent arena only if returned out of `Scope`. |

**Automatic Per-Request Arena in `(Serve ...)`**: Every incoming HTTP request handled by `(Serve ...)` runs inside an isolated thread-local request arena that resets immediately after `(Resp ...)` completes, guaranteeing bounded constant memory footprint over millions of requests.

---

## 5. Archived Reference Status

This document records the v0.2 design draft. Its deployment-specific sample applications and token-count table were removed from the public release tree. The draft predates the current compiler and is not the normative language reference; consult the parser, code generator, tests, and current examples for implemented behavior.
