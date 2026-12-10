# Research: Building LLIR into a Universal, Agent-First Language

**Research date:** 2026-12-08  
**Purpose:** primary-source research to inform LLIR's product and engineering roadmap  
**Scope:** performance, concise agent-authored syntax, compiler/tooling architecture, reusable libraries, web/browser, rendering, desktop/Android, safety, and supply-chain cost.

This is a design analysis, not a claim that LLIR 1.0.0 already provides these capabilities. Platform/library support and licensing can change; verify exact versions, licenses, and target support before adopting a dependency.

## Executive findings

1. **Keep LLM token cost separate from runtime cost.** Model tokens are tokenizer-specific units used to process prompt/output text. LLIR lexer tokens are compiler data structures. Shorter source can reduce model input/output and editing burden, but it does not directly lower a compiled program's CPU or RAM use. Measure both independently. [OpenAI token explanation](https://help.openai.com/en/articles/4936856-understanding-and-counting-tokens)
2. **Do not reject high-level language forms just because they are high-level.** Rust's own documentation defines zero-cost abstraction as a high-level feature compiling to code as fast as manually written low-level code. Treat that as a testable goal: compare generated machine code and named workloads; an abstraction that allocates, dispatches dynamically, or crosses an ABI may still cost runtime resources. [Rust book](https://doc.rust-lang.org/stable/book/ch00-00-introduction.html)
3. **Keep C11 as the current backend while introducing an explicit, typed intermediate layer.** The existing C backend gives LLIR a practical native path. A typed IR, pass boundaries, and stable runtime interfaces make later C, WebAssembly, or LLVM-backed lowering possible without prematurely adopting the full MLIR infrastructure. MLIR demonstrates why multiple abstraction levels and dialect interfaces help when one compiler must target CPUs, GPUs, and domain-specific operations; it also brings a substantial toolchain and maintenance surface. [MLIR rationale](https://mlir.llvm.org/docs/Rationale/Rationale/), [MLIR interfaces](https://mlir.llvm.org/docs/Interfaces/)
4. **Build capability through reuse and adapters, not a from-scratch browser, graphics engine, UI toolkit, or package registry.** Use mature platform libraries behind narrow LLIR modules; retain LLIR ownership of language semantics, safety policy, error mapping, and memory ownership.
5. **Treat UI/mobile as a platform project, not a compiler flag.** Tauri/Wry show that a webview-based app can reuse system engines, but platform-specific webviews and packaging remain. Android's official native route uses NDK plus Gradle/CMake/ndk-build integration. Rendering libraries such as wgpu or Slint cover multiple platforms, but target support and license terms differ. [Tauri architecture](https://v2.tauri.app/concept/architecture/), [Android NDK](https://developer.android.com/ndk), [Gradle native builds](https://developer.android.com/studio/projects/gradle-external-native-builds), [wgpu backends](https://docs.rs/wgpu/latest/wasm32-unknown-unknown/struct.Backends.html), [Slint FAQ](https://slint.dev/faqs)
6. **Security cost is real at every FFI seam.** Rust's official FFI guidance requires explicit handling of ownership, callbacks, and unwinding; the LLIR runtime's C implementation must continue to receive strict warning, sanitizer, fuzz, and cross-platform tests. [Rustonomicon FFI](https://doc.rust-lang.org/stable/nomicon/ffi.html), [Rustonomicon unwinding](https://doc.rust-lang.org/nomicon/unwinding.html)

## 1. Three different meanings of “tokens” and “efficiency”

| Concern | What it measures | What can improve it | What it does not prove |
|---|---|---|---|
| LLM token count | Text encoded for a specific model/tokenizer | Concise syntax, smaller context, reusable prompt examples, agent tools | Runtime throughput, peak RSS, or generated binary size |
| Compiler token/AST cost | Lexing, token storage, parsing, spans, AST allocations, semantic passes | Source slices, move ownership, compact token representation, bounded arena, incremental parse | Native program runtime speed |
| Program runtime cost | CPU time, latency, allocations, peak RAM, I/O, binary size | Better algorithms, allocation strategy, specialization, codegen, native libraries, concurrency/scheduling | Authoring cost or compiler build time |

OpenAI describes tokens as model-specific units; the same text can tokenize differently by model, encoding, and surrounding text. Therefore, token-saving claims must name the tokenizer and source corpus. [OpenAI token explanation](https://help.openai.com/en/articles/4936856-understanding-and-counting-tokens)

LLIR should keep two separate benchmark suites:

- **Agent authoring suite:** representative tasks and complete solutions; count prompt tokens under declared model tokenizers, code tokens, number of correction turns, compile/test success, and human review time. Compare readable equivalent behavior, not toy snippets only.
- **Compiler/runtime suite:** compile phase timings, tokens and AST nodes per second, allocations/peak RSS, generated C/IR/native size, startup, CPU/request, throughput, tail latency, and application peak RSS.

The syntax can optimize for agent generation without adding runtime machinery: if a compact `Route` form lowers statically to the same native call path as explicit dispatch, its source brevity need not cost runtime performance. Validate this from emitted IR/assembly and runtime benchmarks rather than assuming either a cost or zero cost.

## 2. Compiler strategy: retain backend pragmatism, create room to grow

### Current compiler path

LLIR 1.0.0 parses prefix syntax in Rust, type-checks/lowers it, emits C11, and invokes a platform C compiler. This is a reasonable early path: C compilers already provide machine code generation and mature optimization for Windows/Linux. It also means LLIR's optimization ceiling, compile time, diagnostics, target portability, and undefined-behavior exposure depend partly on emitted C and the chosen C toolchain. LLIR's own release profile and benchmark methodology must make C compiler, version, flags, and link settings explicit.

### Recommended evolution

1. Preserve a single language semantics model and a typed, validated IR as the compiler's stable internal contract.
2. Keep C11 output as the first production backend. Add compile options by named profiles (debug, size, release, profile-guided) rather than hardcoding one flag set for every use.
3. Add instrumentation at phase seams: import I/O, lex, parse, type/effect check, lowering, C emission, cache lookup, native compile, and link. Report time, bytes, node counts, generated-code size, and peak RSS.
4. Apply only correctness-preserving, measurable source-level optimizations first: constant folding, dead-code removal, static dispatch/specialization where proven, and avoiding redundant runtime calls. Keep an optimization-disabled/debug mode for diagnosis.
5. Prototype alternative backends only after stable IR and representative workloads exist. A Wasm/WASI target serves portable components/services; an LLVM-native backend serves broader target control and low-level optimization; neither should be added before its deployment value exceeds toolchain, build-size, and maintenance costs.
6. Consider MLIR if LLIR truly needs multiple domain/target IR levels (CPU, GPU, UI/render graph) and reusable transformations. MLIR's own design centers on multi-level representations and dialect interfaces; it is not a shortcut that makes target support free. [MLIR language reference](https://mlir.llvm.org/docs/LangRef/), [MLIR rationale](https://mlir.llvm.org/docs/Rationale/Rationale/), [MLIR interfaces](https://mlir.llvm.org/docs/Interfaces/)

### Optimization evidence

Clang documents profile-guided optimization as consuming representative execution profiles to guide decisions such as layout and inlining; unrepresentative profiles can lead to bad choices. LLVM LTO extends optimization across module boundaries, with compile/link cost tradeoffs. Cargo's own release-profile documentation likewise warns that stronger optimization settings can increase compile time and that a higher optimization level is not guaranteed to improve every workload. Use these as independent release modes and benchmark the exact output. [Clang PGO guide](https://clang.llvm.org/docs/UsersManual.html#profile-guided-optimization), [Cargo profiles](https://doc.rust-lang.org/cargo/reference/profiles.html)

For any performance claim, compare the same algorithm, features, limits, and build profile against a named Rust/Go/Node/Python implementation. Report throughput, p50/p95/p99, errors, CPU time per successful operation, peak RSS, binary size, and startup. Existing LLIR HTTP comparisons are workload-specific and do not establish a general Rust-speed claim; see the linked reports in the [technical guide](../LLIR_TECHNICAL_GUIDE.md).

### Compiler correctness and security testing

Compiler optimization multiplies risk because a wrong lowering silently changes a user program. Add grammar-aware generators for LLIR's well-typed subset, shrink failing programs, and differentially execute a reference interpreter or debug backend against optimized native output where practical. Csmith's research shows randomized generation plus differential comparison can expose C compiler defects when generated cases avoid undefined behavior. It does not directly test LLIR, but motivates a corresponding LLIR generator and backend differential harness. [Csmith paper](https://users.cs.utah.edu/~regehr/papers/pldi11-preprint.pdf)

## 3. Agent-facing language and tools

The goal is not to remove every human-oriented feature. It is to make agent output compact, deterministic, and cheap to validate while keeping production code inspectable.

Recommended package of language/tool behavior:

- One canonical formatter so agents do not spend tokens formatting inconsistently.
- Stable structured diagnostics containing code, file/span, message, and optional machine-readable fix data.
- A check-only command that type-checks and validates capabilities without linking a native executable.
- Small, composable module interfaces with explicit effects/capabilities and deterministic errors.
- A project manifest and lockfile that fix dependency versions, checksums, features, native libraries, and target requirements.
- A test runner with focused/unit/integration/contract modes and a documented way for agents to invoke one test.
- An LSP server for diagnostics, symbols, definitions, references, completion, and formatting. The Language Server Protocol standardizes communication between editors and language servers; it lets LLIR support multiple editors through one implementation. [LSP specification repository](https://github.com/microsoft/language-server-protocol)
- A machine-readable package manifest and `llir doctor`-style preflight for toolchains/SDKs, especially for C toolchains, Android NDK, signing, and system UI dependencies.

These features serve coding agents directly: predictable compiler feedback shortens repair loops; reproducible dependencies make generated projects build the same way; tool discovery avoids prompting the model to recreate setup instructions.

## 4. Reuse strategy by domain

### Packages and standard library

Split the language-owned core from optional adapters:

- **Core-owned:** language semantics, types/results/errors, capability model, allocator/ownership rules, package lockfile rules, portable path semantics, cancellation/concurrency semantics, and safety invariants.
- **Thin standard modules:** files/processes, time/randomness, serialization adapters, HTTP client/server, sockets, SQLite interfaces, test/assertions, and platform capabilities.
- **Optional libraries:** web routing/templates/forms/sessions, browser automation, graphics/UI widgets, cloud SDKs, specialized databases, and media codecs.

Each package should expose a small LLIR-facing module and hide its dependency details. Its contract must state ownership/lifetime, thread-safety, cancellation, errors, capability requirements, target support, minimum system dependency, license, and binary impact.

### Websites and web applications

Build the first LLIR web framework as an optional source library over the existing HTTP runtime. Start with typed route handlers, safe path/static-file helpers, HTML escaping, forms, middleware, session primitives, and test clients. Reuse a mature template engine or standards-compliant parser if it reduces ongoing security maintenance and supports the desired targets/license. Keep browser frontend assets independent initially; server-side LLIR does not imply the browser must execute LLIR.

If a future LLIR-to-Wasm frontend is added, WebAssembly Component Model/WASI interfaces provide an existing path to composable command and HTTP components. The current WASI project defines interfaces in WIT and tracks the Component Model as a versioned specification; this is promising for portable components, but it is not the same as a native LLIR ABI or a browser UI toolkit. [WASI Component Model features](https://github.com/WebAssembly/WASI/blob/main/docs/ComponentModelFeatures.md), [WASI release process](https://github.com/WebAssembly/WASI/blob/main/docs/Release.md), [Component Model tutorial](https://component-model.bytecodealliance.org/tutorial.html)

### Browser interaction / browsing

Do not write a browser engine. If “browsing” means an LLIR script controlling browsers, build an optional adapter to an established browser automation protocol/runtime. W3C WebDriver BiDi is a bidirectional browser-control draft using WebSocket transport and explicitly allows events and concurrent commands. Its status is still Working Draft, so adapter versioning and capability detection are necessary. [W3C WebDriver BiDi](https://www.w3.org/TR/webdriver-bidi/)

If “browsing” means sending HTTP requests, use the existing HTTP client integration and mature TLS/HTTP libraries. Distinguish HTTP fetching from browser automation, which includes JavaScript execution, DOM state, cookies, permissions, and rendering.

### Desktop app direction

There are two different products:

1. **Webview shell (Tauri/Electron-like):** system webview for the UI plus LLIR native logic. Tauri documents that its shell connects a webview to native commands by message passing and can use the system's webview, reducing bundled engine size but inheriting platform behavior/dependencies. Wry is one candidate adapter but is a Rust crate and has platform-specific behaviors (for example Linux GTK/X11/Wayland details). LLIR should not couple its public language API to Wry internals; use a narrow C ABI/host protocol or a separately packaged bridge. [Tauri architecture](https://v2.tauri.app/concept/architecture/), [Wry docs](https://docs.rs/wry/latest/wry/)
2. **Native-rendered app:** use a reusable cross-platform UI toolkit behind an adapter. Slint reports desktop, embedded, web, Android and iOS support from one UI codebase, but it has multiple licensing paths including GPLv3, royalty-free terms, and commercial terms. Validate the exact intended license and feature set before selection. [Slint FAQ](https://slint.dev/faqs), [Slint license overview](https://slint.dev/agreements/)

Recommendation: first ship a thin **desktop app host** that loads a webview and invokes LLIR business logic through a capability-checked command bridge. Do not call it an Electron replacement until it supports packaging, updater/signing, origin/isolation policy, permissions, IPC validation, developer tools, crash reporting, and platform regression tests.

### Android

Android's official NDK supports native code in C/C++, and Android Studio/Gradle integrates native CMake or ndk-build projects and packages the resulting library in the APK. LLIR can compile portable business logic to an Android ABI, but that alone does not create an app. A complete path needs a Kotlin/Java application shell or maintained framework adapter, JNI boundaries, Android lifecycle/cancellation, permissions, asset/storage semantics, Gradle integration, signing, and device/emulator CI. [Android NDK](https://developer.android.com/ndk), [Gradle external native builds](https://developer.android.com/studio/projects/gradle-external-native-builds)

### Rendering and GPU

Do not implement a renderer from scratch. Prototype a high-level `Window`, `Canvas`/scene, input, image/text, and GPU-resource interface, then adopt an existing backend. wgpu maps to Vulkan on Windows/Linux/Android, Metal on Apple, DirectX 12 on Windows, and browser WebGPU when targeting web; the backend matrix shows that one abstraction still has backend-specific tier/feature differences. Slint illustrates a UI-specific native renderer, but licensing and C/Rust integration need review. [wgpu backend documentation](https://docs.rs/wgpu/latest/wasm32-unknown-unknown/struct.Backends.html), [Slint backends/renderers](https://docs.slint.dev/latest/docs/slint/guide/backends-and-renderers/backends_and_renderers/)

Keep GPU handles explicit and owned by the adapter; make render calls asynchronous only if the execution model and device-loss behavior are well-defined. Do not promise identical pixels or performance on all graphics backends.

## 5. Safety, dependencies, and interoperability

### Memory safety path

LLIR emits C today; C runtime code and FFI remain trusted computing base. The minimum practical strategy is:

1. Specify ownership and lifetime for every runtime value (borrowed, request-arena, scratch, global-owned, external handle).
2. Encode allocation/result/error semantics in typed IR and generated wrappers; avoid returning pointers into scratch/stack buffers that can escape.
3. Keep unsafe/native operations behind explicit modules and capability checks. State clearly that capability flags are not a sandbox for arbitrary native code.
4. Use strict C warnings, ASan/UBSan/LSan, coverage fuzzers, race tests, and Windows/Linux/macOS/Android tests as each target comes online.
5. Gradually evaluate implementing new compiler/runtime-owned modules in Rust or another safe implementation language behind a stable C ABI. A full rewrite is not automatically safer; FFI ownership and panic/unwind rules still need explicit wrappers. Rust's Nomicon warns that Rust panics and foreign exceptions must not cross incompatible ABI boundaries. [Rust FFI](https://doc.rust-lang.org/stable/nomicon/ffi.html), [Rust unwinding](https://doc.rust-lang.org/nomicon/unwinding.html)

### FFI contract checklist

Every adapter should document: who allocates/frees; whether strings/buffers are borrowed or copied; buffer length/encoding; callbacks and thread affinity; cancellation; error conversion; opaque-handle lifetime; reentrancy; panics/exceptions; and what happens on partial initialization. Catch foreign-language unwinding at the boundary and return an LLIR error rather than allowing it to cross the ABI.

### Dependency management

External libraries save implementation effort but add licenses, native toolchains, transitive dependencies, binary size, CVE response, ABI compatibility, and platform test costs. Establish before package-manager release:

- immutable versions and checksums in a lockfile;
- opt-in optional features for large dependencies;
- target/feature resolution that fails clearly when unsupported;
- package license metadata and automated policy checks;
- dependency inventory/SBOM output and vulnerability update process;
- reproducible build inputs and, before distributing binaries broadly, build provenance.

SPDX is now an international open standard for communicating BOM information. CycloneDX covers BOM component relationships and use cases including vulnerability management and license compliance. SLSA provenance records how an artifact was produced and its resolved dependencies. These are reusable formats/processes rather than reasons to invent a new LLIR-specific format. [ISO SPDX overview](https://www.iso.org/standard/93810.html), [CycloneDX overview](https://cyclonedx.org/specification/overview/), [SLSA provenance](https://slsa.dev/spec/v1.2/build-provenance)

## 6. What not to build from scratch

Avoid creating LLIR-owned replacements for:

- browser engines or JavaScript engines;
- TLS, cryptographic primitives, HTTP framing/parsers, URL/HTML/JSON edge cases;
- a window manager, graphics driver, shader compiler, or font rasterizer;
- Android Gradle packaging/signing or desktop installer/update systems;
- package registry distribution/CDN infrastructure in the initial ecosystem;
- every database driver, cloud provider SDK, or media codec.

LLIR should own the thin language adapter, high-level consistent module surface, default security policy, and compatibility tests. The third-party implementation stays behind that seam.

## 7. Candidate decision matrix

| Capability | First candidate class | Why it fits | Main cost / caveat | Adoption gate |
|---|---|---|---|---|
| Native code generation | Current C11 + Clang/GCC/MSVC; later optional LLVM/Cranelift study | Reuses proven native backends; current path works on Windows/Linux | C ABI/UB, C compiler variation; other backends add build/distribution burden | Compare emitted output, safety/correctness, compile time, binary size, and workload performance |
| Portable modules | WASI Component Model/WIT for a Wasm target | Existing typed component interfaces and async evolution | Runtime/toolchain ecosystem, host calls, startup/interop costs; distinct from native API | Prototype CLI and HTTP component with bounded memory and supported host matrix |
| Browser automation | WebDriver BiDi adapter | Standard remote-control protocol; avoids owning browser | Spec is draft; browser capability variation; external browser process resource use | One Chromium + one Firefox/WebKit scenario with capability/version detection |
| Desktop webview | Wry/Tauri-style host or direct system WebView adapter | Reuses OS webview; avoids bundling full browser engine | Rust/C++ bridge, per-platform IPC and WebView quirks, external runtime prerequisites | A secure hello-app with size/RSS/startup/security review per OS |
| Native UI/render | Slint or wgpu/SDL-class adapters | Reuses cross-platform renderer/windowing | Dependency/license footprint; uneven backend feature parity | Build same UI/render sample on Windows/Linux and Android; compare size, memory, frame time |
| Android | NDK + Gradle/NativeActivity/JNI shell | Official native C/C++ integration path | JNI, SDK/NDK, ABI matrix, lifecycle/security/package complexity | Generate, build, install, lifecycle-test, and sign a minimal app on emulator/device |
| Package metadata | SPDX or CycloneDX output; SLSA provenance for builds | Existing machine-readable supply-chain conventions | Generation and release-process work | Every published compiler/runtime artifact has component inventory and reproducible build metadata |

No candidate is an automatic dependency choice. The current repo also has a [library evaluation](library-evaluation-2026-12-08.md) covering parser/JSON/runtime/allocator candidates.

## 8. Recommended research-derived engineering sequence

1. **Measure and codify language semantics.** Freeze the v1 syntax/compatibility policy, add grammar/type/property generators, and isolate compiler phase metrics. Keep the parser efficient independently of source-language token count.
2. **Define typed IR and module ABI.** Make ownership, effects/capabilities, cancellation, errors, and target requirements machine-readable. Keep C11 backend behavior stable.
3. **Finish agent tooling.** Formatter, structured diagnostics, fast `check`, test runner, LSP, manifest/lockfile, docs generation, and generated-project contracts.
4. **Make core/runtime safe to extend.** Formalize pointer lifetimes/ownership, expand sanitizer/fuzzer coverage, reduce C-only unsafe surface, and test FFI boundary rules.
5. **Improve performance with evidence.** Add PGO/LTO profiles only after stable baselines. Optimize bottlenecks from profiles; publish Rust/Go comparisons only on equivalent fixtures.
6. **Deliver high-value optional libraries.** Complete a web source library and browser-automation adapter; instrument memory and overhead. Avoid cross-cutting UI commitments until package/ABI contracts are proven.
7. **Prototype two app paths separately.** One system-WebView desktop host and one native rendering/UI toolkit adapter. Compare portability, minimum size/RSS, startup, UI fidelity, accessibility, update/install story, and license cost.
8. **Add a WASI/Android target only when the interfaces are ready.** Test component interop and Android JNI/NDK/Gradle packaging as full developer workflows, not as compile-only demos.

The [dated product roadmap](../LLIR_PRODUCT_ROADMAP.md) applies these recommendations as gated milestone windows, not guaranteed delivery dates. Estimates depend on contributor time, test devices, platform maintainers, and framework selection.

## Sources

- OpenAI, [Understanding and counting tokens](https://help.openai.com/en/articles/4936856-understanding-and-counting-tokens).
- The Rust Project, [The Rust Programming Language: zero-cost abstractions](https://doc.rust-lang.org/stable/book/ch00-00-introduction.html), [Cargo profiles](https://doc.rust-lang.org/cargo/reference/profiles.html), and [Rustonomicon FFI/unwinding](https://doc.rust-lang.org/stable/nomicon/ffi.html).
- LLVM Project, [MLIR language reference](https://mlir.llvm.org/docs/LangRef/), [rationale](https://mlir.llvm.org/docs/Rationale/Rationale/), [interfaces](https://mlir.llvm.org/docs/Interfaces/), and [Clang PGO documentation](https://clang.llvm.org/docs/UsersManual.html#profile-guided-optimization).
- John Regehr et al., [Finding and Understanding Bugs in C Compilers (Csmith)](https://users.cs.utah.edu/~regehr/papers/pldi11-preprint.pdf), PLDI 2011.
- Microsoft, [Language Server Protocol repository/specification](https://github.com/microsoft/language-server-protocol).
- WebAssembly/WASI, [Component Model feature adoption](https://github.com/WebAssembly/WASI/blob/main/docs/ComponentModelFeatures.md), [release process](https://github.com/WebAssembly/WASI/blob/main/docs/Release.md), [Component Model tutorial](https://component-model.bytecodealliance.org/tutorial.html).
- W3C, [WebDriver BiDi draft](https://www.w3.org/TR/webdriver-bidi/).
- Tauri, [architecture](https://v2.tauri.app/concept/architecture/); Tauri team, [Wry docs](https://docs.rs/wry/latest/wry/).
- Android Developers, [NDK](https://developer.android.com/ndk) and [Gradle native builds](https://developer.android.com/studio/projects/gradle-external-native-builds).
- wgpu, [backend matrix](https://docs.rs/wgpu/latest/wasm32-unknown-unknown/struct.Backends.html); Slint, [FAQ/platform support](https://slint.dev/faqs), [license information](https://slint.dev/agreements/), and [renderer/backends](https://docs.slint.dev/latest/docs/slint/guide/backends-and-renderers/backends_and_renderers/).
- ISO, [SPDX 3.0 standard](https://www.iso.org/standard/93810.html); OWASP, [CycloneDX specification overview](https://cyclonedx.org/specification/overview/); SLSA, [build provenance specification](https://slsa.dev/spec/v1.2/build-provenance).
