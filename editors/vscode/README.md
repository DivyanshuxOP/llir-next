# LLIR & LLH Editor Extension (VS Code / Cursor)

Provides syntax highlighting and language configuration for `.llir` and `.llh` files.

## Local Install

Copy or symlink `editors/vscode` into your editor's extensions directory:

```powershell
# Windows (VS Code)
New-Item -ItemType Junction -Path "$env:USERPROFILE\.vscode\extensions\llir-lang" -Target "D:\Projects\APP DEV\llir\editors\vscode"

# Windows (Cursor)
New-Item -ItemType Junction -Path "$env:USERPROFILE\.cursor\extensions\llir-lang" -Target "D:\Projects\APP DEV\llir\editors\vscode"
```

Reload your editor window (`Developer: Reload Window`) to activate `.llir` and `.llh` highlighting.

## Language Server (`llirc lsp`)

The `llirc` CLI includes a built-in JSON-RPC stdio language server (`llirc lsp`) for diagnostics and standard-library import completions.
