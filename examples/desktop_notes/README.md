# LLIR Desktop Notes & Search Reference App (`DESK05` / `DESK07`)

Combines:
- **`std/ui/layout.llir`**: responsive flexbox sidebar + editor pane geometry
- **`std/ui/state.llir`**: reactive draft store with dirty flag & bounded undo/redo
- **`std/db/migrate.llir`**: transactional SQLite schema migrations (`PRAGMA user_version`) + clamped pagination

## Run (Headless Self-Test)
```sh
LLIR_FS_ROOT=. llirc run --cap=sqlite examples/desktop_notes/main.llir
```

## Declared Accessibility & Platform Gaps (`DESK05` / `DESK08`)
- Screen-reader (UIA / AT-SPI) bridge integration is **not yet implemented**.
- Live SDL3 window rendering requires `SDL3.dll` / `libSDL3.so` on the host.
- Layout & data/recovery paths run cleanly headless with `--cap=sqlite`.
