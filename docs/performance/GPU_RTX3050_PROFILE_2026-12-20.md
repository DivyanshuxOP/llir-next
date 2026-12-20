# `GPU03` / `GPU05` / `GPU08` — Real Hardware OpenCL Profile (`2026-12-20`)

Measured with [bench_gpu03.py](../../scripts/bench_gpu03.py) on Windows 11 x64 (`target/release/llirc.exe`, `clang -O2 -std=c11`).

## 1. Host GPU Inventory (`GPU08` Support Table)

| Adapter | Driver Version | `LLIR_GPU_DEVICE_INDEX` | OpenCL / Runtime Status |
|---|---|---:|---|
| **NVIDIA GeForce RTX 3050 Laptop GPU** (`4 GiB`, `16 CUs`) | `32.0.16.2147` | `0` (default) | **Tested — `NVIDIA CUDA`, `ERR=0`, `1.97×` at `1024×1024`** |
| **Intel(R) Iris(R) Xe Graphics** (`2 GiB` shared, `80 CUs`) | `32.0.101.6790` | `1` | **Tested — `Intel(R) OpenCL Graphics`, `ERR=0`, `0.62×` at `1024×1024` (slower than CPU)** |
| Parsec Virtual Display Adapter | `0.45.0.0` | — | Virtual display only (excluded) |

## 2. Transfer + Dispatch + Readback vs CPU (`GPU03` & `GPU05`)

Each `llir_gpu_matmul` call includes `DynVec → float32`, OpenCL buffer upload/dispatch/readback (when `opencl-gpu` is selected), and `float32 → DynVec` conversion.

### A. NVIDIA GeForce RTX 3050 Laptop GPU (`LLIR_GPU_DEVICE_INDEX=0`)
| Size (`N×N`) | Backend Selected | Warmup (ms) | `llir_gpu_matmul` Avg (ms) | Scalar CPU Avg (ms) | Speedup | Max Abs Error (`GPU05`) |
|---:|---|---:|---:|---:|---:|---:|
| `64×64` | `cpu-tiled` | `0.031` | `0.022` | `0.017` | `0.78×` | **`0`** |
| `128×128` | `cpu-tiled` | `0.106` | `0.110` | `0.159` | **`1.45×`** | **`0`** |
| `256×256` | `cpu-tiled` | `0.970` | `1.071` | `1.309` | **`1.22×`** | **`0`** |
| `512×512` | `cpu-tiled` | `7.911` | `8.360` | `10.977` | **`1.31×`** | **`0`** |
| **`1024×1024`** | **`opencl-gpu` (RTX 3050)** | **`51.434`** | **`49.023`** | **`96.662`** | **`1.97×`** | **`0`** |

### B. Intel(R) Iris(R) Xe Graphics (`LLIR_GPU_DEVICE_INDEX=1`)
| Size (`N×N`) | Backend Selected | Warmup (ms) | `llir_gpu_matmul` Avg (ms) | Scalar CPU Avg (ms) | Speedup | Max Abs Error (`GPU05`) |
|---:|---|---:|---:|---:|---:|---:|
| `64×64` | `cpu-tiled` | `0.033` | `0.024` | `0.020` | `0.85×` | **`0`** |
| `128×128` | `cpu-tiled` | `0.188` | `0.153` | `0.173` | **`1.13×`** | **`0`** |
| `256×256` | `cpu-tiled` | `1.037` | `1.150` | `1.417` | **`1.23×`** | **`0`** |
| `512×512` | `cpu-tiled` | `8.644` | `8.926` | `11.984` | **`1.34×`** | **`0`** |
| **`1024×1024`** | **`opencl-gpu` (Iris Xe)** | `979.784` | `203.108` | `126.269` | **`0.62×`** | **`0`** |

## 3. Findings
- **Device selector added**: `LLIR_GPU_DEVICE_INDEX` in `crates/llirc/src/rt/rt_gpu.c` selects across all OpenCL GPU platforms (defaults safely to `0`).
- **Crossover**: `opencl-gpu` delivers **`1.97×`** end-to-end speedup on the **RTX 3050** at `1024×1024`, whereas **Intel Iris Xe** is **`0.62×`** (slower than CPU due to transfer/kernel overhead and `980 ms` first-compile warmup).
- **Numeric Parity (`GPU05`)**: Exact **`0`** max absolute error across all 5 tested sizes on **both** GPUs.
