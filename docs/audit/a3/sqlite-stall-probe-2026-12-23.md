# SQLite Write/Close Stall Probe (2026-12-23)

Host: WSL Ubuntu 24.04 (disposable temp directory, WAL mode, 70,000 seeded rows + `issue_meta` insert trigger, `N = 400` sequential `INSERT`s per mode, `busy_timeout = 3000`).

## Findings

Inspection of [rt_sqlite.c](../../../crates/llirc/src/rt/rt_sqlite.c) and [qualify_tls_staging.py](../../../scripts/qualify_tls_staging.py) shows two compounding behaviors on write routes:

1. `qualify_tls_staging.py` never sets `WEB_ENABLE_WAL=1`, so writable connections opened by `llir_sql_stmt_params` run with SQLite's default `PRAGMA synchronous = FULL` even though startup sets `PRAGMA synchronous = NORMAL` on the initial (closed) connection.
2. `llir_sql_stmt_params` opens and closes a fresh `sqlite3*` connection on every single write. When the last connection closes on a WAL database, SQLite performs WAL checkpoint/sync work inside `sqlite3_close()`, causing multi-millisecond close latency even under `synchronous = NORMAL`.

## Controlled Phase Timing (WSL, 70K-row WAL DB, 400 inserts/mode)

| Mode | `open` p95 | `exec` p50 / p95 / max | `close` p95 | **`total` p50 / p95 / p99 / max** | Stalls ≥10 ms | Stalls ≥50 ms |
|---|---:|---:|---:|---:|---:|---:|
| `fresh_conn_FULL` (current staging) | `0.346 ms` | `4.103 / 5.885 / 37.626 ms` | `1.613 ms` | **`5.410 / 7.402 / 9.133 / 39.119 ms`** | `2` | `0` |
| `fresh_conn_NORMAL` | `0.464 ms` | `2.372 / 3.681 / 9.050 ms` | **`5.066 ms`** | `5.707 / 8.343 / 12.886 / 15.015 ms` | `10` | `0` |
| **`reused_conn_FULL`** (same durability) | `0.000 ms` | `2.008 / 3.504 / 10.479 ms` | `0.002 ms` | **`2.009 / 3.506 / 4.796 / 10.482 ms`** | `1` | `0` |
| **`reused_conn_NORMAL`** (requires durability sign-off) | `0.000 ms` | `0.013 / 0.017 / 7.622 ms` | `0.000 ms` | **`0.013 / 0.017 / 0.078 / 7.623 ms`** | **`0`** | `0` |

## End-to-End Implementation & HTTP Benchmark (`LLIR_SQL_REUSE_WRITE_DB`)

Implemented opt-in per-worker reusable write connection `LLIR_SQL_REUSE_WRITE_DB=<abs_path>` in [rt_sqlite.c](../../../crates/llirc/src/rt/rt_sqlite.c):
- Mirrors `LLIR_SQL_REUSE_READ_DB` (`_Thread_local`, requires `llir_tls_ev_active()` and absolute path).
- Preserves default `PRAGMA synchronous = FULL` durability unless `WEB_ENABLE_WAL=1` is explicitly set.
- Closes cleanly inside `llir_sql_close_worker_read_db()` on worker shutdown and on unexpected SQLite errors (keeps open on benign syntax/constraint codes `1`/`19`).
- Verified with [sqlite_write_reuse_tests.rs](../../../crates/llirc/tests/sqlite_write_reuse_tests.rs) (`1/1` PASS on Windows & WSL) and `sqlite_tx_tests` (`3/3` PASS on Windows & WSL).

### Compiled `issue_tracker` (`--fast`) `POST /issues` (WSL, 70K-row WAL DB, 200 reqs)

| Mode | `p50` | `p95` | `p99` | `max` | LLIR CPU / req |
|---|---:|---:|---:|---:|---:|
| Baseline (`reuse_write=False`, `FULL`) | `4.01 ms` | `5.31 ms` | `6.25 ms` | `8.48 ms` | `0.850 ms` |
| **`LLIR_SQL_REUSE_WRITE_DB` (`FULL`, same durability)** | **`3.08 ms`** | **`4.44 ms`** | **`5.21 ms`** | **`5.32 ms`** | **`0.500 ms`** (`-41%`) |
| **`LLIR_SQL_REUSE_WRITE_DB` + `WEB_ENABLE_WAL=1` (`NORMAL`)** | **`0.54 ms`** | **`0.85 ms`** | **`1.30 ms`** | **`1.37 ms`** | **`0.200 ms`** (`-76%`) |

## Caveats

- This local WSL probe measures single-writer SQLite phases and HTTP `POST /issues` directly, not the 2-worker Oracle + Nginx TLS stack.
- Rare `100–532 ms` stalls seen in the Oracle 30-minute runs may also involve ext4/virtual-disk `fsync` jitter or `wal_autocheckpoint` spikes under concurrent load.
- **Next step:** Enable `LLIR_SQL_REUSE_WRITE_DB` (keeping `FULL` durability first) in an isolated Oracle staging re-qualification before deciding whether `WEB_ENABLE_WAL=1` (`synchronous = NORMAL`) is approved for production.
