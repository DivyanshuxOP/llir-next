# M6.1 Baseline Benchmark Report

- **Platform:** `win32` (AMD64)
- **Smoke mode:** `False`

| Workload | Compile (ms) | Binary (B) | Median (ms) | Peak RSS (MiB) | Key Metric |
|---|---:|---:|---:|---:|---|
| `json_parse` | 342.64 | 69120 | 20.19 | 4.49 | min=18.79ms p95=41.0ms |
| `matrix_mul` | 244.95 | 57344 | 18.1 | 4.66 | min=16.31ms p95=34.81ms |
| `matrix_mul_simd` | 231.63 | 69632 | 850.49 | 184.89 | n=1024 1073741824 ops; cpu-tiled (device=not-probed, reason=forced) |
| `matrix_mul_opencl_candidate` | 231.63 | 69632 | 600.35 | 338.00 | n=1024 1073741824 ops; opencl-gpu (device=NVIDIA GeForce RTX 3050 Laptop GPU, reason=opencl) |
| `http_api` | 382.99 | 90624 | 0.434 (p50) | 5.84 | 5666.0 req/s (p95=6.634ms) |
| `desktop_m5` | 366.72 | 84480 | 2581.47 | 57.74 | 16.691 ms/frame (59.9 fps), direct3d11 / windows |
