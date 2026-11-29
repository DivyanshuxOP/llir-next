# Design: LLM-Native Systems Programming Language (LLIR / "Kalon")

**Date:** 2026-11-28  
**Status:** Draft / Pending Review  
**Author:** Antigravity & User  

---

## 1. Intent & The Why

Modern software stacks suffer from immense bloat. Technologies like Electron bundle entire web browsers and Node runtimes to render simple user interfaces, while languages like Python impose heavy interpreter overhead, garbage collection latency, and excessive memory footprints.

While Large Language Models (LLMs) can transpile or rewrite code into systems languages like Rust, the process is weighed down by human-facing ergonomics: verbose syntax, English keywords, boilerplate ceremony, complex borrow-checker friction, and multi-second compile times.

Because the author of the code is an AI, human readability is an unnecessary tax. **LLIR (Low-Level Intermediate Representation)** is an ultra-dense, machine-oriented systems programming language engineered specifically for LLMs to generate and for a lightweight compiler to translate directly into standalone native machine binaries.

---

## 2. Goals, Non-Goals, and Anti-Goals

### Goals
- **Maximum Token Density:** Every token emitted by the model carries dense operational semantics. Minimal tokens per instruction means faster generation and lower token costs.
- **Full Systems Capabilities:** Matches Rust's systems-level domain ("anything Rust can do"): raw pointers, manual memory allocation, direct OS syscalls, concurrency/threads, file I/O, and network sockets.
- **Standalone Native Binaries:** Compiles directly to standalone native machine code (`.exe` on Windows, ELF on Linux, Mach-O on macOS) with zero bundled virtual machines or interpreter runtimes.
- **Sub-Second Compilation:** Near-instantaneous compilation speeds from source code to disk binary, keeping the AI synthesis loop fast.
- **Unambiguous Deterministic Grammar:** Strict, minimal grammar that makes syntax errors nearly impossible for an LLM to generate.

### Non-Goals
- **Human Readability:** Syntax will not have syntax sugar, English keywords, indentation rules, or formatting intended for human comprehension.
- **Direct Source Compatibility:** Not intended to be backwards-compatible with C, C++, or Rust source code; it is a dedicated target language.
- **High-Level Dynamic Runtime Features:** No garbage collector, no dynamic typing, and no heavy runtime reflection.

### Anti-Goals (What would make this a failure)
1. **Token Bloat:** If emitting an application in LLIR consumes as many tokens as writing it in Python or Rust, the language fails its primary objective.
2. **Compilation Latency:** If compilation takes seconds or minutes (like LLVM-heavy pipelines), the rapid agentic feedback loop is broken.
3. **Runtime Footprint:** If the resulting binary requires a fat runtime library or consumes tens of megabytes at baseline, it fails to solve the bloat problem.
4. **Grammar Brittleness:** If LLMs frequently produce syntax or parse errors due to grammatical ambiguity, the language is unusable in practice.

---

## 3. Architecture & Compiler Design

### 3.1 Toolchain Implementation (Our Call)
- **Compiler Language:** Written in **Rust**. Rust ensures memory safety, eliminates compiler crashes on malformed inputs, and provides robust AST parsing and code-generation crates.
- **Compiler Backend:** Built on **Cranelift** (rather than LLVM). Cranelift generates native machine code (x86_64, aarch64) with blazing fast turnaround times, avoiding LLVM's heavy startup and optimization penalties while producing competitive release-mode binaries.
- **Interface:** A standard CLI tool (`llirc`):
  ```bash
  llirc <input_file> -o <output_binary> [--target <arch-os>]
  ```

### 3.2 Language Syntax & Representation (Our Call)
- **Prefix / S-Expression Structure:** The language uses a compact prefix/polish notation with single-character or two-character symbolic identifiers for opcodes and types:
  - Eliminates operator precedence ambiguity.
  - Trivial for autoregressive transformers to generate linearly without backtracking.
  - Whitespace-independent (newlines and spaces are treated purely as single token separators).
- **Core Primitives:**
  - **Types:** Primitive scalar types: `i8`, `i16`, `i32`, `i64`, `u8`, `u16`, `u32`, `u64`, `f32`, `f64`, `ptr` (raw machine pointer).
  - **Memory:** Explicit stack allocations, heap primitives (`alloc`, `free`), pointer dereferencing, and direct buffer offsets.
  - **Control Flow:** Deterministic jump tables, conditional branching (`br_if`), loops, and function calls.
  - **OS System Interface:** Direct syscall invocations (`syscall num arg0 arg1 ...`) and minimal libc/OS API bindings.

---

## 4. Work Breakdown & Decisions

### Decided by User
- Purpose: Systems-level execution target to eliminate Python and Electron bloat.
- Output: Standalone native compiled binaries (AOT).
- Scope: Full systems programming capability matching Rust (threads, networking, memory, OS access).
- Developer workflow: Standard compiler interface taking source files to output binaries.

### Made as Our Call
- Toolchain implementation in Rust for maximum compiler stability and safety.
- Cranelift backend for near-instant native code generation.
- Prefix-based dense symbolic grammar to minimize LLM token count and avoid parser ambiguity.
- Explicit manual memory management model to avoid garbage collector overhead and bloat.

### Left to the Builder
- Detailed opcode dictionary and token-mapping table.
- Cranelift IR lowering passes and ABI conventions.
- Standard OS wrapper library (POSIX / Windows Win32 bindings).
- Structured compiler error feedback designed for LLM self-correction.
