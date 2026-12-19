# LLIR website redesign notes

Static, zero-dependency HTML/CSS/JS site for LLIR (`v1.0.0` + dual-source `.llir`/`.llh` tooling).

## Visual direction

- **Architectural foundry aesthetic:** Warm alabaster canvas (`#F7F6F2`) with 1px structural rules (`#DCDAD2`), obsidian code & stack bands (`#111312`), pine actions (`#1E3A2F`), and chartreuse signal accents (`#B8F229` paired with `#111312` ink).
- **No heading eyebrows or card-grid boilerplate:** Headings carry their own hierarchy without kicker labels; capability and documentation lists use ruled rows and tabular comparison tables.
- **Interactive `.llir` ↔ `.llh` workbench:** Visitors can switch between compact `.llir` and readable `.llh` directly in the hero and copy commands.
- **Offline docs & agent skill downloads:** `downloads.html` and `docs.html` include direct local downloads for `llir-skill.md` (`SKILL.md`) and `llir-docs-bundle.md`.

## Files

- `index.html` — landing page, interactive `.llir`/`.llh` workbench, v1.0 capabilities, and measured Windows HTTP & S5 token/check benchmarks
- `docs.html` — documentation directory, offline bundle download, and `SKILL.md` agent skill download
- `downloads.html` — Windows/Linux compiler archives, offline documentation bundle, and `SKILL.md` download
- `get-started.html` — install, `.llir` / `.llh` compile, `llirc convert`, and `llirc check` steps
- `changelog.html` — v1.0.0+ dual-source & runtime efficiency updates, v1.0.0, and v0.4.0
- `llir-skill.md` — synchronized copy of the LLIR agent `SKILL.md`
- `llir-docs-bundle.md` — combined offline Markdown reference bundle
- `styles.css` & `site.js` — responsive layout, themed browser surfaces, workbench tabs, and copy buttons
