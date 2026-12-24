# Paired examples and common errors

Compact LLIR prints a calculated value with `P` taking one argument.

```llir
(Set value (+ 2 3))
(P (Cat "sum=" (Str value)))
```

Readable LLH uses statements, typed parameters (`name: Type`), parenthesized `while (cond)` conditions, and semicolons. Convert a checked compact program with `llirc convert app.llir --to human -o app.llh` to obtain the canonical spelling.

```llh
fn add(a: Int, b: Int) -> Int {
    return a + b;
}
let value = add(2, 3);
while (value < 5) {
    value = value + 1;
}
@P(@Cat("sum=", @Str(value)));
```

## Resource & Concurrency Opcodes

Use these exact opcode names (do **not** invent `(StrBuf)`, `(Channel)`, or `(Mutex)`):
- **StrBuf (`--cap=none`):** `(SBNew)`, `(SBPush sb text)`, `(SBStr sb)`, `(SBLen sb)`, `(SBFree sb)`
- **Channel (`--cap=none`):** `(ChanNew cap)`, `(ChanSend ch val)`, `(ChanRecv ch)`, `(ChanClose ch)`, `(ChanDrop ch)`
- **Mutex (`--cap=none`):** `(MutexNew)`, `(MutexLock m)`, `(MutexUnlock m)`, `(MutexDrop m)`
- **Shell (`--cap=sh`):** `(Sh "cmd")` executes a command without capturing stdout — do not wrap `(P (Sh "echo ok"))`; use `(Do (Sh "echo ok") (P "ok"))` when printing confirmation.

## Diagnostics

- Unsupported statement opcode `module`, `llir`, or `prog` means the compact program needs actual LLIR expressions such as `(Set name value)`.
- An undefined function means the name or import is wrong. Look up the exact signature in `stdlib-reference.md` and import its module. Call functions with `(Call name arguments...)` in LLIR.
- `P` takes one argument. Combine text with `Cat` and convert numbers with `Str`.
- Unexpected `.` in LLH can indicate an invented method call. Use the documented builtin or imported function syntax.
- For `Expected ':'`, `Expected '->'`, or `Expected ';'`, check LLH parameter type annotations (`fn f(x: Int) -> Int`), return annotation, and statement terminator.
- For `Expected '('` after `while`, wrap the loop condition in parentheses: `while (i <= 10) { ... }`.
- Handle every `Result` return value explicitly (`Set`, `Ret`, `Try`, `IsOk`, `ResultValue`, `ResultError`, or `UnwrapOr`).
