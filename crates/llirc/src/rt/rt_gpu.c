#include "rt_prelude.h"

#ifdef LLIR_OS_RUNTIME
/* =========================================================================
 * GPU Compute Acceleration (OpenCL 1.2 Hardware GPU + CPU Tiled Fallback)
 * ========================================================================= */

typedef int32_t llir_cl_int;
typedef uint32_t llir_cl_uint;
typedef uint64_t llir_cl_ulong;
typedef void* llir_cl_platform;
typedef void* llir_cl_device;
typedef void* llir_cl_context;
typedef void* llir_cl_queue;
typedef void* llir_cl_mem;
typedef void* llir_cl_program;
typedef void* llir_cl_kernel;

typedef llir_cl_int (*llir_clGetPlatformIDs_fn)(llir_cl_uint, llir_cl_platform*, llir_cl_uint*);
typedef llir_cl_int (*llir_clGetPlatformInfo_fn)(llir_cl_platform, llir_cl_uint, size_t, void*, size_t*);
typedef llir_cl_int (*llir_clGetDeviceIDs_fn)(llir_cl_platform, llir_cl_ulong, llir_cl_uint, llir_cl_device*, llir_cl_uint*);
typedef llir_cl_int (*llir_clGetDeviceInfo_fn)(llir_cl_device, llir_cl_uint, size_t, void*, size_t*);
typedef llir_cl_context (*llir_clCreateContext_fn)(const intptr_t*, llir_cl_uint, const llir_cl_device*, void*, void*, llir_cl_int*);
typedef llir_cl_queue (*llir_clCreateCommandQueue_fn)(llir_cl_context, llir_cl_device, llir_cl_ulong, llir_cl_int*);
typedef llir_cl_mem (*llir_clCreateBuffer_fn)(llir_cl_context, llir_cl_ulong, size_t, void*, llir_cl_int*);
typedef llir_cl_int (*llir_clReleaseContext_fn)(llir_cl_context);
typedef llir_cl_int (*llir_clReleaseCommandQueue_fn)(llir_cl_queue);
typedef llir_cl_program (*llir_clCreateProgramWithSource_fn)(llir_cl_context, llir_cl_uint, const char**, const size_t*, llir_cl_int*);
typedef llir_cl_int (*llir_clBuildProgram_fn)(llir_cl_program, llir_cl_uint, const llir_cl_device*, const char*, void*, void*);
typedef llir_cl_kernel (*llir_clCreateKernel_fn)(llir_cl_program, const char*, llir_cl_int*);
typedef llir_cl_int (*llir_clSetKernelArg_fn)(llir_cl_kernel, llir_cl_uint, size_t, const void*);
typedef llir_cl_int (*llir_clEnqueueNDRangeKernel_fn)(llir_cl_queue, llir_cl_kernel, llir_cl_uint, const size_t*, const size_t*, const size_t*, llir_cl_uint, const void*, void**);
typedef llir_cl_int (*llir_clEnqueueReadBuffer_fn)(llir_cl_queue, llir_cl_mem, llir_cl_uint, size_t, size_t, void*, llir_cl_uint, const void*, void**);
typedef llir_cl_int (*llir_clFinish_fn)(llir_cl_queue);
typedef llir_cl_int (*llir_clReleaseMemObject_fn)(llir_cl_mem);
typedef llir_cl_int (*llir_clReleaseKernel_fn)(llir_cl_kernel);
typedef llir_cl_int (*llir_clReleaseProgram_fn)(llir_cl_program);

typedef struct LlirGpuApi {
    int loaded;
    int ok;
    llir_cl_device dev;
    llir_cl_context ctx;
    llir_cl_queue queue;
    char platform_name[128];
    char device_name[128];
    llir_cl_uint compute_units;
    llir_clGetPlatformIDs_fn get_platforms;
    llir_clGetPlatformInfo_fn get_platform_info;
    llir_clGetDeviceIDs_fn get_devices;
    llir_clGetDeviceInfo_fn get_device_info;
    llir_clCreateContext_fn create_ctx;
    llir_clCreateCommandQueue_fn create_queue;
    llir_clCreateBuffer_fn create_buf;
    llir_clReleaseContext_fn release_ctx;
    llir_clReleaseCommandQueue_fn release_queue;
    llir_clCreateProgramWithSource_fn create_prog;
    llir_clBuildProgram_fn build_prog;
    llir_clCreateKernel_fn create_kernel;
    llir_clSetKernelArg_fn set_arg;
    llir_clEnqueueNDRangeKernel_fn enqueue_nd;
    llir_clEnqueueReadBuffer_fn enqueue_read;
    llir_clFinish_fn finish;
    llir_clReleaseMemObject_fn rel_mem;
    llir_clReleaseKernel_fn rel_kernel;
    llir_clReleaseProgram_fn rel_prog;
} LlirGpuApi;

LLIR_GLOBAL LlirGpuApi g_llir_gpu = {0};
static _Thread_local int g_llir_gpu_last_matmul_used_opencl = 0;
static _Thread_local int g_llir_gpu_last_opencl_error = 0;

static void llir_gpu_init(void) {
    g_llir_gpu.loaded = 1;
#ifdef _WIN32
    llir_s3_lib_t lib = LoadLibraryExA("OpenCL.dll", NULL, LOAD_LIBRARY_SEARCH_SYSTEM32);
#else
    llir_s3_lib_t lib = dlopen("libOpenCL.so.1", RTLD_LAZY);
    if (!lib) lib = dlopen("libOpenCL.so", RTLD_LAZY);
#endif
    if (!lib) return;
    llir_s3_load_sym(lib, "clGetPlatformIDs", &g_llir_gpu.get_platforms, sizeof(void*));
    llir_s3_load_sym(lib, "clGetPlatformInfo", &g_llir_gpu.get_platform_info, sizeof(void*));
    llir_s3_load_sym(lib, "clGetDeviceIDs", &g_llir_gpu.get_devices, sizeof(void*));
    llir_s3_load_sym(lib, "clGetDeviceInfo", &g_llir_gpu.get_device_info, sizeof(void*));
    llir_s3_load_sym(lib, "clCreateContext", &g_llir_gpu.create_ctx, sizeof(void*));
    llir_s3_load_sym(lib, "clCreateCommandQueue", &g_llir_gpu.create_queue, sizeof(void*));
    llir_s3_load_sym(lib, "clCreateBuffer", &g_llir_gpu.create_buf, sizeof(void*));
    llir_s3_load_sym(lib, "clReleaseContext", &g_llir_gpu.release_ctx, sizeof(void*));
    llir_s3_load_sym(lib, "clReleaseCommandQueue", &g_llir_gpu.release_queue, sizeof(void*));
    llir_s3_load_sym(lib, "clCreateProgramWithSource", &g_llir_gpu.create_prog, sizeof(void*));
    llir_s3_load_sym(lib, "clBuildProgram", &g_llir_gpu.build_prog, sizeof(void*));
    llir_s3_load_sym(lib, "clCreateKernel", &g_llir_gpu.create_kernel, sizeof(void*));
    llir_s3_load_sym(lib, "clSetKernelArg", &g_llir_gpu.set_arg, sizeof(void*));
    llir_s3_load_sym(lib, "clEnqueueNDRangeKernel", &g_llir_gpu.enqueue_nd, sizeof(void*));
    llir_s3_load_sym(lib, "clEnqueueReadBuffer", &g_llir_gpu.enqueue_read, sizeof(void*));
    llir_s3_load_sym(lib, "clFinish", &g_llir_gpu.finish, sizeof(void*));
    llir_s3_load_sym(lib, "clReleaseMemObject", &g_llir_gpu.rel_mem, sizeof(void*));
    llir_s3_load_sym(lib, "clReleaseKernel", &g_llir_gpu.rel_kernel, sizeof(void*));
    llir_s3_load_sym(lib, "clReleaseProgram", &g_llir_gpu.rel_prog, sizeof(void*));

    if (!g_llir_gpu.get_platforms || !g_llir_gpu.get_devices || !g_llir_gpu.create_ctx ||
        !g_llir_gpu.create_queue || !g_llir_gpu.create_buf || !g_llir_gpu.release_ctx ||
        !g_llir_gpu.release_queue || !g_llir_gpu.create_prog ||
        !g_llir_gpu.build_prog || !g_llir_gpu.create_kernel || !g_llir_gpu.set_arg ||
        !g_llir_gpu.enqueue_nd || !g_llir_gpu.enqueue_read || !g_llir_gpu.finish) {
        return;
    }

    llir_cl_uint np = 0;
    if (g_llir_gpu.get_platforms(0, NULL, &np) != 0 || np == 0) return;
    if (np > 16) np = 16;
    llir_cl_platform plats[16];
    if (g_llir_gpu.get_platforms(np, plats, NULL) != 0) return;

    llir_cl_platform chosen_p = NULL;
    llir_cl_device chosen_d = NULL;
    for (llir_cl_uint i = 0; i < np && !chosen_d; i++) {
        llir_cl_uint nd = 0;
        if (g_llir_gpu.get_devices(plats[i], 4ULL /*CL_DEVICE_TYPE_GPU*/, 1, &chosen_d, &nd) == 0 && nd > 0) {
            chosen_p = plats[i];
        }
    }
    if (!chosen_d) return;

    llir_cl_int err = 0;
    g_llir_gpu.ctx = g_llir_gpu.create_ctx(NULL, 1, &chosen_d, NULL, NULL, &err);
    if (!g_llir_gpu.ctx || err != 0) {
        if (g_llir_gpu.ctx) g_llir_gpu.release_ctx(g_llir_gpu.ctx);
        g_llir_gpu.ctx = NULL;
        return;
    }
    g_llir_gpu.queue = g_llir_gpu.create_queue(g_llir_gpu.ctx, chosen_d, 0, &err);
    if (!g_llir_gpu.queue || err != 0) {
        if (g_llir_gpu.queue) g_llir_gpu.release_queue(g_llir_gpu.queue);
        g_llir_gpu.queue = NULL;
        g_llir_gpu.release_ctx(g_llir_gpu.ctx);
        g_llir_gpu.ctx = NULL;
        return;
    }
    g_llir_gpu.dev = chosen_d;
    snprintf(g_llir_gpu.platform_name, sizeof(g_llir_gpu.platform_name), "OpenCL");
    snprintf(g_llir_gpu.device_name, sizeof(g_llir_gpu.device_name), "GPU");
    if (g_llir_gpu.get_platform_info && chosen_p) {
        g_llir_gpu.get_platform_info(chosen_p, 0x0902u, sizeof(g_llir_gpu.platform_name), g_llir_gpu.platform_name, NULL);
    }
    if (g_llir_gpu.get_device_info) {
        g_llir_gpu.get_device_info(chosen_d, 0x102Bu, sizeof(g_llir_gpu.device_name), g_llir_gpu.device_name, NULL);
        g_llir_gpu.get_device_info(chosen_d, 0x1002u, sizeof(g_llir_gpu.compute_units), &g_llir_gpu.compute_units, NULL);
    }
    g_llir_gpu.ok = 1;
}

LLIR_ONCE_DEFINE(g_llir_gpu_once, llir_gpu_init)

LLIR_FN int llir_gpu_ensure(void) {
    if (!g_llir_gpu_once_run()) return 0;
    return g_llir_gpu.ok;
}


LLIR_FN int llir_gpu_available(void) {
    return llir_gpu_ensure();
}

static int g_llir_vk_device_count;

static void llir_vk_device_count_init(void) {
    /* The value starts at zero, so missing Vulkan support is cached as zero. */
#ifdef _WIN32
    llir_s3_lib_t lib = LoadLibraryExA("vulkan-1.dll", NULL, LOAD_LIBRARY_SEARCH_SYSTEM32);
#else
    llir_s3_lib_t lib = dlopen("libvulkan.so.1", RTLD_LAZY);
#endif
    if (!lib) return;
    typedef struct LlirVkInstInfo {
        int sType; const void* pNext; uint32_t flags; const void* pApp;
        uint32_t enabledLayers; const char* const* ppLayers;
        uint32_t enabledExts; const char* const* ppExts;
    } LlirVkInstInfo;
    typedef int (*vkCreate_fn)(const LlirVkInstInfo*, const void*, void**);
    typedef int (*vkEnum_fn)(void*, uint32_t*, void*);
    typedef void (*vkDestroy_fn)(void*, const void*);
    vkCreate_fn vkCreate = NULL;
    vkEnum_fn vkEnum = NULL;
    vkDestroy_fn vkDestroy = NULL;
    llir_s3_load_sym(lib, "vkCreateInstance", &vkCreate, sizeof(void*));
    llir_s3_load_sym(lib, "vkEnumeratePhysicalDevices", &vkEnum, sizeof(void*));
    llir_s3_load_sym(lib, "vkDestroyInstance", &vkDestroy, sizeof(void*));
    if (vkCreate && vkEnum) {
        LlirVkInstInfo ii = {1, NULL, 0, NULL, 0, NULL, 0, NULL};
        void* inst = NULL;
        if (vkCreate(&ii, NULL, &inst) == 0 && inst) {
            uint32_t cnt = 0;
            if (vkEnum(inst, &cnt, NULL) == 0) g_llir_vk_device_count = (int)cnt;
            if (vkDestroy) vkDestroy(inst, NULL);
        }
    }
}

LLIR_ONCE_DEFINE(g_llir_vk_once, llir_vk_device_count_init)

LLIR_FN int llir_vk_device_count(void) {
    if (!g_llir_vk_once_run()) return 0;
    return g_llir_vk_device_count;
}

static uint64_t llir_gpu_matmul_min_ops(void) {
    const uint64_t default_min_ops = 1073741824ULL;
    const char* env = getenv("LLIR_GPU_MATMUL_MIN_OPS");
    if (!env || !env[0] || env[0] == '-') return default_min_ops;
    char* end = NULL;
    errno = 0;
    unsigned long long parsed = strtoull(env, &end, 10);
    if (errno != 0 || end == env || *end != '\0') return default_min_ops;
    return (uint64_t)parsed;
}

LLIR_FN const char* llir_gpu_info(void) {
    LlirDynMap* dm = llir_dynmap_new();
    if (llir_gpu_ensure()) {
        llir_dynmap_set(dm, "backend", llir_val_str("opencl-gpu"));
        llir_dynmap_set(dm, "device_type", llir_val_str("gpu"));
        llir_dynmap_set(dm, "platform", llir_val_str(g_llir_gpu.platform_name));
        llir_dynmap_set(dm, "device", llir_val_str(g_llir_gpu.device_name));
        llir_dynmap_set(dm, "compute_units", llir_val_int((int64_t)g_llir_gpu.compute_units));
    } else {
        llir_dynmap_set(dm, "backend", llir_val_str("cpu-tiled"));
        llir_dynmap_set(dm, "device_type", llir_val_str("cpu"));
        llir_dynmap_set(dm, "platform", llir_val_str("native-c11"));
        llir_dynmap_set(dm, "device", llir_val_str("CPU"));
        llir_dynmap_set(dm, "compute_units", llir_val_int(1));
    }
    llir_dynmap_set(dm, "last_matmul_backend",
        llir_val_str(g_llir_gpu_last_matmul_used_opencl ? "opencl-gpu" : "cpu-tiled"));
    llir_dynmap_set(dm, "vulkan_devices", llir_val_int((int64_t)llir_vk_device_count()));
    return llir_json_encode_val(llir_val_map(dm));
}

LLIR_FN float* llir_dynvec_to_f32(const LlirDynVec* dv, size_t* out_n) {
    size_t n = dv ? dv->len : 0;
    *out_n = n;
    if (n == 0) return NULL;
    float* buf = (float*)malloc(n * sizeof(float));
    if (!buf) { *out_n = 0; return NULL; }
    for (size_t i = 0; i < n; i++) {
        buf[i] = (float)llir_val_to_flt(dv->items[i]);
    }
    return buf;
}

LLIR_FN LlirDynVec* llir_f32_to_dynvec(const float* buf, size_t n) {
    LlirDynVec* out = llir_dynvec_new();
    for (size_t i = 0; i < n && buf; i++) {
        llir_dynvec_push(out, llir_val_flt((double)buf[i]));
    }
    return out;
}

LLIR_FN int llir_gpu_exec_f32(
    const char* cl_src, const char* fn_name,
    const float* a, size_t na,
    const float* b, size_t nb,
    float* out, size_t nout,
    int is_matmul, llir_cl_uint m, llir_cl_uint k, llir_cl_uint n_cols
) {
    g_llir_gpu_last_opencl_error = 0;
    if (!llir_gpu_ensure()) { g_llir_gpu_last_opencl_error = 1; return 0; }
    if (!cl_src || !fn_name || !out || nout == 0 ||
        na > SIZE_MAX / sizeof(float) || nb > SIZE_MAX / sizeof(float) ||
        nout > SIZE_MAX / sizeof(float)) {
        g_llir_gpu_last_opencl_error = 2;
        return 0;
    }
    llir_cl_int err = 0;
    int ok = 0;
    size_t slen = strlen(cl_src);
    llir_cl_program prog = g_llir_gpu.create_prog(g_llir_gpu.ctx, 1, &cl_src, &slen, &err);
    if (!prog || err != 0) {
        g_llir_gpu_last_opencl_error = 3;
        goto cleanup_program;
    }
    if (g_llir_gpu.build_prog(prog, 1, &g_llir_gpu.dev, "", NULL, NULL) != 0) {
        g_llir_gpu_last_opencl_error = 4;
        goto cleanup_program;
    }
    llir_cl_kernel kern = g_llir_gpu.create_kernel(prog, fn_name, &err);
    if (!kern || err != 0) {
        g_llir_gpu_last_opencl_error = 5;
        goto cleanup_kernel;
    }

    llir_cl_mem ma = (a && na > 0) ? g_llir_gpu.create_buf(g_llir_gpu.ctx, 36ULL, na * sizeof(float), (void*)(uintptr_t)a, &err) : NULL;
    llir_cl_mem mb = (b && nb > 0) ? g_llir_gpu.create_buf(g_llir_gpu.ctx, 36ULL, nb * sizeof(float), (void*)(uintptr_t)b, &err) : NULL;
    llir_cl_mem mc = g_llir_gpu.create_buf(g_llir_gpu.ctx, 2ULL, nout * sizeof(float), NULL, &err);
    if (!mc || (a && na > 0 && !ma) || (b && nb > 0 && !mb)) {
        g_llir_gpu_last_opencl_error = 6;
        goto cleanup_buffers;
    }

    llir_cl_uint arg = 0;
    if (ma && g_llir_gpu.set_arg(kern, arg++, sizeof(llir_cl_mem), &ma) != 0) goto kernel_arg_error;
    if (mb && g_llir_gpu.set_arg(kern, arg++, sizeof(llir_cl_mem), &mb) != 0) goto kernel_arg_error;
    if (g_llir_gpu.set_arg(kern, arg++, sizeof(llir_cl_mem), &mc) != 0) goto kernel_arg_error;
    if (is_matmul) {
        if (g_llir_gpu.set_arg(kern, arg++, sizeof(llir_cl_uint), &m) != 0 ||
            g_llir_gpu.set_arg(kern, arg++, sizeof(llir_cl_uint), &k) != 0 ||
            g_llir_gpu.set_arg(kern, arg++, sizeof(llir_cl_uint), &n_cols) != 0) goto kernel_arg_error;
        size_t gsize[2] = { (size_t)m, (size_t)n_cols };
        if (g_llir_gpu.enqueue_nd(g_llir_gpu.queue, kern, 2, NULL, gsize, NULL, 0, NULL, NULL) != 0) {
            g_llir_gpu_last_opencl_error = 8;
            goto cleanup_buffers;
        }
    } else {
        llir_cl_uint cnt = (llir_cl_uint)nout;
        if (g_llir_gpu.set_arg(kern, arg++, sizeof(llir_cl_uint), &cnt) != 0) goto kernel_arg_error;
        size_t gsize = nout;
        if (g_llir_gpu.enqueue_nd(g_llir_gpu.queue, kern, 1, NULL, &gsize, NULL, 0, NULL, NULL) != 0) {
            g_llir_gpu_last_opencl_error = 8;
            goto cleanup_buffers;
        }
    }
    if (g_llir_gpu.finish(g_llir_gpu.queue) != 0) {
        g_llir_gpu_last_opencl_error = 9;
        goto cleanup_buffers;
    }
    if (g_llir_gpu.enqueue_read(g_llir_gpu.queue, mc, 1u, 0, nout * sizeof(float), out, 0, NULL, NULL) != 0) {
        g_llir_gpu_last_opencl_error = 10;
        goto cleanup_buffers;
    }
    ok = 1;

cleanup_buffers:
    if (ma && g_llir_gpu.rel_mem) g_llir_gpu.rel_mem(ma);
    if (mb && g_llir_gpu.rel_mem) g_llir_gpu.rel_mem(mb);
    if (mc && g_llir_gpu.rel_mem) g_llir_gpu.rel_mem(mc);
cleanup_kernel:
    if (kern && g_llir_gpu.rel_kernel) g_llir_gpu.rel_kernel(kern);
cleanup_program:
    if (prog && g_llir_gpu.rel_prog) g_llir_gpu.rel_prog(prog);
    return ok;

kernel_arg_error:
    g_llir_gpu_last_opencl_error = 7;
    goto cleanup_buffers;
}

LLIR_FN LlirDynVec* llir_gpu_vec_op(const LlirDynVec* a, const LlirDynVec* b, int op) {
    size_t na = 0, nb = 0;
    float* fa = llir_dynvec_to_f32(a, &na);
    float* fb = llir_dynvec_to_f32(b, &nb);
    size_t n = na < nb ? na : nb;
    if (n == 0) { free(fa); free(fb); return llir_dynvec_new(); }
    float* fc = (float*)calloc(n, sizeof(float));
    if (!fc) { free(fa); free(fb); return llir_dynvec_new(); }
    const char* src = (op == 0)
        ? "__kernel void llir_vop(__global const float* a, __global const float* b, __global float* c, uint n) { uint i = get_global_id(0); if (i < n) c[i] = a[i] + b[i]; }"
        : "__kernel void llir_vop(__global const float* a, __global const float* b, __global float* c, uint n) { uint i = get_global_id(0); if (i < n) c[i] = a[i] * b[i]; }";
    if (!llir_gpu_exec_f32(src, "llir_vop", fa, n, fb, n, fc, n, 0, 0, 0, 0)) {
        for (size_t i = 0; i < n; i++) fc[i] = (op == 0) ? (fa[i] + fb[i]) : (fa[i] * fb[i]);
    }
    LlirDynVec* res = llir_f32_to_dynvec(fc, n);
    free(fa); free(fb); free(fc);
    return res;
}



static void llir_cpu_matmul_f32(const float* fa, const float* fb, float* fc, size_t m, size_t k, size_t n) {
    const size_t tile = 32;
    for (size_t r0 = 0; r0 < m; r0 += tile) {
        size_t r_end = (r0 + tile < m) ? (r0 + tile) : m;
        for (size_t t0 = 0; t0 < k; t0 += tile) {
            size_t t_end = (t0 + tile < k) ? (t0 + tile) : k;
            for (size_t c0 = 0; c0 < n; c0 += tile) {
                size_t c_end = (c0 + tile < n) ? (c0 + tile) : n;
                for (size_t r = r0; r < r_end; r++) {
                    float* crow = fc + r * n;
                    const float* arow = fa + r * k;
                    for (size_t t = t0; t < t_end; t++) {
                        float av = arow[t];
                        const float* brow = fb + t * n;
                        size_t col = c0;
                        for (; col + 4 <= c_end; col += 4) {
                            crow[col]     += av * brow[col];
                            crow[col + 1] += av * brow[col + 1];
                            crow[col + 2] += av * brow[col + 2];
                            crow[col + 3] += av * brow[col + 3];
                        }
                        for (; col < c_end; col++) {
                            crow[col] += av * brow[col];
                        }
                    }
                }
            }
        }
    }
}

LLIR_FN double llir_gpu_dot(const LlirDynVec* a, const LlirDynVec* b) {
    if (!a || !b) return 0.0;
    size_t n = a->len < b->len ? a->len : b->len;
    if (n == 0) return 0.0;
    if (n >= 4096 && llir_gpu_available()) {
        LlirDynVec* prod = llir_gpu_vec_op(a, b, 1);
        double sum = 0.0;
        if (prod) {
            for (size_t i = 0; i < prod->len; i++) sum += llir_val_to_flt(prod->items[i]);
        }
        return sum;
    }
    double s0 = 0.0, s1 = 0.0, s2 = 0.0, s3 = 0.0;
    size_t i = 0;
    for (; i + 4 <= n; i += 4) {
        s0 += llir_val_to_flt(a->items[i])     * llir_val_to_flt(b->items[i]);
        s1 += llir_val_to_flt(a->items[i + 1]) * llir_val_to_flt(b->items[i + 1]);
        s2 += llir_val_to_flt(a->items[i + 2]) * llir_val_to_flt(b->items[i + 2]);
        s3 += llir_val_to_flt(a->items[i + 3]) * llir_val_to_flt(b->items[i + 3]);
    }
    double sum = (s0 + s1) + (s2 + s3);
    for (; i < n; i++) {
        sum += llir_val_to_flt(a->items[i]) * llir_val_to_flt(b->items[i]);
    }
    return sum;
}

LLIR_FN LlirDynVec* llir_gpu_matmul(const LlirDynVec* a, const LlirDynVec* b, int m, int k, int n) {
    g_llir_gpu_last_matmul_used_opencl = 0;
    if (m <= 0 || k <= 0 || n <= 0) return llir_dynvec_new();
    size_t um = (size_t)m, uk = (size_t)k, un = (size_t)n;
    if (um > SIZE_MAX / uk || uk > SIZE_MAX / un || um > SIZE_MAX / un) {
        llir_set_err("GPUMatMul dimension overflow");
        return llir_dynvec_new();
    }
    size_t need_a = um * uk;
    size_t need_b = uk * un;
    size_t need_c = um * un;
    if (need_c > SIZE_MAX / sizeof(float)) {
        llir_set_err("GPUMatMul allocation overflow");
        return llir_dynvec_new();
    }
    size_t na = 0, nb = 0;
    float* fa = llir_dynvec_to_f32(a, &na);
    float* fb = llir_dynvec_to_f32(b, &nb);
    if (na < need_a || nb < need_b) {
        free(fa); free(fb);
        llir_set_err("GPUMatMul dimension mismatch");
        return llir_dynvec_new();
    }
    float* fc = (float*)calloc(need_c, sizeof(float));
    if (!fc) { free(fa); free(fb); return llir_dynvec_new(); }
    const char* mm_src =
        "__kernel void llir_mm(__global const float* a, __global const float* b, __global float* c, uint M, uint K, uint N) {"
        "  uint r = get_global_id(0); uint col = get_global_id(1);"
        "  if (r < M && col < N) { float acc = 0.0f; for (uint t = 0; t < K; t++) acc += a[r*K+t]*b[t*N+col]; c[r*N+col] = acc; }"
        "}";
    const char* matmul_mode = getenv("LLIR_GPU_MATMUL");
    int force_cpu = matmul_mode && strcmp(matmul_mode, "cpu") == 0;
    uint64_t min_ops = llir_gpu_matmul_min_ops();
    int use_gpu = !force_cpu && ((double)um * (double)uk * (double)un >= (double)min_ops);
    int gpu_ok = use_gpu && llir_gpu_exec_f32(
        mm_src, "llir_mm", fa, need_a, fb, need_b, fc, need_c,
        1, (llir_cl_uint)m, (llir_cl_uint)k, (llir_cl_uint)n);
    g_llir_gpu_last_matmul_used_opencl = gpu_ok;
    if (!gpu_ok) {
        llir_cpu_matmul_f32(fa, fb, fc, um, uk, un);
    }
    const char* bench_env = getenv("LLIR_GPU_BENCH");
    if (bench_env && strcmp(bench_env, "1") == 0) {
        const char* reason = force_cpu ? "forced" : (!use_gpu ? "below-threshold" : (!g_llir_gpu.ok ? "gpu-unavailable" : "opencl-failed"));
        const char* device = (g_llir_gpu.ok && g_llir_gpu.device_name[0]) ? g_llir_gpu.device_name : "not-probed";
        if (gpu_ok) {
            printf("[LLIR_MATMUL_BACKEND:opencl-gpu device=%s reason=opencl]\n", device);
        } else if (use_gpu && g_llir_gpu.ok) {
            printf("[LLIR_MATMUL_BACKEND:cpu-tiled device=%s reason=opencl-failed-%d]\n",
                   device, g_llir_gpu_last_opencl_error);
        } else {
            printf("[LLIR_MATMUL_BACKEND:cpu-tiled device=%s reason=%s]\n", device, reason);
        }
    }
    LlirDynVec* res = llir_f32_to_dynvec(fc, need_c);
    free(fa); free(fb); free(fc);
    return res;
}

LLIR_FN LlirDynVec* llir_gpu_kernel(const char* cl_src, const char* fn_name, const LlirDynVec* a, const LlirDynVec* b) {
    size_t na = 0, nb = 0;
    float* fa = llir_dynvec_to_f32(a, &na);
    float* fb = b ? llir_dynvec_to_f32(b, &nb) : NULL;
    size_t n = b ? (na < nb ? na : nb) : na;
    if (n == 0) { free(fa); free(fb); return llir_dynvec_new(); }
    float* fc = (float*)calloc(n, sizeof(float));
    if (!fc) { free(fa); free(fb); return llir_dynvec_new(); }
    if (!llir_gpu_exec_f32(cl_src, fn_name, fa, n, fb, fb ? n : 0, fc, n, 0, 0, 0, 0)) {
        llir_set_err("GPUKernel compile or execution failed");
        free(fa); free(fb); free(fc);
        return llir_dynvec_new();
    }
    LlirDynVec* res = llir_f32_to_dynvec(fc, n);
    free(fa); free(fb); free(fc);
    return res;
}


#endif
