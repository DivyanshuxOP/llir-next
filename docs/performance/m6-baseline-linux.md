# M6.1 Baseline Benchmark Report

- **Platform:** `linux` (x86_64)
- **Smoke mode:** `False`

| Workload | Compile (ms) | Binary (B) | Median (ms) | Peak RSS (MiB) | Key Metric |
|---|---:|---:|---:|---:|---|
| `json_parse` | 254.16 | 35216 | 10.8 | 0.38 | min=10.65ms p95=10.87ms |
| `matrix_mul` | 434.25 | 18832 | 10.89 | 0.75 | min=10.86ms p95=10.96ms |
| `matrix_mul_simd` | 456.71 | 35216 | 10.89 | 1.12 | min=10.8ms p95=11.11ms |
| `http_api` | 369.18 | 51688 | 1.166 (p50) | 1.88 | 5495.5 req/s (p95=3.22ms) |
| `desktop_m5` | 620.0 | 51600 | - | - | skipped: SDL3 runtime library not found |
