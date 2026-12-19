# Two source formats for LLIR

**Status: Implemented.** The original concept is recorded below. See the protocol for the supported grammar, commands, and verification coverage.

See the [conversion protocol and milestones](SOURCE_CONVERSION_PROTOCOL.md) and [runtime efficiency plan](RUNTIME_EFFICIENCY_PLAN.md).

Keep `.llir` as the compact syntax for agents. Prototype `.llh` as a readable syntax for people. Both formats should compile through the existing LLIR type checker, C emitter, and runtime. The converter operates on source files. Programs built from either format have the same runtime performance and memory model when they lower to equivalent code.

## What it could look like

Existing `.llir`:

```lisp
(Fn add ((a Int) (b Int)) -> Int (Ret (+ a b)))
(P (Call add 2 3))
```

Proposed `.llh`:

```text
fn add(a: Int, b: Int) -> Int {
    return a + b
}
print(add(2, 3))
```

Proposed CLI:

```text
llirc convert example.llir --to human -o example.llh
llirc convert example.llh --to compact -o example.llir
```

## Possible prototype order

1. **Build the two-way converter for a small grammar.** Start with literals, arithmetic, bindings, functions, calls, returns, and braced control flow. Parse `.llh` into the existing syntax tree. Print compact source with the existing formatter where possible.
2. **Add a generic spelling for every LLIR form.** Reserve a form such as `@Resp(200, "text/plain", "ok")` to preserve opcodes that have no dedicated readable spelling yet. Preserve the distinction between function calls, built-in forms, and nested forms such as route bodies.
3. **Preserve comments and file context.** Retain comments and source spans through conversion. Keep relative imports valid when the destination moves, and report precise errors when a form cannot be converted. The converter should require an explicit output path and protect the input file from accidental overwrite.
4. **Enable direct builds from `.llh`.** Select the parser by extension, pass its output into the existing type checker, and map diagnostics to the original file. Keep types, capabilities, error handling, and evaluation order explicit in both forms.

## Acceptance checks

- Both conversion directions preserve program structure and behavior across real fixtures for scripts, HTTP, and desktop.
- Comments, escaped strings, numeric edge cases, imports, and nested forms survive round trips. Formatting may normalize.
- Both frontends produce equivalent generated C under the same build options, accounting for source locations. Measure parser time and peak memory as separate compiler metrics.
- Use a named model tokenizer to compare semantically equivalent examples in both formats. Record the tokenizer and count for each workload, since character count and LLIR lexer token count measure different things.
- Continue runtime optimization on the common backend. Compare generated programs against the same benchmarks and Rust fixtures regardless of the source syntax used.
