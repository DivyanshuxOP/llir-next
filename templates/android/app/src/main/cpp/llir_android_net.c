#if !defined(_WIN32) && !defined(_POSIX_C_SOURCE)
#define _POSIX_C_SOURCE 200809L
#endif

#include "llir_android_net.h"
#include <string.h>

#ifdef _WIN32
#include <winsock2.h>
#include <ws2tcpip.h>
typedef SOCKET llir_udp_fd_t;
#define LLIR_UDP_INVALID INVALID_SOCKET
#else
#include <arpa/inet.h>
#include <errno.h>
#include <netinet/in.h>
#include <poll.h>
#include <sys/socket.h>
#include <unistd.h>
typedef int llir_udp_fd_t;
#define LLIR_UDP_INVALID (-1)
#endif

static int32_t llir_android_net_preflight(const LlirAndroidNetCtx* ctx) {
    if (!ctx) return LLIR_ANDROID_NET_ERR_INVALID_ARG;
    if (ctx->cancelled) return LLIR_ANDROID_NET_ERR_CANCELLED;
    if (!ctx->has_local_net_perm) return LLIR_ANDROID_NET_ERR_PERMISSION_DENIED;
    if (!ctx->interface_up) return LLIR_ANDROID_NET_ERR_INTERFACE_LOST;
    return LLIR_ANDROID_NET_OK;
}

void llir_android_net_init(LlirAndroidNetCtx* ctx, int32_t api_level, uint64_t generation) {
    if (!ctx) return;
    memset(ctx, 0, sizeof(*ctx));
    ctx->api_level = api_level;
    ctx->generation = generation ? generation : 1U;
    ctx->interface_up = 1;
}

void llir_android_net_set_permission(LlirAndroidNetCtx* ctx, int32_t granted) {
    if (!ctx) return;
    ctx->has_local_net_perm = granted ? 1 : 0;
}

void llir_android_net_set_interface(LlirAndroidNetCtx* ctx, int32_t up) {
    if (!ctx) return;
    ctx->interface_up = up ? 1 : 0;
}

void llir_android_net_cancel(LlirAndroidNetCtx* ctx) {
    if (!ctx) return;
    ctx->cancelled = 1;
}

int32_t llir_android_net_check_permission(const LlirAndroidNetCtx* ctx) {
    if (!ctx) return LLIR_ANDROID_NET_ERR_INVALID_ARG;
    if (!ctx->has_local_net_perm) return LLIR_ANDROID_NET_ERR_PERMISSION_DENIED;
    return LLIR_ANDROID_NET_OK;
}

int32_t llir_android_udp_open(
    LlirAndroidNetCtx* ctx,
    LlirAndroidUdpSocket* out_sock,
    const char* bind_ip,
    uint16_t port
) {
    if (!out_sock || !bind_ip) return LLIR_ANDROID_NET_ERR_INVALID_ARG;
    out_sock->fd = -1;
    out_sock->bound_port = 0;

    int32_t pre = llir_android_net_preflight(ctx);
    if (pre != LLIR_ANDROID_NET_OK) return pre;

    struct sockaddr_in addr;
    memset(&addr, 0, sizeof(addr));
    addr.sin_family = AF_INET;
    addr.sin_port = htons(port);
    if (inet_pton(AF_INET, bind_ip, &addr.sin_addr) != 1) {
        return LLIR_ANDROID_NET_ERR_INVALID_ARG;
    }

#ifdef _WIN32
    WSADATA wsa;
    if (WSAStartup(MAKEWORD(2, 2), &wsa) != 0) return LLIR_ANDROID_NET_ERR_IO;
#endif

    llir_udp_fd_t fd = socket(AF_INET, SOCK_DGRAM, IPPROTO_UDP);
    if (fd == LLIR_UDP_INVALID) return LLIR_ANDROID_NET_ERR_IO;

    int reuse = 1;
    setsockopt(fd, SOL_SOCKET, SO_REUSEADDR, (const char*)&reuse, sizeof(reuse));

    if (bind(fd, (const struct sockaddr*)&addr, sizeof(addr)) != 0) {
#ifdef _WIN32
        closesocket(fd);
#else
        close(fd);
#endif
        return LLIR_ANDROID_NET_ERR_IO;
    }

    struct sockaddr_in actual;
    socklen_t alen = (socklen_t)sizeof(actual);
    if (getsockname(fd, (struct sockaddr*)&actual, &alen) == 0) {
        out_sock->bound_port = ntohs(actual.sin_port);
    }
    out_sock->fd = (int)fd;
    return LLIR_ANDROID_NET_OK;
}

int32_t llir_android_udp_send(
    LlirAndroidNetCtx* ctx,
    LlirAndroidUdpSocket* sock,
    const char* dst_ip,
    uint16_t dst_port,
    const uint8_t* data,
    size_t len
) {
    if (!sock || sock->fd < 0 || !dst_ip || dst_port == 0U || (!data && len > 0U)) {
        return LLIR_ANDROID_NET_ERR_INVALID_ARG;
    }
    if (len == 0U || len > LLIR_ANDROID_UDP_MAX_BYTES) {
        return LLIR_ANDROID_NET_ERR_INVALID_ARG;
    }
    int32_t pre = llir_android_net_preflight(ctx);
    if (pre != LLIR_ANDROID_NET_OK) return pre;

    struct sockaddr_in dst;
    memset(&dst, 0, sizeof(dst));
    dst.sin_family = AF_INET;
    dst.sin_port = htons(dst_port);
    if (inet_pton(AF_INET, dst_ip, &dst.sin_addr) != 1) {
        return LLIR_ANDROID_NET_ERR_INVALID_ARG;
    }

    int sent = (int)sendto(
        (llir_udp_fd_t)sock->fd,
        (const char*)data,
        (int)len,
        0,
        (const struct sockaddr*)&dst,
        sizeof(dst)
    );
    if (sent != (int)len) return LLIR_ANDROID_NET_ERR_IO;
    ctx->tx_packets += 1U;
    return LLIR_ANDROID_NET_OK;
}

int32_t llir_android_udp_recv(
    LlirAndroidNetCtx* ctx,
    LlirAndroidUdpSocket* sock,
    uint8_t* buf,
    size_t buf_cap,
    size_t* out_len,
    int32_t timeout_ms
) {
    if (!sock || sock->fd < 0 || !buf || buf_cap == 0U || !out_len ||
        timeout_ms <= 0 || timeout_ms > LLIR_ANDROID_NET_MAX_TIMEOUT_MS) {
        return LLIR_ANDROID_NET_ERR_INVALID_ARG;
    }
    *out_len = 0;
    int32_t pre = llir_android_net_preflight(ctx);
    if (pre != LLIR_ANDROID_NET_OK) return pre;

#ifdef _WIN32
    WSAPOLLFD pfd;
    pfd.fd = (SOCKET)sock->fd;
    pfd.events = POLLRDNORM;
    pfd.revents = 0;
    int pr = WSAPoll(&pfd, 1, timeout_ms);
#else
    struct pollfd pfd;
    pfd.fd = sock->fd;
    pfd.events = POLLIN;
    pfd.revents = 0;
    int pr;
    do {
        pr = poll(&pfd, 1, timeout_ms);
    } while (pr < 0 && errno == EINTR);
#endif
    if (pr == 0) return LLIR_ANDROID_NET_ERR_TIMEOUT;
    if (pr < 0) return LLIR_ANDROID_NET_ERR_IO;

#ifdef _WIN32
    int recvd = (int)recvfrom((llir_udp_fd_t)sock->fd, (char*)buf, (int)buf_cap, 0, NULL, NULL);
    if (recvd < 0) return LLIR_ANDROID_NET_ERR_IO;
#else
    int recvd = (int)recvfrom((llir_udp_fd_t)sock->fd, (char*)buf, (int)buf_cap, MSG_TRUNC, NULL, NULL);
    if (recvd < 0 || (size_t)recvd > buf_cap) return LLIR_ANDROID_NET_ERR_IO;
#endif
    *out_len = (size_t)recvd;
    return LLIR_ANDROID_NET_OK;
}

void llir_android_udp_close(LlirAndroidUdpSocket* sock) {
    if (!sock || sock->fd < 0) return;
#ifdef _WIN32
    closesocket((SOCKET)sock->fd);
#else
    close(sock->fd);
#endif
    sock->fd = -1;
    sock->bound_port = 0;
}

int32_t llir_android_nsd_browse(
    LlirAndroidNetCtx* ctx,
    uint64_t expected_gen,
    const char* service_type,
    LlirAndroidNsdCallbackFn cb,
    void* user_data
) {
    if (!service_type || service_type[0] == '\0' || !cb) {
        return LLIR_ANDROID_NET_ERR_INVALID_ARG;
    }
    int32_t pre = llir_android_net_preflight(ctx);
    if (pre != LLIR_ANDROID_NET_OK) return pre;
    if (expected_gen == 0U || expected_gen != ctx->generation) {
        return LLIR_ANDROID_NET_ERR_STALE_HANDLE;
    }
    ctx->nsd_calls += 1U;
    (void)user_data;
    return LLIR_ANDROID_NET_OK;
}
