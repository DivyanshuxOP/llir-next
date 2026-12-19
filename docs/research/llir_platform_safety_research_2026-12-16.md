# LLIR Platform, Safety, and Performance Research

**Date:** 2026-12-16  
**Purpose:** Source-backed research to guide LLIR's codebase review and roadmap. This note is a technical assessment, not a release certification.

## Executive summary

LLIR's current C11-emitting design gives it a compact path to native executables and access to existing platform libraries. It also makes the generated C runtime a major security and portability boundary. The most useful near-term investment is to make that boundary smaller, testable, and explicit before widening the platform surface. Android should remain experimental until clean builds and runtime tests cover declared ABIs and the app-facing permissions/lifecycle contract. WebAssembly/WASI is a plausible future target, though it will require a target-specific runtime profile rather than assuming the existing OS runtime ports unchanged.

Performance claims should be workload-specific. Compare equivalent programs, toolchain versions, flags, warm/cold behavior, and resource measurements over repeated runs. Report distributions and binary/package sizes alongside throughput and latency. A benchmark on one route, machine, or compiler configuration does not establish a general language-level speed advantage.

## Current LLIR context

The repository architecture describes a pipeline from LLIR lexer/parser and AST through validation, lowering, C emission, then a host C compiler and linker. Thin output links a cached runtime archive. Standalone C output embeds runtime sources. The runtime is organized in C modules, but the architecture document identifies large remaining seams, including compiler lowering/emission and combined runtime domains. The Android phase document records a narrow arm64 device probe, marks Android experimental, and leaves runtime-profile reduction, reproducible NDK/Gradle integration, permission handling, and broader API coverage as future gates.

These observations make the generated runtime and its platform integration the critical review areas. The model below is a roadmap recommendation, not an assertion that LLIR already supports each target.

## Findings from primary sources

### C runtime safety and architecture

The SEI CERT C rules catalog identifies concrete classes of C hazards, including use-after-free, invalid memory management, undefined behavior, and thread/liveness errors. These apply directly to hand-written runtime C and generated C interfaces. [SEI CERT C Coding Standard](https://cmu-sei.github.io/secure-coding-standards/sei-cert-c-coding-standard/), [MEM30-C: Do not access freed memory](https://cmu-sei.github.io/secure-coding-standards/sei-cert-c-coding-standard/rules/memory-management-mem/mem30-c/), [CERT C undefined behavior catalog](https://cmu-sei.github.io/secure-coding-standards/sei-cert-c-coding-standard/back-matter/cc-undefined-behavior/)

**Implication for LLIR:** keep explicit ownership and lifetime rules at every FFI and runtime boundary; treat ASan/UBSan/LSan, strict compiler warnings, fuzzing, and adversarial tests as complementary checks. Sanitizers do not prove the absence of defects. Prioritize small runtime modules with focused contracts and direct tests. Preserve safe pointer provenance checks before inspecting allocator headers.

### Android distribution and network permissions

Android's NDK documents ABI as including instruction set, calling convention, data layout, and binary format. Native libraries are packaged under ABI-specific paths such as `lib/arm64-v8a/libname.so`. Supporting more ABIs broadens compatibility but increases package size, and Android recommends App Bundles or APK splits to control that size. [Android NDK ABI guide](https://developer.android.com/ndk/guides/abis)

Android's current local-network documentation states that Android 17 enforcement applies to apps targeting API 37 or higher. Local TCP and UDP traffic, including discovery traffic, is gated by `ACCESS_LOCAL_NETWORK`; Android also documents a system-mediated NSD picker option for some discovery use cases. [Android local network permission](https://developer.android.com/privacy-and-security/local-network-permission), [Android 17 behavior changes](https://developer.android.com/about/versions/17/behavior-changes-17)

**Implication for LLIR:** declare a tested ABI/SDK matrix instead of saying simply “Android supported.” Keep compiler/runtime, JNI/ABI wrapper, and Android host application responsibilities separate. A device test of integer JNI calls does not validate audio, local networking, lifecycle recreation, permission grant/denial/revocation, or background execution. Build and test each ABI in the release matrix, inspect packaged `.so` paths, and measure both per-ABI native library size and delivered APK/App Bundle size.

### WebAssembly and WASI

WASI Preview 2 defines APIs using WIT and the WebAssembly Component Model. The WASI repository describes Preview 3 as a current preview adding asynchronous interfaces based on futures and streams. The Component Model documentation describes the ecosystem as developing incrementally through preview releases. [WASI WIT overview](https://github.com/WebAssembly/WASI/blob/main/docs/WitInWasi.md), [WASI status](https://github.com/WebAssembly/WASI), [Component Model status](https://github.com/WebAssembly/component-model)

**Implication for LLIR:** WASI can be explored as a separate target with explicit imports/capabilities and a reduced runtime closure. Do not equate compiling emitted C to a WASI-compatible target with a supported WASI product. First choose a stable target profile and runtime, then test filesystem preopens, sockets, clocks, threads, and FFI assumptions against that profile. Keep preview-specific async APIs behind a distinct experimental feature boundary.

### Benchmark discipline

Google Benchmark's guide supports warmup periods, repetitions, machine-readable output, and controls relevant to CPU frequency behavior. Those facilities exist because initialization and machine conditions affect results. [Google Benchmark user guide](https://github.com/google/benchmark/blob/main/docs/user_guide.md)

**Implication for LLIR:** each comparison should publish source fixtures, exact commands, compiler/runtime versions, optimization flags, machine/OS details, warmup and repetition policy, and raw measurements. Report median and spread or confidence intervals, not only the best run. Separate compile time, startup, steady-state throughput, latency percentiles, peak RSS, CPU time, and binary size. Include correctness checks and ensure each implementation performs equivalent work. Run at least one representative mixed workload in addition to microbenchmarks.

### External libraries and ecosystem

The Android NDK ABI guide requires native dependencies to provide compatible ABI builds. The WASI Component Model and WIT provide a typed interface model across components, while acknowledging versioned preview development. These illustrate two viable integration shapes: native libraries linked per target and capability-oriented, typed component interfaces for portable modules.

**Implication for LLIR:** avoid growing a bespoke implementation for every domain. Define a small, versioned FFI/library manifest with package identity, license, supported platforms/ABIs, required system libraries, symbol/API version, ownership rules, and capability requirements. Prefer maintained platform libraries for mature protocols and codecs, with a narrow LLIR wrapper and integration tests. Keep optional dependencies optional so minimal binaries can exclude unused subsystems. Require dependency provenance and license inventory before distributing packaged apps.

## Recommended platform and safety sequence

1. **Stabilize the C boundary.** Write ownership, thread-safety, error, and shutdown contracts for runtime APIs and generated library ABI. Add focused tests for pointer lifetimes, shutdown races, EINTR/retry behavior, bounds, and concurrency.
2. **Create runtime profiles.** Replace broad “all runtime” inclusion with dependency-closed profiles such as CLI, server, desktop, Android ABI, and future WASI. Verify that profile selection cannot silently omit required symbols.
3. **Make target support evidence-based.** For each OS and architecture, require clean-checkout builds, strict warnings, sanitizer coverage where available, E2E tests, package inspection, and a documented support status.
4. **Expand Android deliberately.** Finish minimal runtime sizing and reproducible NDK/Gradle integration first. Then test API-level permissions, lifecycle behavior, device audio/network functionality, and every declared ABI. Keep Android status experimental until those gates are repeatable.
5. **Prototype WASI behind a separate target.** Start with a small CLI/library program, explicit capability imports and preopened filesystem tests, then assess network and threading support against the chosen runtime/spec version.
6. **Build comparable performance evidence.** Maintain a versioned workload suite with Rust, Go, Node, and Python baselines where appropriate. Publish raw data and make claims only for measured workloads.
7. **Adopt libraries with a stable contract.** Add a dependency registry/manifest and wrappers with platform, license, version, ownership, and capability metadata. This keeps LLIR small while allowing the ecosystem to reuse mature implementations.

## Scope and uncertainty

This research does not establish that LLIR is generally faster or more memory-efficient than another language. It does not audit every runtime function, verify every platform claim, or prove sanitizer cleanliness. The cited Android and WASI behavior is version-sensitive, so release planning should re-check primary documentation at each target SDK/spec upgrade. Recommendations above are conclusions drawn from the cited sources and LLIR's documented architecture.
