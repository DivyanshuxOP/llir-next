# LLIR Architecture

This document describes the current source layout and build flow. It is a map for code changes, not a claim that every subsystem is already small or fully isolated.

## System map

```mermaid
flowchart LR
    Source[LLIR source] --> Syntax[llir-syntax<br/>lexer · parser · AST · formatter]
    Syntax --> Compiler[llirc compiler<br/>analysis · lowering · C emission]
    Compiler --> Thin[Thin C output]
    Compiler --> Standalone[Standalone C output]
    Thin --> Fwd[runtime_fwd.h]
    Thin --> Cached[Cached runtime archive]
    Standalone --> Embedded[rt_prelude.h + runtime C modules]
    Cached --> Runtime[rt_core · rt_fs · rt_json · rt_net_sql<br/>rt_gpu · rt_regex_csv · rt_ui · rt_ui_sdl3]
    Embedded --> Runtime
    Cli[llirc CLI] --> Syntax
    Cli --> Compiler
    Cli --> Lsp[LSP]
    Cli --> Manifest[Manifest and lockfile]
    Runtime --> OS[Windows / Linux APIs]
```

## Rust module ownership

```text
crates/
├── llir-syntax/                 Language syntax, independent of llirc
│   └── src/
│       ├── ast.rs               AST and opcode definitions
│       ├── lexer.rs             Tokens and source spans
│       ├── parser.rs            Parsing and import expansion
│       └── formatter.rs         Source formatting
└── llirc/                       Compiler, CLI, and C runtime packaging
    └── src/
        ├── main.rs              CLI command dispatch and process orchestration
        ├── cli_tools.rs         M5 inspect, explain, bench, and verify subcommands
        ├── codegen.rs           Public compiler interface and code generation
        ├── codegen/
        │   ├── analysis.rs      Fast-path and loop-arena eligibility analysis
        │   ├── caps.rs          Capability flags, OptLevel, and cache-hash helpers
        │   ├── c_syntax.rs      LLIR-to-C identifiers and literal formatting
        │   ├── lower_ext.rs     FFI and SDL3 opcode lowering
        │   ├── native.rs        Native compiler/linker invocation and diagnostic draining
        │   ├── route_trie.rs    HTTP route trie lowering and emission
        │   ├── runtime_cache.rs   Content-addressed runtime objects and archives
        │   ├── runtime_sources.rs Shared embedded runtime source manifest
        │   ├── signatures.rs    Function, Struct, and call-site type analysis
        │   ├── toolchain.rs     Host compiler, linker, and archiver discovery
        │   └── typecheck.rs     Expression type inference and local variable collection
        ├── json_escape.rs       JSON string escaping helpers
        ├── lsp.rs               Language Server Protocol stdio implementation
        ├── manifest.rs          Project manifest and lockfile operations
        ├── runtime_fwd.h        Thin-output declarations
        ├── runtime_stdlib.h     Authoritative ordered runtime include manifest
        └── rt/
            ├── rt_prelude.h     Standalone C headers and shared declarations
            ├── rt_core.c        Values, memory, collections, synchronization primitives
            ├── rt_threads.c     Bounded thread pool and exit cleanup
            ├── rt_ffi.c         Dynamic FFI loader and call bridge
            ├── rt_base64.c      Base64 encoding/decoding
            ├── rt_fs.c          Rooted filesystem operations and file I/O
            ├── rt_json.c        JSON encoder/decoder and dynamic string/collection helpers
            ├── rt_net_sql.c     Networking, HTTP, TLS, WebSockets, SQLite, process ops
            ├── rt_gpu.c         GPU runtime
            ├── rt_regex_csv.c   Regex and CSV runtime
            ├── rt_ui.c          Native UI runtime
            └── rt_ui_sdl3.c     M4.1 dynamic SDL3 2D window/renderer adapter
```

`llir-syntax` has no dependency on `llirc`. `llirc` depends on the local syntax crate. Tests under each crate exercise the syntax or compiler/runtime seam; compiler integration tests compile and run emitted programs.

## Compiler and execution path

```mermaid
sequenceDiagram
    participant User
    participant CLI as llirc CLI
    participant Parser as llir-syntax
    participant Codegen as Compiler
    participant C as C compiler / linker
    participant Program as Native program
    User->>CLI: source.llir + command
    CLI->>Parser: lex, parse, expand imports
    Parser-->>CLI: Program + optional spans
    CLI->>Codegen: validate, analyze, lower, emit C
    Codegen-->>CLI: C source
    CLI->>C: compile and link
    C-->>CLI: executable
    CLI->>Program: run (for run/test/watch commands)
```

The syntax crate owns source representation and parsing. The compiler owns language validation, lowering, and C emission. The CLI owns command selection, filesystem/process orchestration, diagnostics, test discovery, and LSP startup. Keep those responsibilities at their existing interfaces when extracting implementation modules.

## Runtime build forms

```mermaid
flowchart TB
    Manifest[codegen/runtime_sources.rs<br/>ordered runtime source list]
    Headers[rt_prelude.h + runtime_fwd.h]
    Manifest --> Standalone[Standalone -c output]
    Headers --> Standalone
    Standalone --> SelfContained[One C translation unit<br/>with runtime implementation]
    Manifest --> Cache[Runtime object/archive cache]
    Headers --> Cache
    Thin[Thin generated C] --> Fwd[runtime_fwd.h declarations]
    Thin --> Link[Native link step]
    Cache --> Link
    Link --> Binary[Native executable]
```

`codegen/runtime_sources.rs` is the ordered source manifest used by both standalone embedding and cached object/archive compilation. The C implementation remains in `rt/*.c`; `rt/rt_prelude.h` supplies the standalone prelude. `runtime_fwd.h` is the smaller declaration surface used by thin output and must remain compatible with the runtime declarations.

## Build dependencies

The Rust workspace has two local crates and no third-party Cargo dependencies. Native builds still need a platform C compiler and linker. LLIR also links platform libraries and loads optional system libraries for features such as SQLite, HTTP/TLS, GPU, terminal UI, and FFI. The exact requirements depend on target platform and which generated operations are used; see [the technical guide](LLIR_TECHNICAL_GUIDE.md) and [capability inventory](LLIR_CAPABILITY_INVENTORY.md).

## Structural assessment and next seams

The Rust crate boundaries are useful, but several implementations remain large. In particular, `codegen.rs` still owns type analysis, lowering, source emission, and native compilation; `rt_net_sql.c` combines multiple networking and database domains; and `rt_core.c` combines value representation, allocation, ownership, and concurrency primitives. Filesystem and JSON operations now live in separate runtime modules.

Extract one implementation seam at a time while preserving the existing public interfaces and error/order behavior:

1. Split code generation further into private lowering, C-emission, and native-build modules. Type/signature analysis and C syntax formatting already have private modules; keep `codegen.rs` as the stable facade for `Compiler`, `Capabilities`, errors, and timing types.
2. Split `rt_net_sql.c` by independently testable domain (HTTP server/event loop, HTTP client, SQLite, WebSocket/TLS) only after shared types and platform helpers have a small explicit internal header.
3. Continue splitting `rt_core.c` by ownership (allocator/value core, synchronization/FFI) while preserving one authoritative declaration surface and standalone inclusion behavior. Filesystem and JSON operations are separate runtime modules.
4. Add automated checks for runtime header declarations and source-manifest parity before changing runtime ownership further.

Each extraction should be behavior-preserving, retain the strict C11 `-Wall -Wextra -Werror` contract, and run focused tests before the workspace suite. Avoid adding crates or runtime dependencies for file organization alone.

## Change map

| Change | Primary files | Verification |
|---|---|---|
| Syntax or opcode | `llir-syntax/src/ast.rs`, `parser.rs`, `crates/llirc/src/codegen.rs` | Syntax tests and affected compiler tests |
| Code generation | `crates/llirc/src/codegen*.rs` | `llirc` tests for emitted code and end-to-end behavior |
| Runtime behavior | `crates/llirc/src/rt/*.c`, `rt_prelude.h`, `runtime_fwd.h` | Focused C harness plus relevant integration tests |
| CLI, manifest, or LSP | `main.rs`, `manifest.rs`, `lsp.rs` | CLI/LSP/manifest tests |
| Standard library | `std/*.llir` | LLIR examples and import/compiler tests |

See [the documentation index](README.md) for product, performance, security, and release documents.
