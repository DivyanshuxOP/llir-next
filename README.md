# LLIR

[Next release plan](docs/strategy/LLIR_NEXT.md) · [Language comparison](docs/strategy/COMPARISON.md) · [Open gates](docs/strategy/GATES.csv)

![LLIR logo](assets/llir-logo.svg)

LLIR is a statically typed programming language with compact, prefix-style syntax. Its Rust compiler translates `.llir` programs to C11 and invokes a native C toolchain, producing Windows or Linux executables. The project includes a C runtime for HTTP services, files, SQLite, JSON, WebSockets, and other system features.

LLIR v1.0.0 is the first stable release. LLIR is a language and runtime, not a full web framework. See [ABOUT.md](ABOUT.md) for the architecture, source map, security model, research references, and measured performance comparisons.

## Try LLIR

To build LLIR from source, install Rust/Cargo. To compile LLIR programs to native executables, install a C compiler (`gcc` on Linux or Clang from llvm-mingw on Windows).

You can also install a prebuilt compiler from a platform release archive; Rust/Cargo is not required for that. The compiler is installed under `~/.local/bin` on Linux or `%USERPROFILE%\.local\bin` on Windows. Add that directory to your `PATH` if needed. See the [release installation notes](docs/releases/v1.0.0-release-notes.md).

Build the compiler from source with:

```sh
cargo build --release --bin llirc
```

Save this as `hello.llir`:

```llir
(P "Hello from LLIR")
```

Run it through Cargo:

```sh
cargo run --release -p llirc -- run hello.llir
```

Use `llirc inspect --ast hello.llir` to inspect the parsed program after import resolution. It prints one top-level expression per line without type checking, linking, or executing the program. The debug format may change between releases.

Compile a native executable:

```sh
cargo run --release -p llirc -- hello.llir -o hello
```

For native HTTP services, filesystem capabilities, or standalone C emission, read the [technical guide](docs/LLIR_TECHNICAL_GUIDE.md) and browse [`examples/`](examples/).

## Build and test

```sh
cargo build --release --workspace
cargo test --workspace
```

Windows and Linux are the primary tested targets. Some features link to system libraries; see the runtime and platform notes in [ABOUT.md](ABOUT.md).

GPU/OpenCL support is experimental. Device and workload coverage is limited. See the [GPU profile](docs/performance/GPU_RTX3050_PROFILE_2026-12-20.md) for measured results.

## Documentation

- [Project overview, architecture, source tree, security model, research and benchmarks](ABOUT.md)
- [Full technical guide, parser/runtime limits, pipelining and library strategy](docs/LLIR_TECHNICAL_GUIDE.md)
- [Documentation index](docs/README.md)
- [Performance research and code audit](docs/performance/llir-performance-research-2026-12-03.md)
- [Windows IOCP/Rust/Go/Node comparison](docs/performance/windows-iocp-comparison-2026-12-03.md)
- [Security and memory audit](docs/security-and-memory-audit.md)
- [Web framework background](docs/llir-web-framework-background.md)

Performance figures describe the named test programs, host, client, and workload. They are not claims that LLIR is faster than Rust, Go, or Node in general.
