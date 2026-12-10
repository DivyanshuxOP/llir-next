# M6.1 Baseline Benchmark Report

- **Platform:** `win32` (AMD64)
- **Smoke mode:** `False`

| Workload | Compile (ms) | Binary (B) | Median (ms) | Peak RSS (MiB) | Key Metric |
|---|---:|---:|---:|---:|---|
| `json_parse` | 189.85 | 69120 | 12.12 | 4.48 | min=11.68ms p95=34.76ms |
| `matrix_mul` | 155.56 | 57344 | 9.69 | 4.64 | min=9.3ms p95=27.49ms |
| `matrix_mul_simd` | 187.27 | 69120 | 12.47 | 7.50 | min=10.72ms p95=39.24ms |
| `http_api` | 220.36 | 90624 | 0.535 (p50) | 5.76 | 11866.3 req/s (p95=1.32ms) |
| `desktop_m5` | 184.06 | 84480 | 2140.67 | 55.66 | 17.839 ms/frame (56.1 fps) |
