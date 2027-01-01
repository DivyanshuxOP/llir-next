# LLIR

LLIR is a statically typed language and native compiler. It accepts compact `.llir` files and readable `.llh` files, checks capabilities and types, then emits C11 and invokes a system C compiler to build a native program.

## Current release

The current candidate is **LLIR Core v1.0.1-rc.1**, an unsigned prerelease for Windows and Linux x86-64. The prior stable v1.0.0 release remains available. Checksums and an SBOM accompany the prerelease archives. Checksums detect changed files but do not authenticate an unsigned publisher.

Core means the language, compiler, standard library, and native runtime. Desktop UI, Android, GPU/OpenCL, and external FFI adapters remain experimental. The ownership checker is advisory. The compiler prerelease does not qualify a deployed web service for production.

- [Download v1.0.1-rc.1](https://github.com/DivyanshuxOP/llir-next/releases/tag/v1.0.1-rc.1)
- [Stable v1.0.0](https://github.com/DivyanshuxOP/llir-next/releases/tag/v1.0.0)
- [Project website](https://divyanshuxop.github.io/llir-next/)
- [What is published and what remains open](docs/release/CURRENT_STATUS.md)
- [Release readiness tracker](docs/LLIR_EXECUTION_BACKLOG.csv)
- [Open ecosystem work](docs/LLIR_ECOSYSTEM_BACKLOG.csv)

## Get started

### Install a prebuilt compiler

Download the Windows ZIP or Linux tarball from the [release page](https://github.com/DivyanshuxOP/llir-next/releases/tag/v1.0.1-rc.1). Verify its matching SHA-256 file, extract it, and run the included installer. Linux needs GCC, and Windows needs Clang from llvm-mingw, to link programs you compile. The prebuilt `llirc` itself does not require Rust.

### Compile a program

Create `hello.llir`:

```llir
(P "Hello from LLIR")
```

Check it and build a native executable:

```sh
llirc check hello.llir
llirc hello.llir -o hello
```

Run `./hello` on Linux or `hello.exe` on Windows. You can also use readable `.llh` source:

```llh
fn main() -> Int {
    print("Hello from LLIR");
}
```

Use `llirc convert hello.llir --to human -o hello.llh` to convert between formats. Both formats use the same compiler and can be converted losslessly.

## Capabilities and security

Programs request runtime features through `--cap`, for example `--cap=fs,sqlite`. `--cap=none` disables optional capabilities. The compiler checks requested capabilities, and filesystem operations can be confined with `--fs-root`. Native code uses the platform C runtime and linked system libraries. LLIR does not claim language-wide memory safety.

## Build and test LLIR

To build the compiler from source, install Rust and Cargo. Native program tests also need the platform C toolchain and required system libraries.

```sh
cargo build --release --bin llirc
cargo test --workspace -- --test-threads=4
```

The release workflow runs checks on Windows and Ubuntu, then builds and smoke-tests platform archives. See [CI and release workflow](.github/workflows/ci.yml).

## Documentation

- [Getting started and language reference](docs/README.md)
- [Technical guide](docs/LLIR_TECHNICAL_GUIDE.md)
- [Architecture and project overview](ABOUT.md)
- [Offline documentation bundle](website/llir-docs-bundle.md)
- [LLIR coding agent skill](website/llir-skill.md)
- [Examples](examples/)
- [Website source](website/index.html)

## Project status

Windows and Ubuntu 24.04 x86-64 are the verified core targets. Web and Discord libraries are available for application development, while production service deployment still requires its own external TLS, recovery, and operations qualification. See the release tracker for current gates and evidence.
