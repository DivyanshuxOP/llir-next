# M6.1 Baseline Benchmark Report

- **Platform:** `win32` (AMD64)
- **Smoke mode:** `False`

| Workload | Compile (ms) | Binary (B) | Median (ms) | Peak RSS (MiB) | Key Metric |
|---|---:|---:|---:|---:|---|
| `json_parse` | 582.07 | 69120 | 38.05 | 4.47 | min=32.52ms p95=56.77ms |
| `matrix_mul` | 388.09 | 57344 | 21.78 | 4.66 | min=20.68ms p95=48.02ms |
| `http_api` | 350.48 | 90624 | 1.747 (p50) | 5.82 | 3871.0 req/s (p95=4.01ms) |
| `desktop_m5` | 364.82 | 83456 | 2217.26 | 57.88 | 18.477 ms/frame (54.1 fps) |
