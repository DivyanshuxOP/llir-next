# LLIR Web Starter (W1–W5)

Server-rendered LLIR web application using `std/web/{http,html,form,cookie,security,static}.llir` and `std/sqlite.llir`.

## Build & Run

```bash
llirc examples/web_starter/main.llir --cap=fs,net,sqlite,env -o web_starter
LLIR_FS_ROOT=examples/web_starter ./web_starter
```

## Configuration (Environment Variables)

- `WEB_HOST` (default `127.0.0.1`)
- `WEB_PORT` (default `8080`)
- `WEB_DB` (default `starter.db`, relative to `LLIR_FS_ROOT`)
- `WEB_CSRF_SECRET` (set a strong random secret in production)
- `LLIR_FS_ROOT` (directory containing `public/` static assets)

## Routes

- `GET /`: Server-rendered home page, `sid` cookie, CSRF token, and recent SQLite messages (HTML-escaped).
- `POST /contact`: Validated URL-encoded form submission with CSRF verification and parameterized SQLite insert.
- `GET /api/health`: JSON health endpoint.
- `GET /static/*`: Rooted static asset serving with `Cache-Control` and traversal/dotfile blocking.
