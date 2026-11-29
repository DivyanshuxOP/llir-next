# 1. Per-Request Memory Management (C11 Arena Designs)

A clean solution is to allocate a **fresh arena (memory pool) for each HTTP request** and free it when the request completes. This mirrors how servers like Apache use APR pools: each request gets its own pool whose lifetime is exactly that request, so all allocations (URL parsing, JSON ASTs, etc.) are automatically reclaimed at the end. In C11 one can implement this as a custom `Arena` type with functions like `arena_init(Arena *a, size_t initial_size)`, `arena_alloc(Arena *a, size_t bytes)`, and `arena_destroy(Arena *a)` to free all memory. For example:

```c
typedef struct { char *buf; size_t size, used; } Arena;

// Initialize a bump-buffer arena.
void arena_init(Arena *a, size_t initial_size);
void *arena_alloc(Arena *a, size_t bytes);
void arena_destroy(Arena *a);  // frees all memory

// Usage in request handler:
void handle_request(...) {
    Arena req_arena;
    arena_init(&req_arena, 32*1024); // per-request arena
    // Use arena_alloc(&req_arena, ...) for all allocations during this request.
    process_request(&req_arena, ...);
    arena_destroy(&req_arena); // frees all per-request memory
}
```

By using a separate arena per request (possibly on the stack or thread-local), we ensure **zero heap growth per request**. Allocations go into the per-request pool, and at request end `arena_destroy()` does one bulk free. This avoids complex tracking and fragmentation. Care must be taken **not to let pointers escape** the arena: any pointer to data from the request arena becomes invalid after it’s destroyed. Thus long-lived structures (configuration, caches, global objects) must reside in the global arena or static storage. This pattern is common: e.g. APR allocates per-request pools and per-connection pools based on lifetime.

An alternative is **arena mark/rewind**: use one global arena but take a mark at request start and rewind to it at end. This can work if *all* allocations during the request go through that mechanism. However, it’s tricky with nested calls or if some memory escapes the scope accidentally. Resetting the entire arena in place (like a bump allocator reset) is fast but has the same danger of dangling pointers. A simpler design is truly separate arenas for each request. If each worker thread has its own “current” arena (TLS scratch or similar) that is reset on each loop iteration, that also achieves per-request cleanup safely.

**Concurrency:** In `ServeTLS` (multi-threaded server), each thread can use its own per-request arena without locking, since no sharing is needed. For shared globals (e.g. `g_llir_arena`), it’s critical to use thread-safe updates or avoid cross-thread access. The current global arena in LLIR is protected by a mutex, but if we move per-request allocations into thread-local arenas, the global lock is largely unused at runtime.

**Summary:** Use a **per-request bump allocator** (C11 design) that is reset or freed for each HTTP request. This yields constant memory use per request and avoids leaks, as done by other C servers. One must enforce that no heap pointer from the arena lives beyond the request. Adopting this design will eliminate the “monotonic heap growth” gap noted for long-running servers.

# 2. HTTP/WebSocket/SQLite Fuzzing and Edge Cases

We examined remaining potential exploits in HTTP/1.1, WebSockets, SQLite, and other parsing:

- **HTTP/1.1 (server) issues:** LLIR’s server now reads headers until `\r\n\r\n` (or `\n\n`) and enforces a 256 KiB Content-Length limit. However, support for *chunked transfer encoding* is not mentioned. If a client sends `Transfer-Encoding: chunked`, the server should either reject it or parse it correctly; otherwise a cleverly crafted chunked request might confuse the parser. We should test with fuzzers: send pipelined requests, split CRLF sequences across TCP packets, mixed use of `Content-Length` and `Transfer-Encoding`, oversized single headers, and header lines without “:”. In particular, test **HTTP request smuggling** by sending multiple `Content-Length` headers (now caught) or chunked bodies, long header values, null bytes (`\0`) in headers, and requests without required fields. Automated HTTP fuzz tests (e.g. with `ffuf` or `boofuzz`) should confirm that each bad input yields a 400/4xx error and never leads to buffer overruns or double reads.

- **HTTP Response Splitting:** The fix sanitized CR/LF in `Content-Type` values, but any user-supplied header string should be similarly validated. Ensure that dynamic headers (from `MSet`, query parameters, etc.) cannot inject `\r\n`. Fuzz or review all header-writing code paths.

- **SSRF (Server-Side Request Forgery):** LLIR now blocks non-http(s) schemes and limits redirects, but **DNS/IP SSRF** remains: by default it allows internal/private addresses (for legitimate localhost calls). According to OWASP, one should at least optionally deny requests to metadata and private ranges. For high security, LLIR could offer a flag (e.g. `--block-private-net`) to block 127.0.0.0/8, RFC1918, cloud metadata IPs (169.254.169.254), etc. Automated tests should try URLs like `http://127.0.0.1/`, `http://169.254.169.254/`, `http://[::ffff:127.0.0.1]/`, and DNS that resolves to private IPs, verifying they are blocked when the option is set. DNS-rebinding (domain resolves to 127.0.0.1 after initial lookup) can be tested by mocking a DNS server. Hardening may include allowing a user-defined allowlist or utilizing a safe DNS resolver to catch rebinding tricks.

- **SQLite CLI Fallback:** When using the `execvp` fallback with `sqlite3`, ensure shell metacharacters are escaped. LLIR uses `execvp` directly, which avoids shell parsing of arguments. Still, test cases should include queries with quotes, semicolons, backticks, etc. For example, feed `SQL ["; DROP TABLE users; --"]` to make sure it’s passed as a literal parameter and not injected. Since LLIR already uses parameter binding (`?` parameters) for safety, test injection through edge cases like `?` inside string literals or comments; the fix reportedly added skipping of SQL comments, but fuzzing with queries like `SELECT * FROM data WHERE name = "Alice --" OR 1=1;` will catch errors.

- **Parser/Import Edge Cases:** The `(Import "...")` path traversal fix was added, disallowing absolute paths, symlink escapes, and requiring canonical containment. We should still test complex cases: imports with `..` (ensured blocked), symlinks pointing outside project root, case differences on Windows, NUL bytes, and different filesystem encodings. Automated tests: try `Import "../../etc/passwd"`, `Import "/etc/passwd"`, with unusual Unicode characters or URL-encodings. The code should consistently reject anything outside the intended root directory.

- **RegEx, CSV, JSON:** The report notes fixes in regex engine bounds and CSV, as well as mapping infinite floats to `null` in JSON. For completeness, include fuzzing of regex patterns (unclosed classes, giant patterns) and large CSV records to hit the 100k-step ReDoS limit. For JSON, test edge cases: `{ "x": Infinity }` should yield `null` for `Infinity`, and large/deep JSON should respect `LLIR_JSON_MAX_DEPTH`. Use AFL or honggfuzz on JSON parsing routines to catch any remaining buffer issues.

# 3. WebSocket and TLS Improvements

- **WebSocket Handshake:** RFC 6455 requires the client send a *random* 16-byte nonce in `Sec-WebSocket-Key` on each handshake, and the server to compute `Sec-WebSocket-Accept` as SHA-1 of (nonce + magic GUID). LLIR’s use of a fixed key violates this requirement. We should implement a CSPRNG-based nonce (e.g. `getrandom()` or `BCryptGenRandom`) to generate 16 bytes, base64-encode them for `Sec-WebSocket-Key`, and then compute the expected accept value to check the server’s response. Automated tests: connect to a known WebSocket server (like `wss://echo.websocket.org` or a test server) and ensure the handshake succeeds with the generated nonce; also test that an incorrect nonce (or missing headers) causes a failure. Cite: the official spec notes the nonce must be random and that using a fixed sample is noncompliant.

- **TLS Hostname Verification:** The patch adds `SSL_set1_host()` and `SSL_VERIFY_PEER` for validation. This is in line with OpenSSL’s recommendation: using `SSL_set1_host(ssl, hostname)` causes the SSL layer to check the certificate’s CN/SAN against the expected hostname. We should verify that on a wrong-CN certificate, the connection is aborted. For example, point `WSS` to a server with a mismatched hostname or self-signed cert, and ensure LLIR rejects it (check `SSL_get_verify_result`). Documentations confirm `SSL_set1_host` should be called before `SSL_connect`.

- **Concurrency in WebSocket:** The audit noted unsynchronized access to `g_llir_ws` handles. We must ensure any shared data (like an array of open sockets) is protected by mutexes or atomic operations. In C11, this could use `mtx_t` locks (from `<threads.h>`) or `pthread_mutex_t` around handle lookup and close. We should add tests where two threads attempt to close or send on the same WS handle concurrently, checking for races or crashes. Ideally each connection’s resources belong to one thread, or use proper locking if handles are shared.

- **WebSocket Timeouts and Framing:** Although LLIR sets 30s timeouts, we should stress-test idle connections. Without a timeout, a malicious client could hold a thread indefinitely. Confirm that after 30s inactivity the socket closes. Also ensure the handshake strictly checks the HTTP status line (`101`) and **`Sec-WebSocket-Accept`** header. A fuzz test: respond with incomplete/malformed handshake (wrong Sec-Accept or missing Upgrade header) and ensure LLIR closes the connection rather than hanging. OWASP recommends origin validation for CSRF, but as a library this may be outside LLIR’s scope unless user input is directly used. Still, note that WebSocket *compression* (permessage-deflate) should remain disabled by default (LLIR likely doesn’t negotiate it, which is safe).

- **HTTP/1.1 Connections:** Currently LLIR’s `Serve` closes the connection per request (“Connection: close”). For production, HTTP persistent connections (keep-alive) can greatly improve throughput and reduce TLS handshake overhead. We should support `Connection: keep-alive` and only close on timeout or explicit request. Tests: send two pipelined requests on one TCP connection (with and without `keep-alive`) and ensure both are served correctly. Also implement a cap on idle keep-alive timeout. If scalable server patterns are needed, consider an epoll/select loop or a thread-pool for workers instead of one-detached-thread-per-connection, as thousands of threads would not scale. Modern advice is to use `-ffunction-sections`/`--gc-sections` to build smaller binaries, though thread pooling itself is an implementation detail beyond LLIR’s scope.

# 4. Splitting the Runtime Library and Build Optimization

**Linker Dead-Code Elimination:** LLIR emits a single C file including all runtime definitions. An alternative is to compile `runtime_stdlib.h` into a static library (`libllir_rt.a`) with many small object files (one per module or even function). When the final binary is linked statically, the linker will only include the object files actually referenced by the code. For example, if the program uses only HTTP and JSON, the SQLite or GPU code objects need not be linked in. To maximize this, compile with `-ffunction-sections -fdata-sections` and link with `-Wl,--gc-sections` so that even at the function level, unused code is dropped. This yields small binaries (~30–50 KB as claimed) by excluding dead code.

**Incremental Build Strategies:** LLIR’s current use of an external compiler (gcc/clang) adds ~150–600ms startup overhead. Options:
- **Precompiled Runtime:** Keep the runtime library precompiled at -O2, so `llirc` need only compile the user’s code stub (imports and AST lowering). If the user code is small, this drastically cuts compile time. We must ensure any ASan/UBSan flags are also applied to the runtime library or disable sanitizers for it (sanitizers require recompiling with `-fsanitize=address` etc, so static libs would need versions for each configuration). However, one can build a separate `libllir_rt_noasan.a` or use LTO (though LTO would force recompiling runtime code on each link, defeating speed gains).

- **Direct Backend (TCC/QBE):** As the TCC project shows, a direct C compiler like TinyCC can compile C code **much faster** than gcc/clは (e.g. 9x faster in a 67MB test). Using libtcc as a JIT backend could cut compile time drastically, at the cost of less optimized code. Given LLIR’s binaries are small and performance-critical sections (e.g. inner loops) might be hand-optimized, this trade-off may be acceptable for development or fast iterations. Cranelift or QBE-based backends (lighter-weight compilers) have shown similar philosophies of *fast compile over peak optimization*. For a production release build one could still use gcc/clang to get final optimizations.

- **Build Caching:** Use a build cache (e.g. ccache) keyed on the combination of the runtime library version and the user AST. If only the user code changed, the runtime need not be recompiled. This is standard practice in build systems for C/C++.

In summary, the runtime can be split into (a) a **precompiled static library** (`libllir_rt.a`) containing most of `runtime_stdlib.h`, and (b) a *tiny* C file per program containing just the user code and `runtime_fwd.h`. Then `clang -O2 -ffunction-sections -Wl,--gc-sections` will produce a minimal executable. LLIR tools should document this split and ensure consistent flags so sanitizer compatibility is maintained.

# 5. Prioritized Roadmap for v0.4.0

Based on the above analysis, we recommend the following priorities:

- **P0 (Critical/Priority):** 
  - **Implement per-request arena:** Redesign `Serve`/`ServeTLS` to use a new bump allocator for each incoming request, freed/reset at request end. This fixes the unbounded memory leak in long-running servers. Provide API (e.g. `arena_mark`/`rewind` or `arena_reset`) and audit that no pointers escape a request’s scope.
  - **SSRF defenses:** Add compile/runtime flag (e.g. `--block-private-net`) to deny private IPs and metadata addresses. By default allow localhost, but document and test blocking of `127.0.0.0/8`, `169.254.169.254`, RFC1918, etc, per OWASP guidance. Include tests for IPv6-mapped and DNS rebinding cases.
  - **WebSocket compliance:** Randomize the Sec-WebSocket-Key (CSPRNG 16-byte nonce) and verify the server’s Sec-WebSocket-Accept correctly. Harden the handshake: check `101` prefix, verify `Sec-WebSocket-Accept`, and close on any anomaly. Add tests for mismatched certificates (wrong CN) and missing accept header. Ensure timeouts abort dead connections. 
  - **Concurrency & Pooling:** Improve `Serve` internals: implement HTTP keep-alive (persistent connections) and possibly a thread pool or event-driven loop to support more than 32 concurrent connections. This is crucial for real VPS workloads. Add mutexes around any shared state (e.g. WebSocket handle table). Use function-section linking to trim the footprint.
  - **Sandboxing flags:** Introduce capability restrictions (e.g. `--cap=net,fs,sqlite` etc) to disable dangerous opcodes (`Sh`, unrestricted FS writes, GPU execution) for untrusted code. At minimum, allow users to disable `Sh` and set file write to read-only to mitigate malicious LLM-generated programs. Document the security model clearly.

- **P1 (High Priority):** 
  - **Parser/network tests:** Develop automated fuzz harnesses for HTTP (e.g. using libFuzzer or afl) to continuously test edge cases (chunked encoding, pipelining, HTTP/1.1 nuances). Similarly, fuzz WebSocket frames (malformed lengths, interleaved fragments) and SQLite queries (boundary sizes, comment injection).
  - **WebSocket Origin/CSRF:** If LLIR ever serves browser clients, implement an `Origin` whitelist check on upgrade requests. Include optional CSRF tokens for persistent WS sessions.
  - **JSON/CSV/Regex enhancements:** Harden parsers: enforce strict limits (already done), but consider disallowing arbitrary regex backreferences that could ReDoS, and limit recursive JSON depth strictly. Add regression tests for regex patterns like unclosed `[` (which was fixed) and SQL comments in queries.
  - **OpenCL/GPU Safeguards:** Limit the size of GPU kernels and outputs to avoid DoS or leaks as previously patched. Add tests for extremely large matrix sizes to ensure overflows are caught.

- **P2 (Medium Priority):** 
  - **Build system tuning:** Integrate `-ffunction-sections` and linker GC-sections by default for release builds, and provide a flag for faster iterative builds (e.g. `-O0` or use libtcc). Evaluate a “fast build” mode using TCC or QBE backends (especially for `--watch`/development) vs “optimizing build” mode for releases.
  - **Valgrind/ASan for runtime:** Although ASan/UBSan tests pass, consider running Valgrind or similar for any platform (the brief had valgrind missing on Linux). Ensure no memory leaks remain, especially in rarely-taken error paths.
  - **Documentation and Logging:** Improve logging of security errors (e.g. “400 Bad Request: invalid header” or “302 blocked scheme”), and document the platform-specific behaviors (Windows vs Linux, default TLS CA paths).
  - **Research formal verification:** As LLIR evolves, formal specifications of its language and security policies could be written (for example, using CBMC or Rust verification for the compiler). This is likely beyond v0.4 but keep in mind for future.

In summary, LLIR v0.4.0 should first fix the **memory leak via request arenas**, **patch any remaining network parsing gaps**, and **harden its HTTPS/WebSocket behavior** (including optional private-IP blocking) for safe use on public VPSes. Secondary efforts can improve developer experience (faster builds, static linking tricks) and further security features for untrusted code. By following best practices (OWASP SSRF guidance, RFC6455 handshake requirements, dead-code elimination, etc.), LLIR can become a robust platform for compact edge services.

**Sources:** Analysis is based on the supplied LLIR brief and publicly available guidance (e.g. OWASP SSRF and WebSocket security cheat sheets, OpenSSL docs, TCC benchmarks, and static linking behavior). These inform the above recommendations and design sketches.
