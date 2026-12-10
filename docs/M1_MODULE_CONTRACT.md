# M1 Module & `Import` Contract

**Implementation:** [parser.rs](file:///D:/Projects/APP%20DEV/llir/crates/llir-syntax/src/parser.rs)  
**Roadmap:** [LLIR Product Roadmap](LLIR_PRODUCT_ROADMAP.md) (M1)

## 1. Current `1.0.0` `Import` Semantics

1. **Syntax & arity:** `(Import "relative/path.llir")` requires a non-empty string literal with no NUL bytes.
2. **Path confinement:**
   - Absolute paths and root/drive prefixes are rejected.
   - All file imports resolve relative to the importing file's directory and are canonicalized and confined to the project root directory (`root_dir` — even when the root file was passed as a bare filename). Parent traversal escaping `root_dir` is rejected.
3. **Embedded standard library fallback:** If the relative target does not exist on disk, `lookup_embedded_std(rel)` resolves built-in `std/*.llir` modules under canonical key `__llir_std__/<rel>`.
4. **Deduplication & cycle handling:** `ImportParseState.imported` tracks canonical paths (`HashSet<PathBuf>`) and skips already-imported files, preventing infinite import cycles.
5. **Bounded resources:**
   - Nesting depth is capped at `MAX_IMPORT_DEPTH`.
   - All imported files share one cumulative source-byte budget and one cumulative token budget.
6. **Editor (`llirc lsp`) parity:** Local `file:///` URIs resolve imports through `parse_with_imports` so editor diagnostics match `llirc check`.

## 2. M1 -> M2 Module Evolution Rules

1. **Deterministic symbol visibility:** Top-level `Fn`, `Struct`, and global bindings in imported files share the compilation unit today; M2 will add explicit export/private visibility without breaking existing `std/` imports.
2. **Manifest-driven roots:** `llir.toml` projects (`name`, `entry`, `cap`, `fast`) preserve CLI security flags (`--fs-root`) and serve as the canonical project root for multi-file builds and `llirc test` discovery.
