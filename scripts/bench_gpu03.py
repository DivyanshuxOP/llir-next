#!/usr/bin/env python3
"""GPU03/GPU05/GPU08: Real OpenCL vs CPU tiled matmul benchmark + numeric parity on host GPU."""

from __future__ import annotations

import json
import pathlib
import subprocess
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parent.parent

# Tiny C driver appended to emitted LLIR runtime (--cap=gpu) to bypass DynVec setup noise
# and measure pure transfer+dispatch+readback of llir_gpu_matmul vs CPU tiled baseline.
DRIVER_LLIR = r"""
(P (GPUInfo))
"""

C_BENCH_FN = r"""
#include <time.h>
static double p_now_ms(void) {
#ifdef _WIN32
    LARGE_INTEGER f, c;
    QueryPerformanceFrequency(&f);
    QueryPerformanceCounter(&c);
    return (double)c.QuadPart * 1000.0 / (double)f.QuadPart;
#else
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (double)ts.tv_sec * 1000.0 + (double)ts.tv_nsec / 1e6;
#endif
}

static void cpu_matmul_f32(const float* a, const float* b, float* c, int n) {
    memset(c, 0, (size_t)n * (size_t)n * sizeof(float));
    for (int i = 0; i < n; i++) {
        for (int k = 0; k < n; k++) {
            float aik = a[(size_t)i * n + k];
            for (int j = 0; j < n; j++) {
                c[(size_t)i * n + j] += aik * b[(size_t)k * n + j];
            }
        }
    }
}

static double run_gpu_matmul_ms(const LlirDynVec* va, const LlirDynVec* vb, int n, LlirDynVec** out_last) {
    double t0 = p_now_ms();
    LlirDynVec* res = llir_gpu_matmul(va, vb, n, n, n);
    double t1 = p_now_ms();
    if (out_last) *out_last = res;
    return t1 - t0;
}

static int gpu_bench_main(void) {
    printf("INFO=%s\n", llir_gpu_info());
    double w0 = p_now_ms();
    int avail = llir_gpu_available();
    double w1 = p_now_ms();
    printf("AVAIL=%d INIT_MS=%.3f\n", avail, w1 - w0);

    int sizes[] = {64, 128, 256, 512, 1024};
    int nsizes = 5;
    for (int s = 0; s < nsizes; s++) {
        int n = sizes[s];
        size_t total = (size_t)n * (size_t)n;
        float* a = (float*)malloc(total * sizeof(float));
        float* b = (float*)malloc(total * sizeof(float));
        float* cpu_c = (float*)malloc(total * sizeof(float));
        for (size_t i = 0; i < total; i++) {
            a[i] = (float)((int)(i % 17) - 8) * 0.125f;
            b[i] = (float)((int)((i * 7) % 13) - 6) * 0.25f;
        }
        LlirDynVec* va = llir_f32_to_dynvec(a, total);
        LlirDynVec* vb = llir_f32_to_dynvec(b, total);

        // Warmup GPU call (triggers OpenCL kernel compile on first call)
        double warm0 = p_now_ms();
        LlirDynVec* vw = llir_gpu_matmul(va, vb, n, n, n);
        double warm_ms = p_now_ms() - warm0;
        (void)vw;

        double g_best = 1e18, g_sum = 0.0;
        LlirDynVec* last_g = NULL;
        int runs = (n >= 1024) ? 2 : 3;
        for (int r = 0; r < runs; r++) {
            double ms = run_gpu_matmul_ms(va, vb, n, &last_g);
            if (ms < g_best) g_best = ms;
            g_sum += ms;
        }

        double c_best = 1e18, c_sum = 0.0;
        for (int r = 0; r < runs; r++) {
            double t0 = p_now_ms();
            cpu_matmul_f32(a, b, cpu_c, n);
            double ms = p_now_ms() - t0;
            if (ms < c_best) c_best = ms;
            c_sum += ms;
        }

        // Numeric parity check (GPU05)
        double max_abs = 0.0;
        if (last_g && last_g->len == total) {
            for (size_t i = 0; i < total; i++) {
                double gv = llir_val_to_flt(llir_dynvec_get(last_g, i));
                double diff = fabs(gv - (double)cpu_c[i]);
                if (diff > max_abs) max_abs = diff;
            }
        } else {
            max_abs = -1.0;
        }

        const char* used_backend = g_llir_gpu_last_matmul_used_opencl ? "opencl-gpu" : "cpu-tiled";
        int last_err = g_llir_gpu_last_opencl_error;
        double g_avg = g_sum / runs;
        double c_avg = c_sum / runs;
        printf("SIZE=%d BACKEND=%s ERR=%d WARM_MS=%.3f GPU_AVG_MS=%.3f CPU_AVG_MS=%.3f SPEEDUP=%.2f MAX_ABS_ERR=%.6g\n",
               n, used_backend, last_err, warm_ms, g_avg, c_avg, (g_avg > 0 ? c_avg / g_avg : 0.0), max_abs);
        fflush(stdout);

        free(a);
        free(b);
        free(cpu_c);
    }
    return 0;
}
"""


def main() -> int:
    llirc = ROOT / "target" / "release" / ("llirc.exe" if sys.platform == "win32" else "llirc")
    cc = "clang" if sys.platform == "win32" else "cc"
    link_flags = ["-lws2_32", "-lgdi32", "-luser32"] if sys.platform == "win32" else ["-pthread", "-ldl", "-lm"]

    with tempfile.TemporaryDirectory(prefix="llir_gpu03_") as tmp:
        td = pathlib.Path(tmp)
        src = td / "g.llir"
        c_file = td / "g.c"
        exe = td / ("g.exe" if sys.platform == "win32" else "g")
        src.write_text(DRIVER_LLIR, encoding="utf-8")

        r1 = subprocess.run([str(llirc), "-c", "--cap=gpu", str(src), "-o", str(c_file)], capture_output=True, text=True)
        if r1.returncode != 0:
            raise SystemExit(f"emit failed: {r1.stderr}")

        text = c_file.read_text(encoding="utf-8")
        # Replace main body with gpu_bench_main()
        main_pos = text.rfind("int main(")
        if main_pos < 0:
            raise SystemExit("could not locate main()")
        new_text = text[:main_pos] + C_BENCH_FN + "\nint main(void) { return gpu_bench_main(); }\n"
        c_file.write_text(new_text, encoding="utf-8")

        r2 = subprocess.run([cc, "-O2", "-std=c11", str(c_file), "-o", str(exe), *link_flags], capture_output=True, text=True)
        if r2.returncode != 0:
            raise SystemExit(f"compile failed: {r2.stderr[:1200]}")

        r3 = subprocess.run([str(exe)], capture_output=True, text=True, timeout=180)
        if r3.returncode != 0:
            raise SystemExit(f"run failed: rc={r3.returncode} err={r3.stderr}")
        print(r3.stdout.strip())
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
