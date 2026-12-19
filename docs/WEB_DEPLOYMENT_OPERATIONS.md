# LLIR Web Starter — Deployment & Operations Contract (Step 5)

## 1. Environment & Secret Configuration
- `WEB_ENV`: `production` (default) or `dev` / `development`.
- `WEB_CSRF_SECRET`: **Required** outside `WEB_ENV=dev|development` (must be **>= 32 bytes**). Startup fails closed (`exit 1`) if shorter or omitted. Generate a 32+ byte random hex/base64 secret and rotate via overlapping/graceful restart.
- `WEB_HOST`: Bind IPv4 address (default `127.0.0.1`). Set `0.0.0.0` only behind a trusted reverse proxy or firewall.
- `WEB_PORT`: Bind port (`1..=65535`, default `8080`). Invalid ports fail startup.
- `WEB_SECURE_COOKIES`: **Required** (`1`) outside `WEB_ENV=dev|development`. Set `1` when serving HTTPS (directly via `ServeTLS` or behind TLS-terminating reverse proxy).
- `WEB_DB`: SQLite database path inside `--fs-root` / `LLIR_FS_ROOT` (default `starter.db`).
- `WEB_BUSY_TIMEOUT_MS`: SQLite `PRAGMA busy_timeout` in ms (default `5000`).
- `WEB_ENABLE_WAL`: `0` (default) or `1` (`PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL`).
- `LLIR_FS_ROOT`: Root directory for static assets and SQLite containment.

## 2. TLS & Reverse-Proxy Trust Boundary
- Preferred production layout: terminate TLS at a reverse proxy (Caddy/Nginx) forwarding to `127.0.0.1:$WEB_PORT`, with `WEB_SECURE_COOKIES=1`.
- Do not trust `X-Forwarded-*` headers from untrusted networks; bind `WEB_HOST=127.0.0.1` when proxied locally.
- Never log `Cookie`, `Set-Cookie`, `Authorization`, CSRF tokens, or form bodies.

## 3. SQLite Operations, Backup & Restore
- Always run with `LLIR_FS_ROOT` set so `WEB_DB` and `public/` stay confined.
- **Online backup:** use `sqlite3 "$WEB_DB" ".backup 'starter-backup.db'"` (or `VACUUM INTO`). If `WEB_ENABLE_WAL=1`, never copy only the main `.db` file while the server is running without checkpointing (`PRAGMA wal_checkpoint(TRUNCATE)`) or using `.backup`.
- **Restore:** stop the service, replace `WEB_DB` (and remove stale `-wal`/`-shm` sidecars if restoring a non-WAL snapshot), verify permissions (`0600` on Linux), then start and probe `/api/readyz`.

## 4. Health, Readiness & Shutdown
- `GET /api/health` -> `200 {"ok":1,"service":"llir-web-starter","db":"ok"}` (or `503` if SQLite fails `SELECT 1`).
- `GET /api/readyz` -> `200 {"ready":1,"db":"ok"}` (or `503` if DB is unavailable).
- Send `SIGTERM` / `SIGINT` for graceful server shutdown.

## 5. Automated Staging Exercise
Run `scripts/staging_exercise.py --llirc <path-to-llirc>` to verify `LLIR_FS_ROOT` confinement, `WEB_ENABLE_WAL=1` + `WEB_BUSY_TIMEOUT_MS=5000`, 40 concurrent writes + 40 concurrent `/api/readyz` reads, live SQLite online backup/restore, `WEB_CSRF_SECRET` rotation, graceful shutdown, and peak RSS.

