# M6.1 Baseline Benchmark Report

- **Platform:** `linux` (x86_64)
- **Smoke mode:** `False`

| Workload | Compile (ms) | Binary (B) | Median (ms) | Peak RSS (MiB) | Key Metric |
|---|---:|---:|---:|---:|---|
| `json_parse` | 563.06 | 35216 | 10.89 | 0.25 | min=10.85ms p95=11.13ms |
| `matrix_mul` | 476.96 | 18832 | 10.85 | 0.25 | min=10.69ms p95=10.86ms |
| `http_api` | 320.79 | 51688 | 1.325 (p50) | 1.88 | 4740.6 req/s (p95=3.607ms) |
| `desktop_m5` | 639.19 | 51600 | - | - | skipped: SDL3 runtime library not found |
