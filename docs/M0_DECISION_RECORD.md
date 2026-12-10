# M0 Architecture, Safety, and Compatibility Decision Record

**Status:** Locked architectural baseline for LLIR `1.0.0` → `M2+`  
**Roadmap:** [LLIR Product Roadmap](LLIR_PRODUCT_ROADMAP.md)

## 1. Product Positioning

LLIR is a **PC-first, AI-first, high-performance general-purpose native programming language**:
- **AI-first:** Canonical S-expression syntax, structured machine-readable diagnostics (`--diagnostics=json`), built-in formatter (`llirc fmt`), LSP (`llirc lsp`), built-in test runner (`llirc test --json`), and fast incremental feedback loops (`--timings=json`) to minimize agent repair turns.
- **PC-first:** Establish CLI tools, native systems/APIs, and GPU-accelerated desktop applications on Windows and Linux before expanding to mobile (M7+).
- **Own the programming experience, reuse mature native libraries:** Wrap established C/native libraries (OpenSSL/WinHTTP, SQLite, SDL3/GPU) behind safe, predictable LLIR APIs rather than reimplementing TLS, crypto, SQLite, or browser engines from scratch.

## 2. Architecture Decisions

| Component | Locked Decision |
|---|---|
| **Compiler backend** | Keep **C11 emission** (`llirc` -> C11 -> GCC / Clang / MinGW) through M2–M6; defer LLVM/Cranelift until measured criteria justify a second backend |
| **Memory model** | **Two-tier hybrid:** stack/value semantics + scoped arenas + automatic promotion on escape by default; explicit reference-counted shared (`Shared`) and `Weak` references + move semantics + deterministic resource cleanup for long-lived/cross-thread graphs |
| **Error handling** | Typed `Result` (`Ok`/`Fail`), `(Try expr)` early-return propagation, `(UnwrapOr expr fallback)`, and compile-time unused-`Result` detection while preserving `1.0.0` core opcode compatibility |
| **Type system** | Strong static typing with local inference and explicit `Dyn` interoperability |
| **Packages** | `llir.toml` + `llir.lock` with local path and pinned Git/archive dependencies (no central registry yet) |
| **Concurrency** | Structured tasks, channels, and explicit shared ownership |
| **Desktop UI (M4)** | Reject WebView2/WebKitGTK wrappers; evaluate **SDL3 + GPU rendering** (preferred) vs native OS widgets / Slint in a bounded prototype gate |
| **Compatibility** | Preserve `LLIR 1.0.0` CLI flags, manifest schema, and core opcode behavior |

## 3. Memory Ownership & Safety Rules

- **Guaranteed in `1.0.0`:**
  - Bounded compiler/LSP/formatter inputs (`16 MiB` source/LSP message caps, `512` JSON nesting cap, cumulative import byte/token budgets).
  - Per-request/loop scratch arenas (`llir_req_arena`), bounded ingress/response buffers in `Serve`, `--cap` + `--fs-root` confinement, and fail-closed allocation/CSPRNG/TLS checks.
- **M2 Formalization Gate:**
  - Every `Try` early-return and `Ret` across a loop/request arena must promote/clean up arena-backed values safely without leaks or UAF.
  - Formalize aliasing, nested promotion, `Shared`/`Weak` cycle prevention, and thread-transfer rules before expanding M3 concurrency/FFI modules.

## 4. Development Rules for Every Slice

1. Define feature semantics and edge cases.
2. Write positive and negative tests.
3. Implement the smallest complete slice.
4. Verify generated C11 under `-std=c11 -Wall -Wextra -Werror`.
5. Pass Windows and Linux/WSL tests + applicable sanitizers (ASan/UBSan/leak checks) + relevant benchmarks before moving to the next slice.
