#include <stdint.h>

#ifdef _WIN32
#define ADAPTER_EXPORT __declspec(dllexport)
#else
#define ADAPTER_EXPORT __attribute__((visibility("default")))
#endif

ADAPTER_EXPORT int32_t adapter_v1_version(void) {
    return 100; /* pinned v1.0.0 */
}

ADAPTER_EXPORT int32_t adapter_v1_clamp_add(int32_t a, int32_t b) {
    int64_t sum = (int64_t)a + (int64_t)b;
    if (sum > 1000) return 1000;
    if (sum < -1000) return -1000;
    return (int32_t)sum;
}
