/* Appended to the C runtime emitted by llirc -c --cap=gpu. */
#include <time.h>

static double friend_now_ms(void) {
#ifdef _WIN32
    LARGE_INTEGER frequency, counter;
    QueryPerformanceFrequency(&frequency);
    QueryPerformanceCounter(&counter);
    return (double)counter.QuadPart * 1000.0 / (double)frequency.QuadPart;
#else
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (double)ts.tv_sec * 1000.0 + (double)ts.tv_nsec / 1000000.0;
#endif
}

static int friend_env(const char *name, const char *value) {
#ifdef _WIN32
    return _putenv_s(name, value);
#else
    return setenv(name, value, 1);
#endif
}

static double friend_median3(double a, double b, double c) {
    if (a > b) { double t = a; a = b; b = t; }
    if (b > c) b = c;
    return a > b ? a : b;
}

static int friend_bench(FILE *report) {
    const int sizes[] = {64, 128, 256, 512, 1024};
    int failures = 0;
    if (friend_env("LLIR_GPU_MATMUL_MIN_OPS", "0") ||
        friend_env("LLIR_GPU_MATMUL", "auto") ||
        friend_env("LLIR_GPU_BENCH", "0")) return 1;
    double init_start = friend_now_ms();
    int available = llir_gpu_available();
    double init_ms = friend_now_ms() - init_start;
    fprintf(report, "LLIR GPU test kit v2\nOpenCL GPU available: %d\nInitialization ms: %.3f\n", available, init_ms);
    fprintf(report, "Device info: %s\n", llir_gpu_info());
    fprintf(report, "Cold clears LLIR's kernel cache per size. Driver caches may persist.\n");
    fprintf(report, "Warm and CPU times are medians of 3 calls, including LLIR conversion and GPU transfers.\n");
    fflush(report);
    for (size_t s = 0; s < sizeof(sizes)/sizeof(sizes[0]); ++s) {
        int n = sizes[s];
        size_t count = (size_t)n * (size_t)n;
        float *a = (float *)malloc(count * sizeof(float));
        float *b = (float *)malloc(count * sizeof(float));
        if (!a || !b) { free(a); free(b); fprintf(report, "Allocation failed\n"); return 1; }
        for (size_t i = 0; i < count; ++i) {
            a[i] = (float)((int)(i % 17) - 8) * 0.125f;
            b[i] = (float)((int)((i * 7) % 13) - 6) * 0.25f;
        }
        LlirDynVec *va = llir_f32_to_dynvec(a, count);
        LlirDynVec *vb = llir_f32_to_dynvec(b, count);
        free(a); free(b);
        if (!va || !vb) return 1;
        double cpu_times[3] = {0}, warm_times[3] = {0}, cold_ms = 0, max_error = 0;
        int used_gpu = 1, parity = 1, error_code = 0;
        unsigned long cold_misses = 0, warm_hits = 0, warm_misses = 0;
        for (int run = 0; run < 4; ++run) {
            if (friend_env("LLIR_GPU_MATMUL", "cpu")) return 1;
            double start = friend_now_ms();
            LlirDynVec *cpu = llir_gpu_matmul(va, vb, n, n, n);
            double cpu_ms = friend_now_ms() - start;
            if (run > 0) cpu_times[run - 1] = cpu_ms;
            if (friend_env("LLIR_GPU_MATMUL", "auto")) return 1;
            if (run == 0) llir_gpu_clear_kernel_cache();
            unsigned long hits_before = friend_cache_hits, misses_before = friend_cache_misses;
            start = friend_now_ms();
            LlirDynVec *gpu = llir_gpu_matmul(va, vb, n, n, n);
            double gpu_ms = friend_now_ms() - start;
            if (run == 0) {
                cold_ms = gpu_ms;
                cold_misses = friend_cache_misses - misses_before;
            } else {
                warm_times[run - 1] = gpu_ms;
                warm_hits += friend_cache_hits - hits_before;
                warm_misses += friend_cache_misses - misses_before;
            }
            if (!g_llir_gpu_last_matmul_used_opencl) used_gpu = 0;
            if (g_llir_gpu_last_opencl_error) error_code = g_llir_gpu_last_opencl_error;
            if (!cpu || !gpu || cpu->len != count || gpu->len != count) { parity = 0; continue; }
            for (size_t i = 0; i < count; ++i) {
                double x = llir_val_to_flt(llir_dynvec_get(cpu, i));
                double y = llir_val_to_flt(llir_dynvec_get(gpu, i));
                double diff = fabs(x - y);
                if (!isfinite(x) || !isfinite(y) || diff > 0.0001 + 0.0001 * fabs(x)) parity = 0;
                if (diff > max_error) max_error = diff;
            }
        }
        double cpu_ms = friend_median3(cpu_times[0], cpu_times[1], cpu_times[2]);
        double warm_ms = friend_median3(warm_times[0], warm_times[1], warm_times[2]);
        fprintf(report, "Size %d: backend=%s cpu_median_ms=%.3f cold_ms=%.3f warm_median_ms=%.3f ",
                n, used_gpu ? "opencl-gpu" : "cpu-fallback-or-mixed", cpu_ms, cold_ms, warm_ms);
        if (used_gpu && warm_ms > 0) fprintf(report, "warm_speedup=%.3fx ", cpu_ms / warm_ms);
        fprintf(report, "cold_cache_misses=%lu warm_cache_hits=%lu warm_cache_misses=%lu parity=%s max_abs_error=%.8g opencl_error=%d\n",
                cold_misses, warm_hits, warm_misses, parity ? "PASS" : "FAIL", max_error, error_code);
        fflush(report);
        if (!parity) failures++;
    }
    fprintf(report, "Finished. CPU fallback is valid when no compatible GPU is available.\n");
    return failures ? 1 : 0;
}

int main(void) {
    FILE *report = fopen("llir-gpu-report.txt", "w");
    if (!report) { fprintf(stderr, "Cannot create report in current directory.\n"); return 1; }
    int result = friend_bench(report);
    fclose(report);
    printf("Report saved to llir-gpu-report.txt (exit %d).\n", result);
    return result;
}
