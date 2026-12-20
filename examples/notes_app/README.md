# Native SQLite Notes CLI (Reference App #3)

Demonstrates schema-versioned SQLite persistence from a compact LLIR CLI:
- `std/cli/args.llir` (`cli_opt_or`)
- `std/sqlite.llir` (`db_schema_version`, `db_set_schema_version`, bound-parameter `SQLExec`)
- Tagged-union `Enum` / `Variant` / exhaustive `Match`

## Build and Run

```sh
llirc examples/notes_app/main.llir --fast --cap=fs,sqlite -o notes_app
./notes_app --db notes.db --cmd add --text "ship llir"
./notes_app --db notes.db --cmd list
./notes_app --db notes.db --cmd count
```
