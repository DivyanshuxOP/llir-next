# Native Issue Tracker (Reference App #2)

Server-rendered LLIR issue tracker exercising:
- `std/web/{http,html,form,cookie,security}.llir` (CSRF, cookies, escaping, security headers, non-JS forms)
- `std/sqlite.llir` (WAL pragmas, bound parameters, health check)
- `std/metrics.llir` (Prometheus `/metrics`)
- JSON API (`GET /api/issues`), readiness (`GET /api/healthz`) and static CSS (`GET /static/style.css`)

## Build and Run

```sh
stage_dir=$(mktemp -d)
cp -R examples/issue_tracker/public "$stage_dir/public"
llirc examples/issue_tracker/main.llir --fast --cap=fs,net,sqlite,env -o "$stage_dir/issue_tracker"
(
  cd "$stage_dir"
  LLIR_FS_ROOT="$PWD" WEB_ENV=dev WEB_PORT=18950 WEB_DB=issues.db ./issue_tracker
)
```
