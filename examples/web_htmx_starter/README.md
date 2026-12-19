# LLIR SSR + HTMX + Vite-Asset Starter (Step 9)

Server-rendered LLIR backend with progressive enhancement:
- **Works without JavaScript:** `POST /items` returns `302 Location: /`.
- **HTMX progressive enhancement:** when `HX-Request: true` is present, `POST /items` returns only the escaped `<li>...</li>` HTML fragment.
- **Vite build integration (build-only):** run `vite build` in your frontend directory and copy `dist/assets/*` into `public/assets/`. Requests under `/static/assets/*` are served with validated MIME types, `X-Content-Type-Options: nosniff`, and `Cache-Control: public, max-age=31536000, immutable`. Do not run Vite's dev/preview server in production.
