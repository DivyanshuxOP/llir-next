#ifndef LLIR_ANDROID_NET_H
#define LLIR_ANDROID_NET_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#define LLIR_ANDROID_UDP_MAX_BYTES 1400U
#define LLIR_ANDROID_NET_MAX_TIMEOUT_MS 30000

enum LlirAndroidNetStatus {
    LLIR_ANDROID_NET_OK = 0,
    LLIR_ANDROID_NET_ERR_PERMISSION_DENIED = -10,
    LLIR_ANDROID_NET_ERR_INVALID_ARG = -11,
    LLIR_ANDROID_NET_ERR_TIMEOUT = -12,
    LLIR_ANDROID_NET_ERR_INTERFACE_LOST = -13,
    LLIR_ANDROID_NET_ERR_CANCELLED = -14,
    LLIR_ANDROID_NET_ERR_IO = -15,
    LLIR_ANDROID_NET_ERR_STALE_HANDLE = -16
};

typedef void (*LlirAndroidNsdCallbackFn)(
    const char* service_name,
    const char* host_ip,
    uint16_t port,
    void* user_data
);

typedef struct LlirAndroidNetCtx {
    int32_t api_level;
    int32_t has_local_net_perm;
    int32_t interface_up;
    int32_t cancelled;
    uint64_t generation;
    uint64_t tx_packets;
    uint64_t nsd_calls;
} LlirAndroidNetCtx;

typedef struct LlirAndroidUdpSocket {
    int fd;
    uint16_t bound_port;
} LlirAndroidUdpSocket;

void llir_android_net_init(LlirAndroidNetCtx* ctx, int32_t api_level, uint64_t generation);
void llir_android_net_set_permission(LlirAndroidNetCtx* ctx, int32_t granted);
void llir_android_net_set_interface(LlirAndroidNetCtx* ctx, int32_t up);
void llir_android_net_cancel(LlirAndroidNetCtx* ctx);
int32_t llir_android_net_check_permission(const LlirAndroidNetCtx* ctx);

int32_t llir_android_udp_open(
    LlirAndroidNetCtx* ctx,
    LlirAndroidUdpSocket* out_sock,
    const char* bind_ip,
    uint16_t port
);
int32_t llir_android_udp_send(
    LlirAndroidNetCtx* ctx,
    LlirAndroidUdpSocket* sock,
    const char* dst_ip,
    uint16_t dst_port,
    const uint8_t* data,
    size_t len
);
int32_t llir_android_udp_recv(
    LlirAndroidNetCtx* ctx,
    LlirAndroidUdpSocket* sock,
    uint8_t* buf,
    size_t buf_cap,
    size_t* out_len,
    int32_t timeout_ms
);
void llir_android_udp_close(LlirAndroidUdpSocket* sock);

int32_t llir_android_nsd_browse(
    LlirAndroidNetCtx* ctx,
    uint64_t expected_gen,
    const char* service_type,
    LlirAndroidNsdCallbackFn cb,
    void* user_data
);

#ifdef __cplusplus
}
#endif
#endif
