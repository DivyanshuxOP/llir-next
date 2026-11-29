# LLIR (LLM-Native Systems Language) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build a working prototype of LLIR (a token-dense, machine-oriented systems programming language for LLMs) with a Rust+Cranelift compiler that compiles S-expression source files into native machine code executables in milliseconds, accompanied by an Agent Skill (`SKILL.md`) that guides models to generate it.

**Architecture:** A lightweight Cargo workspace containing `llir-syntax` (recursive descent S-expression parser and AST) and `llirc` (compiler CLI lowering AST to Cranelift IR and linking standalone native binaries). A companion `.agents/skills/llir/SKILL.md` documents the grammar, opcodes, and few-shot patterns for AI agents.

**Tech Stack:** Rust (1.99+), Cranelift (0.116+), Target OS (Windows / Linux), `tiktoken` (for token density testing).

**Spec:** [docs/superpowers/specs/2026-11-28-llm-systems-language-design.md](file:///d:/Projects/APP%20DEV/netwick/docs/superpowers/specs/2026-11-28-llm-systems-language-design.md) and [research.md](file:///d:/Projects/APP%20DEV/netwick/research.md)

## Global Constraints

- Standalone executable output with sub-2MB static footprint.
- Sub-50ms compilation turnaround on standard developer hardware.
- Unambiguous S-expression syntax requiring zero whitespace or indentation rules.
- Pure Rust implementation for the parser and compiler pipeline.

## Review Focus

- Malformed S-expressions (unbalanced parentheses or premature EOF) must yield clear line/column syntax errors rather than crashing.
- Out-of-range integer literals or invalid types must be caught at parse/semantic phase.
- Undefined variables or registers (e.g. referencing `last` without a preceding operation) must fail gracefully.
- Linking failures (missing target toolchain or linker errors) must report clear user diagnostics.
- Token density must be verifiably lower than standard C and Python equivalents on canonical examples.

---

### Task 1: Workspace Scaffolding & Core AST Types

**Files:**
- Create: `crates/llir-syntax/Cargo.toml`
- Create: `crates/llir-syntax/src/lib.rs`
- Create: `crates/llir-syntax/src/ast.rs`
- Create: `Cargo.toml`
- Test: `crates/llir-syntax/tests/ast_tests.rs`

**Interfaces:**
- Produces:
  ```rust
  pub enum Opcode { Socket, Bind, Listen, Accept, Thread, Loop, Ret, Syscall(u32), ConstI32(i32), ConstStr(String) }
  pub enum Expr { Atom(Opcode), List(Vec<Expr>), Ident(String) }
  pub struct Program { pub exprs: Vec<Expr> }
  ```

- [ ] **Step 1: Write failing test for AST representation**
```rust
// crates/llir-syntax/tests/ast_tests.rs
use llir_syntax::ast::{Expr, Opcode, Program};

#[test]
fn test_create_program_ast() {
    let prog = Program {
        exprs: vec![
            Expr::List(vec![
                Expr::Atom(Opcode::Socket),
                Expr::Atom(Opcode::ConstI32(8888)),
            ])
        ]
    };
    assert_eq!(prog.exprs.len(), 1);
}
```

- [ ] **Step 2: Run test to verify it fails**
Run: `cargo test -p llir-syntax`
Expected: FAIL (crate not found or missing structs)

- [ ] **Step 3: Implement workspace `Cargo.toml`, `crates/llir-syntax/Cargo.toml`, and `ast.rs`**
Add `Opcode`, `Expr`, and `Program` structs in `crates/llir-syntax/src/ast.rs` and export from `lib.rs`.

- [ ] **Step 4: Run test to verify it passes**
Run: `cargo test -p llir-syntax`
Expected: PASS

- [ ] **Step 5: Commit**
```bash
git add Cargo.toml crates/llir-syntax
git commit -m "feat(llir-syntax): scaffold workspace and define core AST types"
```

---

### Task 2: S-Expression Lexer & Parser

**Files:**
- Create: `crates/llir-syntax/src/lexer.rs`
- Create: `crates/llir-syntax/src/parser.rs`
- Modify: `crates/llir-syntax/src/lib.rs`
- Test: `crates/llir-syntax/tests/parser_tests.rs`

**Interfaces:**
- Consumes: `ast::Expr`, `ast::Opcode`, `ast::Program`
- Produces:
  ```rust
  pub fn parse(input: &str) -> Result<Program, ParseError>;
  ```

- [ ] **Step 1: Write failing test for parsing S-expression syntax**
```rust
// crates/llir-syntax/tests/parser_tests.rs
use llir_syntax::parser::parse;
use llir_syntax::ast::{Expr, Opcode};

#[test]
fn test_parse_echo_server_header() {
    let src = "(S) (B last \"0.0.0.0\" 8888)";
    let program = parse(src).expect("Failed to parse S-expression");
    assert_eq!(program.exprs.len(), 2);
}
```

- [ ] **Step 2: Run test to verify it fails**
Run: `cargo test -p llir-syntax --test parser_tests`
Expected: FAIL with "cannot find function `parse`"

- [ ] **Step 3: Implement Lexer & Recursive Descent Parser in `crates/llir-syntax/src/parser.rs`**
Implement tokenizer for parentheses, strings, integers, and keywords (`S`, `B`, `L`, `A`, `T`, `Loop`, `last`, etc.) and parse into `Program`.

- [ ] **Step 4: Run test to verify it passes**
Run: `cargo test -p llir-syntax --test parser_tests`
Expected: PASS

- [ ] **Step 5: Commit**
```bash
git add crates/llir-syntax/src/lexer.rs crates/llir-syntax/src/parser.rs crates/llir-syntax/src/lib.rs crates/llir-syntax/tests/parser_tests.rs
git commit -m "feat(llir-syntax): implement S-expression lexer and parser"
```

---

### Task 3: Cranelift Backend Code Generator

**Files:**
- Create: `crates/llirc/Cargo.toml`
- Create: `crates/llirc/src/codegen.rs`
- Create: `crates/llirc/src/main.rs`
- Modify: `Cargo.toml`
- Test: `crates/llirc/tests/codegen_tests.rs`

**Interfaces:**
- Consumes: `llir_syntax::ast::Program`, `llir_syntax::parser::parse`
- Produces:
  ```rust
  pub struct Compiler;
  impl Compiler {
      pub fn compile_to_object(program: &Program) -> Result<Vec<u8>, CodegenError>;
  }
  ```

- [ ] **Step 1: Write failing test for Cranelift object emission**
```rust
// crates/llirc/tests/codegen_tests.rs
use llir_syntax::parser::parse;
use llirc::codegen::Compiler;

#[test]
fn test_compile_empty_main() {
    let prog = parse("(Ret 0)").unwrap();
    let obj_bytes = Compiler::compile_to_object(&prog).expect("Codegen failed");
    assert!(!obj_bytes.is_empty());
}
```

- [ ] **Step 2: Run test to verify it fails**
Run: `cargo test -p llirc`
Expected: FAIL (crate or function missing)

- [ ] **Step 3: Implement Cranelift lowering in `crates/llirc/src/codegen.rs`**
Add Cranelift `cranelift-codegen`, `cranelift-object`, `cranelift-module` dependencies. Set up target ISA, create `main` function symbol, lower `Ret` and basic arithmetic/syscalls to native object file bytes.

- [ ] **Step 4: Run test to verify it passes**
Run: `cargo test -p llirc`
Expected: PASS

- [ ] **Step 5: Commit**
```bash
git add crates/llirc
git commit -m "feat(llirc): implement Cranelift lowering to native object code"
```

---

### Task 4: CLI Executable Packaging & Native Binary Output

**Files:**
- Modify: `crates/llirc/src/main.rs`
- Create: `crates/llirc/src/linker.rs`
- Test: `crates/llirc/tests/cli_e2e_tests.rs`

**Interfaces:**
- Consumes: `Compiler::compile_to_object`
- Produces: CLI interface: `llirc <input.llir> -o <output.exe>`

- [ ] **Step 1: Write failing CLI integration test**
```rust
// crates/llirc/tests/cli_e2e_tests.rs
use std::process::Command;

#[test]
fn test_cli_version() {
    let output = Command::new("cargo")
        .args(&["run", "-p", "llirc", "--", "--version"])
        .output()
        .expect("failed to execute process");
    assert!(output.status.success());
}
```

- [ ] **Step 2: Run test to verify it fails**
Run: `cargo test -p llirc --test cli_e2e_tests`
Expected: FAIL (CLI flags not implemented)

- [ ] **Step 3: Implement CLI parsing (using clap or lexopt) and linking in `crates/llirc`**
Parse input file, compile via `Compiler`, invoke platform linker (`link.exe` / `lld-link` on Windows, `gcc` / `ld` on Linux), produce output binary.

- [ ] **Step 4: Run test to verify it passes**
Run: `cargo test -p llirc --test cli_e2e_tests`
Expected: PASS

- [ ] **Step 5: Commit**
```bash
git add crates/llirc/src/main.rs crates/llirc/src/linker.rs crates/llirc/tests/cli_e2e_tests.rs
git commit -m "feat(llirc): add CLI toolchain and native executable linking"
```

---

### Task 5: Agent Skill (`.agents/skills/llir/SKILL.md`) & Token Density Benchmarks

**Files:**
- Create: `.agents/skills/llir/SKILL.md`
- Create: `scripts/benchmark_tokens.py`
- Test: Run `scripts/benchmark_tokens.py` to assert token savings

**Interfaces:**
- Produces: Complete Agent Skill allowing AI models to compose `.llir` source programs and compile them via `llirc`.

- [ ] **Step 1: Write token benchmark script comparing Python, Rust, and LLIR**
```python
# scripts/benchmark_tokens.py
import tiktoken

enc = tiktoken.get_encoding("o200k_base")
python_code = """
import socket, threading
def handle(c):
    while True:
        data = c.recv(1024)
        if not data: break
        c.sendall(data)
    c.close()
srv = socket.socket()
srv.bind(("0.0.0.0", 8888))
srv.listen(1)
while True:
    c, addr = srv.accept()
    threading.Thread(target=handle, args=(c,)).start()
"""
llir_code = """(S) (B last "0.0.0.0" 8888) (L last) (Loop (A last c) (T (E c)))"""

py_tokens = len(enc.encode(python_code))
llir_tokens = len(enc.encode(llir_code))

assert llir_tokens < py_tokens * 0.4, f"LLIR tokens {llir_tokens} not < 40% of Python {py_tokens}"
print(f"Token verification passed: Python={py_tokens}, LLIR={llir_tokens}")
```

- [ ] **Step 2: Run benchmark to verify token savings**
Run: `python scripts/benchmark_tokens.py`
Expected: PASS (asserts LLIR consumes < 40% of Python tokens)

- [ ] **Step 3: Author `.agents/skills/llir/SKILL.md`**
Document full opcode dictionary, S-expression grammar, memory rules, and compiler CLI commands according to the agent skill specification.

- [ ] **Step 4: Commit**
```bash
git add .agents/skills/llir/SKILL.md scripts/benchmark_tokens.py
git commit -m "feat(skill): author LLIR agent skill and token density verification script"
```
