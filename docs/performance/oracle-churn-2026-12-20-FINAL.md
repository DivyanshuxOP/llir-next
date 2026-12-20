# Oracle 24-Hour HTTP Churn Soak — Final Report (`2026-12-20`)

Completed cleanly on Oracle Cloud `dzai` (`130.210.30.113`, Ubuntu `22.04.5 LTS`, `2 vCPU`, loopback `127.0.0.1:18945`, `hearth` Nginx untouched).

- **Raw log**: [oracle-churn-2026-12-20-final.log](oracle-churn-2026-12-20-final.log) (`290` lines, `21,039` bytes)
- **Server binary**: `soak_srv` (`237,544` bytes / `232 KiB`, `LLIR_SERVE_WORKERS=2`)
  - SHA-256: `77e23d03599f894b02ef1bf99cee2b4a99a101507a30b2bbb8a5a53a4a56974a`
- **Harness**: `stress_http_churn.py`
  - SHA-256: `bd36e510d678df55ad269023534db92cb96eef549799d5ad7b101db306fba961`
- **Window**: `2026-12-19 13:36 UTC` → `2026-12-20 13:36 UTC` (`server.log` = `0` bytes)

## Final Summary Line (Verbatim)
```text
summary requests=90914500 duration_seconds=86400.2 concurrency=2 requests_per_sec=1052.2 latency_observations=90914500 latency_samples=100000 latency_sample_limit=100000 cpu_seconds=26253.380 cpu_pct_of_one_core=30.4 p50_ms=0.410 p95_ms=0.679 p99_ms=73.724 rss_growth_mib=+0.00 handle_or_fd_growth=+0 peak_post_warmup_rss_mib=2.37 peak_handles_or_fds=9
```

## Key Metrics

| Metric | Value |
|---|---:|
| Duration | **`86,400.2 s` (`24.00 h`)** |
| Total Requests | **`90,914,500`** |
| Sustained Throughput | **`1,052.2 req/s`** (`concurrency=2`) |
| Latency `p50` / `p95` / `p99` | **`0.410 ms`** / **`0.679 ms`** / `73.724 ms` |
| CPU (`1` core) | **`30.4%`** (`26,253.38 s` total) |
| **RSS Growth** | **`+0.00 MiB`** (`peak_post_warmup_rss_mib = 2.37 MiB`) |
| **FD Growth** | **`+0`** (`peak_handles_or_fds = 9`) |
| Server Error Log | **`0` bytes** |

## Scope Note
- This proves **zero memory/FD leak stability** across **90.9 million requests over 24 hours**.
- It does **not** by itself substitute for a mixed-route production-shaped workload (`OPS03` hosted replay) or TLS proxy staging (`OPS04` / `NET06`).
- Note that `p99 = 73.724 ms` on the shared 2-vCPU VM is above the `50 ms` A3 ceiling and is recorded verbatim.
