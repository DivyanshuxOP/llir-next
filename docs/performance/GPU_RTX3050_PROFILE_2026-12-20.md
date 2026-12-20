# `GPU03` / `GPU05` / `GPU08` — Real Hardware OpenCL Profile (`2026-12-20`)

Measured with [bench_gpu03.py](../../scripts/bench_gpu03.py) on Windows 11 x64 (`target/release/llirc.exe`, `clang -O2 -std=c11`).

## 1. Host GPU Inventory (`GPU08` Support Table)

| Adapter | Driver Version | OpenCL / Runtime Status |
|---|---|---|
| **NVIDIA GeForce RTX 3050 Laptop GPU** (`4 GiB`, `16 CUs`) | `32.0.16.2147` | **Tested — primary OpenCL device (`NVIDIA CUDA` platform, `ERR=0`)** |
| **Intel(R) Iris(R) Xe Graphics** (`2 GiB` shared) | `32.0.101.6790` | Detected via Vulkan (`vulkan_devices=2`), **not yet independently selected/benchmarked via OpenCL** |
| Parsec Virtual Display Adapter | `0.45.0.0` | Virtual display only (excluded) |

## 2. Transfer + Dispatch + Readback vs CPU (`GPU03` & `GPU05`)

Each `llir_gpu_matmul` call includes `DynVec → float32`, OpenCL buffer upload/dispatch/readback (when `opencl-gpu` is selected), and `float32 → DynVec` conversion.

| Size (`N×N`) | Backend Selected | Warmup (ms) | `llir_gpu_matmul` Avg (ms) | Scalar CPU Avg (ms) | Speedup | Max Abs Error (`GPU05`) |
|---:|---|---:|---:|---:|---:|---:|
| `64×64` | `cpu-tiled` | `0.034` | `0.023` | `0.021` | `0.93×` | **`0`** |
| `128×128` | `cpu-tiled` | `0.119` | `0.121` | `0.193` | **`1.59×`** | **`0`** |
| `256×256` | `cpu-tiled` | `1.505` | `1.008` | `1.345` | **`1.34×`** | **`0`** |
| `512×512` | `cpu-tiled` | `8.076` | `8.141` | `11.188` | **`1.37×`** | **`0`** |
| **`1024×1024`** | **`opencl-gpu` (RTX 3050)** | `73.415` | **`52.622`** | **`97.390`** | **`1.85×`** | **`0`** |

## 3. Findings & Explicit Gaps
- **Crossover**: `llir_gpu_matmul` dispatches to `opencl-gpu` cleanly at `1024×1024` (**`1.85×`** end-to-end speedup including host↔device copies and `DynVec` conversion) and uses `cpu-tiled` for `<= 512×512`.
- **Numeric Parity (`GPU05`)**: Exact **`0`** max absolute error across all 5 tested sizes (`64×64` through `1024×1024`).
- **Remaining Gap**: Selecting and benchmarking the secondary Intel Iris Xe OpenCL device separately requires an explicit OpenCL device-index selector in `rt_gpu.c` (currently auto-picks the first GPU platform, NVIDIA RTX 3050).
