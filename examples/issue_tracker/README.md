# Native Issue Tracker (Reference App #2)

Server-rendered LLIR issue tracker exercising:
- `std/web/{http,html,form,cookie,security}.llir` (CSRF, cookies, escaping, security headers, non-JS forms)
- `std/sqlite.llir` (WAL pragmas, bound parameters, health check)
- `std/metrics.llir` (Prometheus `/metrics`)
- JSON API (`GET /api/issues`) & readiness (`GET /api/healthz`)

## Build and Run

```sh
llirc examples/issue_tracker/main.llir --fast --cap=fs,net,sqlite,env -o issue_tracker
WEB_ENV=dev WEB_PORT=18950 WEB_DB=issues.db ./issue_tracker
```
