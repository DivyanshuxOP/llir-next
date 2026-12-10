# LLIR external library evaluation

Date: 2026-12-08  
Scope: parser/compiler tooling, C runtime, and performance measurement for LLIR 1.0.0.

This is a shortlist, not an approval to add dependencies. LLIR currently has two workspace crates and keeps third-party Rust crates out of its compiler dependency graph. The runtime already dynamically loads SQLite and Linux libcurl and uses platform facilities for Windows HTTP/TLS and Linux TLS. Preserve that small default footprint unless a measured integration pays for its build, binary, packaging, and maintenance cost.

## Recommendations

| Area | Candidate | License / integration | Recommendation and limits |
|---|---|---|---|
| Lexer | [Logos](https://github.com/maciejhirsz/logos) | Rust, dual MIT/Apache-2.0. Derive-based lexer generator that reports source spans and token slices. | Benchmark as an optional lexer prototype against the current lexer. Keep LLIR's token kinds, source spans, syntax, and diagnostics stable. Do not adopt because its README reports high throughput: those numbers use Logos' own fixtures and hardware. The current S-expression scanner is small; zero-copy slices and avoiding token-string allocations may be the larger win. |
| Parser | [winnow](https://github.com/winnow-rs/winnow) | Rust, MIT. Parser-combinator building blocks. | Consider only if grammar growth or error recovery makes the handwritten recursive-descent parser materially harder to maintain. It does not remove LLIR-specific AST, type checking, imports, source limits, or diagnostics. Keep handwritten parsing unless a representative corpus shows better maintainability without higher peak memory or stack risk. |
| Parse arena | [bumpalo](https://github.com/fitzgen/bumpalo) | Rust, MIT OR Apache-2.0. Phase-oriented bump allocation; the arena drops its chunks at once, but individual values' `Drop` implementations are not run unless wrapped. | Prototype only after profiling AST/token allocation. An arena can reduce allocation overhead, but it can retain all parse memory until the phase ends and complicate lifetimes. Set and test a hard input/arena budget; measure peak RSS, not just parse time. |
| JSON | [yyjson](https://github.com/ibireme/yyjson) | C, MIT. C89, single `.h` + `.c`, length-aware APIs, custom allocator hooks. | Evaluate behind LLIR's existing JSON opcodes as an optional runtime backend. Its document/pool lifetime model and UTF-8 behavior must map cleanly to LLIR's `LlirVal`, binary-safe strings, request arenas, response limits, and error handling. Run malformed-input fuzzing and strict C sanitizer tests before considering it. Upstream throughput claims are not LLIR evidence. |
| Async I/O | [libuv](https://github.com/libuv/libuv) | C, MIT. Cross-platform event loop using epoll, kqueue, IOCP, plus async sockets, DNS, file operations, and a thread pool. | Strong candidate for a separate backend experiment if LLIR's Windows/Linux event loops become too costly to maintain. It is a large architectural substitution: compare peak memory, package size, tail latency, shutdown behavior, TLS, and the existing fast path before replacing anything. Avoid layering libuv underneath the current scheduler without a clear ownership model. |
| HTTP client | [libcurl](https://curl.se/docs/copyright.html) | C, curl license (MIT/X-derived); TLS backend and other enabled features affect transitive requirements. | Keep the Linux dynamic-loading path and evaluate Windows only if consistent HTTP behavior outweighs the current native WinHTTP integration and packaging cost. Use a fixed, audited build configuration if bundling; preserve SSRF checks outside the library and enforce response-size/time limits in LLIR. |
| Database | [SQLite](https://www.sqlite.org/copyright.html) | C, public domain for the deliverable library. | Keep the current SQLite C interface and dynamic loading. Reuse prepared statements/connections only within the existing worker ownership model; close/finalize on every error and worker shutdown. A Rust wrapper would not remove LLIR's C ABI, query policy, or lifetime obligations. |
| Allocator | [mimalloc](https://github.com/microsoft/mimalloc) | C, MIT; upstream provides Windows and Linux builds. | Keep as an opt-in benchmark candidate, not the default allocator. First count allocations and attribute bytes by subsystem. Compare baseline vs mimalloc on short-lived CLI compilation, long-running HTTP, request bursts, fragmentation, peak RSS, binary/package size, and allocator-failure handling. A general allocator cannot replace LLIR's bounded request arenas. |
| Compiler benchmarks | [Criterion.rs](https://docs.rs/criterion/latest/criterion/) | Rust, dual MIT/Apache-2.0. Statistical microbenchmarking and regression comparison. | Add as a development-only dependency if Rust compiler microbenchmarks are introduced. Keep it out of normal compiler/runtime dependencies and test builds. Pin a compatible version and track MSRV. |
| System profiling | [Linux `perf`](https://perf.wiki.kernel.org/index.php/Main_Page), Windows ETW/WPA, ASan/UBSan/LSan, and a load generator such as [`wrk`](https://github.com/wg/wrk) | External development tools; no application runtime dependency. | Prefer profiles from the same compiler, flags, fixture, CPU quota, and load shape. Use CPU profiles for hotspots, allocation/heap profiles for RSS, and an open-loop load generator for queueing/tail latency. Do not infer parser speed from HTTP throughput or allocator quality from a single request benchmark. |

## Integration boundaries

- **Compiler-side Rust crates** affect compiler download/build time and `llirc` size, but do not automatically become dependencies of generated executables. Keep parser/diagnostic crates as normal Rust dependencies only when their runtime cost is absent from generated code.
- **C runtime libraries** affect native executable linkage, deployment requirements, ABI compatibility, and platform packaging. Prefer a single well-defined adapter per library; avoid exposing third-party types in LLIR's generated-code interface.
- **System libraries already present** (SQLite, WinHTTP, OS socket and TLS facilities) should be reused before bundling replacements. Add a dependency inventory and license/build provenance whenever LLIR starts shipping a third-party binary.
- **Memory ownership must stay explicit.** Convert foreign allocations into LLIR-owned values once, with documented lengths and cleanup. Do not place foreign pointers in request arenas or call `free()` with the wrong allocator.

## Selection gates

For every candidate, record: exact source and version; license and transitive licenses; supported target triples; static/dynamic linkage; compiler and archive size deltas; cold build time; peak compiler RSS; runtime RSS; allocations and bytes copied; throughput, p95/p99, and errors; sanitizer/fuzzer results; and fallback behavior when the library is unavailable.

Use the existing Windows and Linux platforms, representative small/large source files and HTTP/database workloads, repeated interleaved runs, and the same resource limits. A library is accepted only if its compatibility/security behavior is acceptable and it improves a named metric without an unacceptable regression in another. Preserve an easy opt-out until cross-platform parity and packaging are proven.

## Primary references

- Logos project and license: <https://github.com/maciejhirsz/logos>
- winnow parser documentation/repository: <https://github.com/winnow-rs/winnow>
- bumpalo arena semantics and license: <https://github.com/fitzgen/bumpalo>
- yyjson feature set, allocator API, and license: <https://github.com/ibireme/yyjson>
- libuv supported event-loop backends and license: <https://github.com/libuv/libuv>
- libcurl license and dependency caveat: <https://curl.se/docs/copyright.html>, <https://curl.se/docs/libs.html>
- SQLite public-domain statement: <https://www.sqlite.org/copyright.html>
- mimalloc license and platform/build information: <https://github.com/microsoft/mimalloc>
- Criterion purpose and license: <https://docs.rs/crate/criterion/latest>
