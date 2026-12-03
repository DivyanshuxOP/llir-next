# LLIR

![LLIR logo](assets/llir-logo.svg)

LLIR is a statically typed programming language with compact, prefix-style syntax. Its Rust compiler translates `.llir` programs to C11 and invokes a native C toolchain, producing Windows or Linux executables. The project includes a C runtime for HTTP services, files, SQLite, JSON, WebSockets, and other system features.

LLIR v1.0.0 is the first stable release. LLIR is a language and runtime, not a full web framework. See [ABOUT.md](ABOUT.md) for the architecture, source map, security model, research references, and measured performance comparisons.

## Try LLIR

Install Rust/Cargo and a C compiler (`gcc` on Linux, `clang` on Windows), then build the compiler:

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

Compile a native executable:

```sh
cargo run --release -p llirc -- hello.llir -o hello
```

For a native HTTP service, filesystem capabilities, standalone C emission, or the full opcode guide, start at [ABOUT.md](ABOUT.md) and browse [`examples/`](examples/).

## Build and test

```sh
cargo build --release --workspace
cargo test --workspace
```

Windows and Linux are the primary tested targets. Some features link to system libraries; see the runtime and platform notes in [ABOUT.md](ABOUT.md).

## Documentation

- [Project overview, architecture, source tree, security model, research and benchmarks](ABOUT.md)
- [Documentation index](docs/README.md)
- [Performance research and code audit](docs/performance/llir-performance-research-2026-12-03.md)
- [Windows IOCP/Rust/Go/Node comparison](docs/performance/windows-iocp-comparison-2026-12-03.md)
- [Security and memory audit](docs/security-and-memory-audit.md)
- [Web framework background](docs/llir-web-framework-background.md)

Performance figures describe the named test programs, host, client, and workload. They are not claims that LLIR is faster than Rust, Go, or Node in general.
