#include "rt_prelude.h"

/* =========================================================================
 * 6. HTTP Request Parser (llir_http_parse)
 * ========================================================================= */

/* LlirHttpRequest defined in rt_prelude.h */

LLIR_FN int llir_ascii_strncasecmp(const char* a, const char* b, size_t n) {
    for (size_t i = 0; i < n; i++) {
        unsigned char ca = (unsigned char)tolower((unsigned char)a[i]);
        unsigned char cb = (unsigned char)tolower((unsigned char)b[i]);
        if (ca != cb) {
            return (int)ca - (int)cb;
        }
        if (ca == '\0') {
            return 0;
        }
    }
    return 0;
}

LLIR_FN int llir_http_valid_field_name(const char* name, size_t len) {
    if (!name || len == 0) return 0;
    for (size_t i = 0; i < len; i++) {
        unsigned char c = (unsigned char)name[i];
        if (c != '\0' && ((c >= '0' && c <= '9') ||
            (c >= 'A' && c <= 'Z') ||
            (c >= 'a' && c <= 'z') ||
            strchr("!#$%&'*+-.^_`|~", (int)c) != NULL)) {
            continue;
        }
        return 0;
    }
    return 1;
}

LLIR_FN LlirHttpRequest* llir_http_make_invalid(void) {
    LlirHttpRequest* req = (LlirHttpRequest*)llir_scratch_alloc(sizeof(LlirHttpRequest));
    if (!req) {
        return NULL;
    }
    req->method = "";
    req->path = "";
    req->body = "";
    req->body_len = 0;
    req->valid = 0;
    return req;
}

/* LlirHttpRequestExt defined in rt_prelude.h */

LLIR_FN LlirHttpRequest* llir_http_parse(const char* buf, size_t len) {
    if (!buf || len == 0) {
        return llir_http_make_invalid();
    }

    size_t line_end = 0;
    int found_nl = 0;
    while (line_end < len) {
        if (buf[line_end] == '\n') {
            found_nl = 1;
            break;
        }
        if (buf[line_end] == '\0') {
            return llir_http_make_invalid();
        }
        line_end++;
    }
    if (!found_nl) {
        return llir_http_make_invalid();
    }
    size_t line_clean_end = line_end;
    if (line_clean_end > 0 && buf[line_clean_end - 1] == '\r') {
        line_clean_end--;
    }

    size_t i = 0;
    size_t m_start = 0;
    while (i < line_clean_end && buf[i] != ' ') {
        unsigned char c = (unsigned char)buf[i];
        if (!isupper(c) && c != '-' && c != '_') {
            return llir_http_make_invalid();
        }
        i++;
    }
    size_t m_len = i - m_start;
    if (m_len == 0 || i >= line_clean_end) {
        return llir_http_make_invalid();
    }
    while (i < line_clean_end && buf[i] == ' ') {
        i++;
    }

    size_t t_start = i;
    while (i < line_clean_end && buf[i] != ' ') {
        i++;
    }
    size_t t_len = i - t_start;
    if (t_len == 0 || buf[t_start] != '/') {
        return llir_http_make_invalid();
    }
    size_t path_len = t_len;
    for (size_t k = 0; k < t_len; k++) {
        if (buf[t_start + k] == '?') {
            path_len = k;
            break;
        }
    }
    if (path_len == 0) {
        return llir_http_make_invalid();
    }

    while (i < line_clean_end && buf[i] == ' ') {
        i++;
    }

    size_t v_len = line_clean_end - i;
    if (v_len < 7 || memcmp(buf + i, "HTTP/", 5) != 0) {
        return llir_http_make_invalid();
    }

    size_t hdr_pos = line_end + 1;
    size_t body_offset = 0;
    int found_eoh = 0;
    int has_content_length = 0;
    size_t content_length = 0;

    while (hdr_pos < len) {
        if (buf[hdr_pos] == '\n') {
            body_offset = hdr_pos + 1;
            found_eoh = 1;
            break;
        }
        if (hdr_pos + 1 < len && buf[hdr_pos] == '\r' && buf[hdr_pos + 1] == '\n') {
            body_offset = hdr_pos + 2;
            found_eoh = 1;
            break;
        }

        size_t h_end = hdr_pos;
        while (h_end < len && buf[h_end] != '\n') {
            if (buf[h_end] == '\0') {
                return llir_http_make_invalid();
            }
            h_end++;
        }
        if (h_end >= len) {
            return llir_http_make_invalid();
        }
        size_t h_clean_end = h_end;
        if (h_clean_end > hdr_pos && buf[h_clean_end - 1] == '\r') {
            h_clean_end--;
        }

        size_t h_len = h_clean_end - hdr_pos;
        const char* h_colon = (const char*)memchr(buf + hdr_pos, ':', h_len);
        if (h_len == 0 || memchr(buf + hdr_pos, '\r', h_len) != NULL || !h_colon ||
            !llir_http_valid_field_name(buf + hdr_pos, (size_t)(h_colon - (buf + hdr_pos)))) {
            return llir_http_make_invalid();
        }
        if (h_len >= 18 && llir_ascii_strncasecmp(buf + hdr_pos, "Transfer-Encoding:", 18) == 0) {
            /* Disallow Transfer-Encoding to prevent CL.TE / TE.CL HTTP request smuggling */
            return llir_http_make_invalid();
        }
        if (h_len >= 15 && llir_ascii_strncasecmp(buf + hdr_pos, "Content-Length:", 15) == 0) {
            if (has_content_length) {
                /* Reject duplicate Content-Length headers to prevent CL.CL smuggling */
                return llir_http_make_invalid();
            }
            size_t p = hdr_pos + 15;
            while (p < h_clean_end && (buf[p] == ' ' || buf[p] == '\t')) {
                p++;
            }
            if (p >= h_clean_end || buf[p] < '0' || buf[p] > '9') {
                return llir_http_make_invalid();
            }
            size_t cl = 0;
            while (p < h_clean_end && buf[p] >= '0' && buf[p] <= '9') {
                size_t d = (size_t)(buf[p] - '0');
                if (cl > (SIZE_MAX - d) / 10) {
                    return llir_http_make_invalid();
                }
                cl = cl * 10 + d;
                p++;
            }
            while (p < h_clean_end && (buf[p] == ' ' || buf[p] == '\t')) {
                p++;
            }
            if (p != h_clean_end) {
                return llir_http_make_invalid();
            }
            has_content_length = 1;
            content_length = cl;
        }

        hdr_pos = h_end + 1;
    }

    if (!found_eoh) {
        return llir_http_make_invalid();
    }

    size_t remaining = (body_offset <= len) ? (len - body_offset) : 0;
    if (has_content_length && content_length > remaining) {
        return llir_http_make_invalid();
    }
    size_t actual_body_len = has_content_length ? content_length : remaining;

    LlirHttpRequestExt* ext = (LlirHttpRequestExt*)llir_scratch_alloc(sizeof(LlirHttpRequestExt));
    if (!ext) {
        return NULL;
    }

    size_t q_len = (path_len < t_len && buf[t_start + path_len] == '?')
        ? (t_len - path_len - 1)
        : 0;
    size_t hdr_block_start = line_end + 1;
    size_t hdr_block_len = (body_offset >= hdr_block_start) ? (body_offset - hdr_block_start) : 0;

    char* method_str = (char*)llir_scratch_alloc(m_len + 1);
    char* path_str = (char*)llir_scratch_alloc(path_len + 1);
    char* query_str = (char*)llir_scratch_alloc(q_len + 1);
    char* hdr_str = (char*)llir_scratch_alloc(hdr_block_len + 1);
    char* body_str = (char*)llir_scratch_alloc(actual_body_len + 1);
    if (!method_str || !path_str || !query_str || !hdr_str || !body_str) {
        return llir_http_make_invalid();
    }

    memcpy(method_str, buf + m_start, m_len);
    method_str[m_len] = '\0';

    memcpy(path_str, buf + t_start, path_len);
    path_str[path_len] = '\0';

    if (q_len > 0) {
        memcpy(query_str, buf + t_start + path_len + 1, q_len);
    }
    query_str[q_len] = '\0';

    if (hdr_block_len > 0) {
        memcpy(hdr_str, buf + hdr_block_start, hdr_block_len);
    }
    hdr_str[hdr_block_len] = '\0';

    if (actual_body_len > 0) {
        memcpy(body_str, buf + body_offset, actual_body_len);
    }
    body_str[actual_body_len] = '\0';

    ext->base.method = method_str;
    ext->base.path = path_str;
    ext->base.body = body_str;
    ext->base.body_len = actual_body_len;
    ext->base.valid = 1;
    ext->magic = LLIR_HTTP_EXT_MAGIC;
    ext->query = query_str;
    ext->headers_raw = hdr_str;
    ext->headers_len = hdr_block_len;
    return &ext->base;
}


#ifdef LLIR_OS_RUNTIME
LLIR_FN void llir_s3_load_sym(llir_s3_lib_t lib, const char* name, void* dst, size_t sz) {
#ifdef _WIN32
    FARPROC p = GetProcAddress(lib, name);
    memcpy(dst, &p, sz);
#else
    void* p = dlsym(lib, name);
    memcpy(dst, &p, sz);
#endif
}

LLIR_GLOBAL volatile sig_atomic_t g_llir_stop = 0;

static void llir_sig_handler(int sig) {
    (void)sig;
    g_llir_stop = 1;
}

LLIR_FN void llir_install_sig_handlers(void) {
    signal(SIGINT, llir_sig_handler);
#ifdef SIGTERM
    signal(SIGTERM, llir_sig_handler);
#endif
}

typedef struct LlirUrlParts {
    int is_tls;
    int port;
    char host[256];
    char path[1024];
} LlirUrlParts;

LLIR_FN int llir_parse_url(const char* url, LlirUrlParts* out) {
    if (!url || !out) return 0;
    memset(out, 0, sizeof(*out));
    const char* p = url;
    if (llir_ascii_strncasecmp(p, "https://", 8) == 0 || llir_ascii_strncasecmp(p, "wss://", 6) == 0) {
        out->is_tls = 1;
        out->port = 443;
        p = strchr(p, '/') + 2;
    } else if (llir_ascii_strncasecmp(p, "http://", 7) == 0 || llir_ascii_strncasecmp(p, "ws://", 5) == 0) {
        out->is_tls = 0;
        out->port = 80;
        p = strchr(p, '/') + 2;
    } else {
        return 0;
    }
    const char* slash = strchr(p, '/');
    const char* qm = strchr(p, '?');
    const char* frag = strchr(p, '#');
    const char* host_end = slash;
    if (qm && (!host_end || qm < host_end)) host_end = qm;
    if (frag && (!host_end || frag < host_end)) host_end = frag;
    if (!host_end) host_end = p + strlen(p);

    for (const char* c = p; c < host_end; c++) {
        if (*c == '@') return 0; /* Reject userinfo authority confusion */
    }

    const char* hstart = p;
    const char* hstop = host_end;
    const char* colon = NULL;
    if (*p == '[') {
        const char* rb = (const char*)memchr(p + 1, ']', (size_t)(host_end - p - 1));
        if (!rb) return 0;
        hstart = p + 1;
        hstop = rb;
        if (rb + 1 < host_end) {
            if (rb[1] != ':') return 0;
            colon = rb + 1;
        }
    } else {
        for (const char* c = p; c < host_end; c++) {
            if (*c == ':') { colon = c; hstop = c; break; }
        }
    }
    size_t hlen = (size_t)(hstop - hstart);
    if (hlen == 0 || hlen >= sizeof(out->host)) return 0;
    memcpy(out->host, hstart, hlen);
    out->host[hlen] = '\0';
    if (colon) {
        if (colon + 1 >= host_end) return 0;
        long pt = 0;
        for (const char* d = colon + 1; d < host_end; d++) {
            if (*d < '0' || *d > '9') return 0;
            pt = pt * 10 + (*d - '0');
            if (pt > 65535) return 0;
        }
        if (pt <= 0) return 0;
        out->port = (int)pt;
    }
    const char* target = NULL;
    int prefix_slash = 0;
    if (*host_end == '/') {
        target = host_end;
    } else if (*host_end == '?') {
        target = host_end;
        prefix_slash = 1;
    }
    if (target) {
        const char* target_end = strchr(target, '#');
        if (!target_end) target_end = target + strlen(target);
        size_t target_len = (size_t)(target_end - target);
        if (prefix_slash) {
            if (target_len >= sizeof(out->path) - 1) return 0;
            out->path[0] = '/';
            memcpy(out->path + 1, target, target_len);
            out->path[target_len + 1] = '\0';
        } else {
            if (target_len >= sizeof(out->path)) return 0;
            memcpy(out->path, target, target_len);
            out->path[target_len] = '\0';
        }
    } else {
        out->path[0] = '/';
        out->path[1] = '\0';
    }
    return 1;
}

LLIR_FN int llir_private_net_blocked(void) {
#ifdef LLIR_BLOCK_PRIVATE_NET
    return 1;
#else
    const char* v = getenv("LLIR_BLOCK_PRIVATE_NET");
    return (v && v[0] == '1' && v[1] == '\0') ? 1 : 0;
#endif
}

LLIR_FN int llir_ipv4_is_private(uint32_t ip_be) {
    uint32_t ip = ntohl(ip_be);
    uint8_t b0 = (uint8_t)((ip >> 24) & 0xFFu);
    uint8_t b1 = (uint8_t)((ip >> 16) & 0xFFu);
    uint8_t b2 = (uint8_t)((ip >> 8) & 0xFFu);
    if (b0 == 0) return 1;                                /* 0.0.0.0/8 */
    if (b0 == 10) return 1;                               /* 10.0.0.0/8 */
    if (b0 == 100 && b1 >= 64 && b1 <= 127) return 1;     /* 100.64.0.0/10 CGNAT */
    if (b0 == 127) return 1;                              /* 127.0.0.0/8 loopback */
    if (b0 == 169 && b1 == 254) return 1;                 /* 169.254.0.0/16 link-local / cloud metadata */
    if (b0 == 172 && b1 >= 16 && b1 <= 31) return 1;      /* 172.16.0.0/12 */
    if (b0 == 192 && b1 == 0 && b2 == 0) return 1;        /* 192.0.0.0/24 */
    if (b0 == 192 && b1 == 0 && b2 == 2) return 1;        /* TEST-NET-1 */
    if (b0 == 192 && b1 == 88 && b2 == 99) return 1;     /* deprecated 6to4 relay */
    if (b0 == 192 && b1 == 168) return 1;                 /* 192.168.0.0/16 */
    if (b0 == 198 && (b1 == 18 || b1 == 19)) return 1;    /* 198.18.0.0/15 */
    if (b0 == 198 && b1 == 51 && b2 == 100) return 1;    /* TEST-NET-2 */
    if (b0 == 203 && b1 == 0 && b2 == 113) return 1;     /* TEST-NET-3 */
    if (b0 >= 224) return 1;                              /* multicast / reserved / broadcast */
    return 0;
}

LLIR_FN int llir_sockaddr_is_private(const struct sockaddr* sa) {
    if (!sa) return 1;
    if (sa->sa_family == AF_INET) {
        const struct sockaddr_in* in4 = (const struct sockaddr_in*)sa;
        return llir_ipv4_is_private(in4->sin_addr.s_addr);
    }
    if (sa->sa_family == AF_INET6) {
        const struct sockaddr_in6* in6 = (const struct sockaddr_in6*)sa;
        const uint8_t* a = (const uint8_t*)in6->sin6_addr.s6_addr;
        static const uint8_t zeros16[16] = {0};
        if (memcmp(a, zeros16, 16) == 0) return 1; /* :: */
        static const uint8_t loop16[16] = {0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,1};
        if (memcmp(a, loop16, 16) == 0) return 1;  /* ::1 */
        if ((a[0] & 0xFEu) == 0xFCu) return 1;     /* fc00::/7 ULA */
        if (a[0] == 0xFEu && (a[1] & 0xC0u) == 0x80u) return 1; /* fe80::/10 link-local */
        if (a[0] == 0xFEu && (a[1] & 0xC0u) == 0xC0u) return 1; /* fec0::/10 site-local */
        if (a[0] == 0xFFu) return 1;               /* ff00::/8 multicast */
        static const uint8_t compat_prefix[12] = {0};
        if (memcmp(a, compat_prefix, sizeof(compat_prefix)) == 0) return 1; /* ::/96 */
        static const uint8_t v4map[12] = {0,0,0,0,0,0,0,0,0,0,0xFF,0xFF};
        if (memcmp(a, v4map, 12) == 0) {
            uint32_t v4_be;
            memcpy(&v4_be, a + 12, 4);
            return llir_ipv4_is_private(v4_be);
        }

        static const uint8_t nat64_wkp[12] = {0x00,0x64,0xFF,0x9B,0,0,0,0,0,0,0,0};
        if (memcmp(a, nat64_wkp, sizeof(nat64_wkp)) == 0) {
            uint32_t v4_be;
            memcpy(&v4_be, a + 12, 4);
            return llir_ipv4_is_private(v4_be);
        }
        static const uint8_t nat64_local[6] = {0x00,0x64,0xFF,0x9B,0x00,0x01};
        if (memcmp(a, nat64_local, sizeof(nat64_local)) == 0) return 1; /* 64:ff9b:1::/48 */

        if (a[0] == 0x20u && a[1] == 0x02u) { /* 2002::/16 embeds IPv4 in bytes 2..5 */
            uint32_t v4_be;
            memcpy(&v4_be, a + 2, 4);
            if (llir_ipv4_is_private(v4_be)) return 1;
        }

        static const uint8_t discard_only[8] = {0x01,0x00,0,0,0,0,0,0};
        static const uint8_t dummy_prefix[8] = {0x01,0x00,0,0,0,0,0,0x01};
        if (memcmp(a, discard_only, sizeof(discard_only)) == 0 ||
            memcmp(a, dummy_prefix, sizeof(dummy_prefix)) == 0) return 1;

        static const uint8_t doc_2001[4] = {0x20,0x01,0x0D,0xB8};
        static const uint8_t bench_2001_2[6] = {0x20,0x01,0x00,0x02,0,0};
        if (memcmp(a, doc_2001, sizeof(doc_2001)) == 0 ||
            memcmp(a, bench_2001_2, sizeof(bench_2001_2)) == 0) return 1;
        if (a[0] == 0x20u && a[1] == 0x01u && (a[2] & 0xFEu) == 0) {
            static const uint8_t zero_tail[11] = {0};
            int globally_allocated =
                (a[2] == 0 && a[3] == 1 && memcmp(a + 4, zero_tail, sizeof(zero_tail)) == 0 &&
                    (a[15] == 1 || a[15] == 2 || a[15] == 3)) ||
                (a[2] == 0 && a[3] == 3) ||
                (a[2] == 0 && a[3] == 4 && a[4] == 1 && a[5] == 0x12u) ||
                (a[2] == 0 && a[3] >= 0x20u && a[3] <= 0x3Fu);
            if (!globally_allocated) return 1; /* 2001::/23 except global IETF allocations */
        }
        if (a[0] == 0x20u && a[1] == 0x01u && a[2] == 0 && a[3] == 0) return 1; /* 2001::/32 Teredo */
        if (a[0] == 0x20u && a[1] == 0x01u && a[2] == 0 && (a[3] & 0xF0u) == 0x10u) return 1; /* 2001:10::/28 ORCHIDv1 */
        if (a[0] == 0x5Fu && a[1] == 0) return 1; /* 5f00::/16 SRv6 SIDs */
        if (a[0] == 0x3Fu && a[1] == 0xFFu && (a[2] & 0xF0u) == 0) return 1; /* 3fff::/20 docs */
        return 0;
    }
    return 1;
}

LLIR_FN int llir_host_resolves_private_ipv4(const char* host, int port) {
    if (!host || host[0] == '\0') return 0;
    struct addrinfo hints = {0}, *res = NULL;
    hints.ai_family = AF_INET;
    hints.ai_socktype = SOCK_STREAM;
    char port_s[16];
    snprintf(port_s, sizeof(port_s), "%d", port);
    if (getaddrinfo(host, port_s, &hints, &res) != 0 || !res) return 0;
    int blocked = 0;
    for (struct addrinfo* cur = res; cur != NULL; cur = cur->ai_next) {
        if (cur->ai_family == AF_INET && llir_sockaddr_is_private(cur->ai_addr)) {
            blocked = 1;
            break;
        }
    }
    freeaddrinfo(res);
    return blocked;
}

LLIR_FN int llir_resolve_validate_host(const char* host, int port, int block_private, char* ip_buf, size_t ip_cap) {
    if (!host || host[0] == '\0') return 0;
    struct addrinfo hints = {0}, *res = NULL;
    hints.ai_family = AF_UNSPEC;
    hints.ai_socktype = SOCK_STREAM;
    char port_s[16];
    snprintf(port_s, sizeof(port_s), "%d", port);
    if (getaddrinfo(host, port_s, &hints, &res) != 0 || !res) {
        return 0;
    }
    if (block_private && llir_host_resolves_private_ipv4(host, port)) {
        freeaddrinfo(res);
        return 0;
    }
    int found = 0;
    for (struct addrinfo* cur = res; cur != NULL; cur = cur->ai_next) {
        if (cur->ai_family != AF_INET && cur->ai_family != AF_INET6) continue;
        if (block_private && llir_sockaddr_is_private(cur->ai_addr)) {
            freeaddrinfo(res);
            return 0;
        }
        if (!found && ip_buf && ip_cap > 0) {
            const void* src = (cur->ai_family == AF_INET)
                ? (const void*)&((const struct sockaddr_in*)cur->ai_addr)->sin_addr
                : (const void*)&((const struct sockaddr_in6*)cur->ai_addr)->sin6_addr;
            if (inet_ntop(cur->ai_family, (void*)src, ip_buf, (
#ifdef _WIN32
                socklen_t
#else
                socklen_t
#endif
            )ip_cap) != NULL) {
                found = 1;
            }
        } else if (!found) {
            found = 1;
        }
    }
    freeaddrinfo(res);
    return found;
}

LLIR_FN void llir_net_init(void) {
#ifdef _WIN32
    static int inited = 0;
    if (!inited) {
        WSADATA llir_wsa;
        WSAStartup(MAKEWORD(2, 2), &llir_wsa);
        atexit((void (*)(void))WSACleanup);
        inited = 1;
    }
#endif
}

LLIR_FN void llir_sleep(int ms) {
    if (ms <= 0) {
        return;
    }
#ifdef _WIN32
#ifndef CREATE_WAITABLE_TIMER_HIGH_RESOLUTION
#define CREATE_WAITABLE_TIMER_HIGH_RESOLUTION 0x00000002
#endif
    HANDLE timer = CreateWaitableTimerExW(
        NULL, NULL, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS);
    if (timer) {
        LARGE_INTEGER due;
        due.QuadPart = -((LONGLONG)ms * 10000LL);
        if (SetWaitableTimer(timer, &due, 0, NULL, NULL, FALSE)) {
            DWORD wait_result = WaitForSingleObject(timer, INFINITE);
            CloseHandle(timer);
            if (wait_result == WAIT_OBJECT_0) return;
        } else {
            CloseHandle(timer);
        }
    }
    Sleep((DWORD)ms);
#else
    struct timespec ts;
    ts.tv_sec = ms / 1000;
    ts.tv_nsec = (long)(ms % 1000) * 1000000L;
    nanosleep(&ts, NULL);
#endif
}

LLIR_FN void llir_sock_close(int s) {
    if (s < 0) {
        return;
    }
    if (s == g_llir_tls_sock && g_llir_tls_srv_ssl && g_llir_tls_srv_free) {
        g_llir_tls_srv_free(g_llir_tls_srv_ssl);
        g_llir_tls_srv_ssl = NULL;
    }
#ifdef _WIN32
    shutdown((SOCKET)s, SD_SEND);
    closesocket((SOCKET)s);
#else
    shutdown(s, SHUT_WR);
    close(s);
#endif
}

LLIR_FN int llir_sock_create(void) {
    llir_net_init();
    int sock = (int)socket(AF_INET, SOCK_STREAM, 0);
    if (sock < 0) {
        llir_set_err("socket create failed");
    } else {
        llir_set_err(NULL);
    }
    return sock;
}

LLIR_FN void llir_sock_bind(int sock, const char* ip, int port) {
    if (sock < 0 || !ip || port < 0 || port > 65535) {
        llir_set_err("invalid socket bind arguments");
        return;
    }
    int opt = 1;
#ifdef _WIN32
    setsockopt((SOCKET)sock, SOL_SOCKET, SO_REUSEADDR, (const char*)&opt, sizeof(opt));
#else
    setsockopt(sock, SOL_SOCKET, SO_REUSEADDR, &opt, sizeof(opt));
#endif
    struct sockaddr_in addr = {0};
    addr.sin_family = AF_INET;
    addr.sin_port = htons((uint16_t)port);
    if (inet_pton(AF_INET, ip, &addr.sin_addr) != 1) {
        llir_set_err("invalid IPv4 bind address");
        return;
    }
    if (bind((
#ifdef _WIN32
        SOCKET
#else
        int
#endif
    )sock, (struct sockaddr*)&addr, sizeof(addr)) < 0) {
        fprintf(stderr, "LLIR bind failed\n");
        llir_set_err("socket bind failed");
        return;
    }
    llir_set_err(NULL);
}

LLIR_FN int llir_sock_serve_bind(const char* ip, int port) {
    int s = llir_sock_create();
    if (s < 0) {
        llir_set_err("socket create failed");
        return -1;
    }
    const char* reuseport_env = getenv("LLIR_REUSEPORT");
    int reuseport_requested = reuseport_env && strcmp(reuseport_env, "1") == 0;
#if !defined(__linux__)
    if (reuseport_requested) {
        llir_set_err("LLIR_REUSEPORT=1 is supported only on Linux");
        llir_sock_close(s);
        return -1;
    }
#endif
    int opt = 1;
#ifdef _WIN32
    DWORD rto = 5000;
    setsockopt((SOCKET)s, SOL_SOCKET, SO_REUSEADDR, (const char*)&opt, sizeof(opt));
    setsockopt((SOCKET)s, SOL_SOCKET, SO_RCVTIMEO, (const char*)&rto, sizeof(rto));
#else
    struct timeval tv;
    tv.tv_sec = 5;
    tv.tv_usec = 0;
    setsockopt(s, SOL_SOCKET, SO_REUSEADDR, &opt, sizeof(opt));
    setsockopt(s, SOL_SOCKET, SO_RCVTIMEO, &tv, sizeof(tv));
#endif
#if defined(__linux__)
    if (reuseport_requested) {
        int reuseport_opt = 1;
        if (setsockopt(s, SOL_SOCKET, SO_REUSEPORT, &reuseport_opt, sizeof(reuseport_opt)) < 0) {
            llir_set_err("SO_REUSEPORT setup failed");
            llir_sock_close(s);
            return -1;
        }
    }
#endif
    struct sockaddr_in addr = {0};
    addr.sin_family = AF_INET;
    addr.sin_port = htons((uint16_t)port);
    const char* bind_ip = (ip && ip[0] != '\0') ? ip : "0.0.0.0";
    if (inet_pton(AF_INET, bind_ip, &addr.sin_addr) != 1 ||
        bind((
#ifdef _WIN32
            SOCKET
#else
            int
#endif
        )s, (struct sockaddr*)&addr, sizeof(addr)) < 0 ||
        listen((
#ifdef _WIN32
            SOCKET
#else
            int
#endif
        )s, 128) < 0) {
        llir_set_err("bind/listen failed");
        llir_sock_close(s);
        return -1;
    }
    return s;
}

LLIR_FN void llir_sock_listen(int sock) {
    if (sock < 0) {
        llir_set_err("listen on invalid socket");
        return;
    }
    if (listen((
#ifdef _WIN32
        SOCKET
#else
        int
#endif
    )sock, 128) < 0) {
        fprintf(stderr, "LLIR listen failed\n");
        llir_set_err("socket listen failed");
        return;
    }
    llir_set_err(NULL);
}

LLIR_FN int llir_sock_accept(int sock) {
    if (sock < 0) {
        llir_set_err("accept on invalid socket");
        llir_sleep(1);
        return -1;
    }
    int accepted = (int)accept((
#ifdef _WIN32
        SOCKET
#else
        int
#endif
    )sock, NULL, NULL);
    if (accepted < 0) {
        llir_set_err("socket accept failed");
        llir_sleep(1);
        return -1;
    }
    llir_set_err(NULL);
    return accepted;
}

LLIR_FN int llir_sock_recv_raw(int s, char* buf, int cap) {
    int is_server_sock = s >= 0 && s == g_llir_tls_sock;
    if (s < 0 || !buf || cap <= 0) {
        if (!is_server_sock) llir_set_err("invalid socket read arguments");
        return -1;
    }
    int received;
    if (is_server_sock && g_llir_tls_srv_ssl && g_llir_tls_srv_read) {
        received = g_llir_tls_srv_read(g_llir_tls_srv_ssl, buf, cap);
    } else {
        received = (int)recv((
#ifdef _WIN32
            SOCKET
#else
            int
#endif
        )s, buf, cap, 0);
    }
    if (received < 0) {
        if (!is_server_sock) llir_set_err("socket read failed");
    } else if (!is_server_sock) {
        llir_set_err(NULL);
    }
    return received;
}

LLIR_FN void llir_sock_write_n(int s, const char* data, size_t total) {
    int is_server_sock = s >= 0 && s == g_llir_tls_sock;
    if (s < 0 || (!data && total != 0)) {
        if (!is_server_sock) llir_set_err("invalid socket write arguments");
        return;
    }
    size_t sent = 0;
    int is_tls = (s == g_llir_tls_sock && g_llir_tls_srv_ssl && g_llir_tls_srv_write);
    int send_flags = 0;
#if !defined(_WIN32) && defined(MSG_NOSIGNAL)
    send_flags = MSG_NOSIGNAL;
#endif
    while (sent < total) {
        int chunk = (total - sent > 65536) ? 65536 : (int)(total - sent);
        int n = is_tls
            ? g_llir_tls_srv_write(g_llir_tls_srv_ssl, data + sent, chunk)
            : (int)send((
#ifdef _WIN32
                SOCKET
#else
                int
#endif
            )s, data + sent, chunk, send_flags);
        if (n <= 0) {
            if (!is_server_sock) llir_set_err("socket write failed");
            break;
        }
        sent += (size_t)n;
    }
    if (sent == total && !is_server_sock) llir_set_err(NULL);
}

LLIR_FN void llir_sock_write(int s, const char* data) {
    if (data) llir_sock_write_n(s, data, strlen(data));
}

static _Thread_local LlirSB* g_llir_tls_resp_capture = NULL;
static _Thread_local int g_llir_tls_resp_capture_failed = 0;
LLIR_GLOBAL atomic_size_t g_llir_resp_capture_bytes = ATOMIC_VAR_INIT(0);
static _Thread_local LlirHttpRequest* g_llir_tls_ev_req = NULL;
static _Thread_local int g_llir_tls_ev_keep = 0;
static _Thread_local char g_llir_tls_req_id[64] = "";
static _Thread_local int g_llir_tls_req_status = 200;
#define LLIR_RESP_CUSTOM_HEADERS_MAX 8192U
#define LLIR_RESP_CUSTOM_HEADER_COUNT_MAX 32U
#define LLIR_RESP_CUSTOM_HEADER_NAME_MAX 256U
#define LLIR_RESP_CUSTOM_HEADER_VALUE_MAX 4096U
static _Thread_local char g_llir_tls_resp_headers[LLIR_RESP_CUSTOM_HEADERS_MAX];
static _Thread_local size_t g_llir_tls_resp_headers_len = 0;
static _Thread_local size_t g_llir_tls_resp_headers_count = 0;

LLIR_FN int llir_tls_ev_active(void) { return g_llir_tls_ev_req != NULL ? 1 : 0; }
LLIR_FN LlirHttpRequest* llir_tls_ev_get_req(void) { return g_llir_tls_ev_req; }
LLIR_FN int llir_tls_ev_get_keep_alive(void) { return g_llir_tls_ev_keep; }
LLIR_FN const char* llir_tls_get_req_id(void) { return g_llir_tls_req_id; }

LLIR_FN void llir_resp_headers_reset(void) {
    g_llir_tls_resp_headers_len = 0;
    g_llir_tls_resp_headers_count = 0;
}

static int llir_resp_header_name_eq_ci(const char* name, size_t name_len, const char* expected) {
    size_t expected_len = strlen(expected);
    if (name_len != expected_len) return 0;
    for (size_t i = 0; i < name_len; i++) {
        unsigned char a = (unsigned char)name[i];
        unsigned char b = (unsigned char)expected[i];
        if (a >= 'A' && a <= 'Z') a = (unsigned char)(a + ('a' - 'A'));
        if (b >= 'A' && b <= 'Z') b = (unsigned char)(b + ('a' - 'A'));
        if (a != b) return 0;
    }
    return 1;
}

static int llir_resp_header_name_is_managed(const char* name, size_t name_len) {
    static const char* const names[] = {
        "Content-Length", "Content-Type", "Transfer-Encoding", "Connection",
        "Keep-Alive", "Proxy-Connection", "TE", "Trailer", "Upgrade", "X-Request-Id"
    };
    for (size_t i = 0; i < sizeof(names) / sizeof(names[0]); i++) {
        if (llir_resp_header_name_eq_ci(name, name_len, names[i])) return 1;
    }
    return 0;
}

static int llir_resp_header_name_char(unsigned char c) {
    if ((c >= '0' && c <= '9') || (c >= 'A' && c <= 'Z') || (c >= 'a' && c <= 'z')) return 1;
    switch (c) {
        case '!': case '#': case '$': case '%': case '&': case '\'': case '*': case '+':
        case '-': case '.': case '^': case '_': case '`': case '|': case '~':
            return 1;
        default:
            return 0;
    }
}

LLIR_FN int llir_sock_resp_header(const char* name, const char* value) {
    if (g_llir_tls_sock < 0 || !name || !value) {
        llir_set_err("invalid response header");
        return 0;
    }
    size_t name_len = 0;
    while (name_len <= LLIR_RESP_CUSTOM_HEADER_NAME_MAX && name[name_len] != '\0') name_len++;
    size_t value_len = 0;
    while (value_len <= LLIR_RESP_CUSTOM_HEADER_VALUE_MAX && value[value_len] != '\0') value_len++;
    if (name_len == 0 || name_len > LLIR_RESP_CUSTOM_HEADER_NAME_MAX ||
        value_len > LLIR_RESP_CUSTOM_HEADER_VALUE_MAX ||
        llir_resp_header_name_is_managed(name, name_len)) {
        llir_set_err("invalid or reserved response header");
        return 0;
    }
    for (size_t i = 0; i < name_len; i++) {
        if (!llir_resp_header_name_char((unsigned char)name[i])) {
            llir_set_err("invalid response header name");
            return 0;
        }
    }
    for (size_t i = 0; i < value_len; i++) {
        unsigned char c = (unsigned char)value[i];
        if ((c < 0x20 && c != '\t') || c == 0x7f) {
            llir_set_err("invalid response header value");
            return 0;
        }
    }
    size_t line_len = name_len + 2 + value_len + 2;
    if (g_llir_tls_resp_headers_count >= LLIR_RESP_CUSTOM_HEADER_COUNT_MAX ||
        line_len > LLIR_RESP_CUSTOM_HEADERS_MAX - g_llir_tls_resp_headers_len) {
        llir_set_err("response header limit exceeded");
        return 0;
    }
    char* dst = g_llir_tls_resp_headers + g_llir_tls_resp_headers_len;
    memcpy(dst, name, name_len);
    dst += name_len;
    memcpy(dst, ": ", 2);
    dst += 2;
    memcpy(dst, value, value_len);
    dst += value_len;
    memcpy(dst, "\r\n", 2);
    g_llir_tls_resp_headers_len += line_len;
    g_llir_tls_resp_headers_count++;
    llir_set_err(NULL);
    return 1;
}

LLIR_FN size_t llir_resp_buffer_max(void) {
    const char* env = getenv("LLIR_RESP_BUFFER_MAX");
    if (env && env[0] >= '1' && env[0] <= '9') {
        unsigned long long v = strtoull(env, NULL, 10);
        if (v >= 1024ULL && v <= 1024ULL * 1024ULL * 1024ULL) return (size_t)v;
    }
    return 64U * 1024U * 1024U;
}

LLIR_FN int llir_resp_buffer_reserve(size_t bytes) {
    size_t limit = llir_resp_buffer_max();
    size_t used = atomic_load_explicit(&g_llir_resp_capture_bytes, memory_order_relaxed);
    for (;;) {
        if (bytes > limit || used > limit - bytes) return 0;
        if (atomic_compare_exchange_weak_explicit(
                &g_llir_resp_capture_bytes, &used, used + bytes,
                memory_order_acq_rel, memory_order_relaxed)) return 1;
    }
}

LLIR_FN void llir_resp_buffer_release(size_t bytes) {
    if (bytes) atomic_fetch_sub_explicit(&g_llir_resp_capture_bytes, bytes, memory_order_acq_rel);
}

LLIR_FN int llir_resp_header(
    char* header, size_t cap, int status, const char* ctype, size_t body_len, int ka,
    const char* custom_headers, size_t custom_headers_len
) {
    const char* ct = (ctype && ctype[0] != '\0') ? ctype : "text/plain";
    for (const char* q = ct; *q; q++) {
        if (*q == '\r' || *q == '\n') {
            ct = "text/plain";
            break;
        }
    }
    const char* reason = (status == 200) ? "OK" :
                         (status == 201) ? "Created" :
                         (status == 400) ? "Bad Request" :
                         (status == 401) ? "Unauthorized" :
                         (status == 404) ? "Not Found" :
                         (status == 413) ? "Payload Too Large" : "Internal Server Error";
    int n = snprintf(header, cap, "HTTP/1.1 %d %s\r\nContent-Type: %s\r\n", status, reason, ct);
    if (n < 0 || (size_t)n >= cap || custom_headers_len > cap - (size_t)n) return -1;
    size_t used = (size_t)n;
    if (custom_headers_len) {
        memcpy(header + used, custom_headers, custom_headers_len);
        used += custom_headers_len;
    }
    int tail_n = g_llir_tls_req_id[0] != '\0'
        ? snprintf(
            header + used, cap - used,
            "Content-Length: %zu\r\nX-Request-Id: %s\r\nConnection: %s\r\n\r\n",
            body_len, g_llir_tls_req_id, ka ? "keep-alive" : "close"
        )
        : snprintf(
            header + used, cap - used,
            "Content-Length: %zu\r\nConnection: %s\r\n\r\n",
            body_len, ka ? "keep-alive" : "close"
        );
    if (tail_n < 0 || (size_t)tail_n >= cap - used) return -1;
    return n + tail_n + (int)custom_headers_len;
}

LLIR_FN int llir_sb_reserve_append(LlirSB* sb, size_t extra) {
#if defined(LLIR_TEST_FAIL_RESP_ALLOC)
    const char* fail_resp_alloc = getenv("LLIR_TEST_FAIL_RESP_ALLOC");
    if (fail_resp_alloc && fail_resp_alloc[0] == '1') return 0;
#endif
    if (!sb || sb->len == SIZE_MAX || extra > SIZE_MAX - sb->len - 1) return 0;
    size_t needed = sb->len + extra + 1;
    if (sb->data && needed <= sb->cap) return 1;
    size_t cap = sb->cap ? sb->cap : 256;
    if (extra > cap) {
        cap = needed;
    } else {
        while (cap < needed) {
            if (cap > SIZE_MAX / 2) {
                cap = needed;
                break;
            }
            cap *= 2;
        }
    }
    size_t budget_reserve = 0;
    size_t old_cap = sb->cap;
    int budget_response = (sb == g_llir_tls_resp_capture);
    if (budget_response) {
        /* A moving realloc may hold both the old and replacement buffers. */
        budget_reserve = cap;
        if (!llir_resp_buffer_reserve(budget_reserve)) return 0;
    }
    char* data = (char*)realloc(sb->data, cap);
    if (!data) {
        llir_resp_buffer_release(budget_reserve);
        return 0;
    }
    if (budget_response) llir_resp_buffer_release(old_cap);
    sb->data = data;
    sb->cap = cap;
    return 1;
}

LLIR_FN void llir_resp_capture_free(char* data, size_t cap) {
    free(data);
    llir_resp_buffer_release(cap);
}

LLIR_FN void llir_sock_resp_n(int s, int status, const char* ctype, const char* body, size_t body_len) {
    if (s < 0) {
        llir_resp_headers_reset();
        return;
    }
    if (g_llir_tls_resp_capture_failed) {
        llir_resp_headers_reset();
        return;
    }
    g_llir_tls_req_status = status;
    const char* b = body ? body : "";
    if (!body) body_len = 0;
    char header[1024 + LLIR_RESP_CUSTOM_HEADERS_MAX];
    int ka = g_llir_tls_keep_alive;
    int n = llir_resp_header(
        header, sizeof(header), status, ctype, body_len, ka,
        g_llir_tls_resp_headers, g_llir_tls_resp_headers_len
    );
    llir_resp_headers_reset();
    if (n > 0 && (size_t)n < sizeof(header)) {
        if (g_llir_tls_resp_capture != NULL) {
            LlirSB* capture = g_llir_tls_resp_capture;
            size_t extra = (size_t)n;
            if (body_len > SIZE_MAX - extra || !llir_sb_reserve_append(capture, extra + body_len)) {
                llir_resp_capture_free(capture->data, capture->cap);
                capture->data = NULL;
                capture->len = 0;
                capture->cap = 0;
                g_llir_tls_resp_capture_failed = 1;
                g_llir_tls_req_status = 500;
                return;
            }
            memcpy(capture->data + capture->len, header, extra);
            memcpy(capture->data + capture->len + extra, b, body_len);
            capture->len += extra + body_len;
            capture->data[capture->len] = '\0';
            return;
        }
        llir_sock_write_n(s, header, (size_t)n);
        llir_sock_write_n(s, b, body_len);
    } else {
        llir_sock_close(s);
        return;
    }
    if (!ka) {
        llir_sock_close(s);
        if (s == g_llir_tls_sock) {
            g_llir_tls_sock = -1;
        }
    }
}

LLIR_FN void llir_sock_resp(int s, int status, const char* ctype, const char* body) {
    llir_sock_resp_n(s, status, ctype, body, body ? strlen(body) : 0);
}

LLIR_FN size_t llir_resp_file_max(void) {
    const char* env = getenv("LLIR_RESP_FILE_MAX");
    if (env && env[0] >= '1' && env[0] <= '9') {
        unsigned long long v = strtoull(env, NULL, 10);
        if (v >= 1024ULL && v <= 256ULL * 1024ULL * 1024ULL) return (size_t)v;
    }
    return 16U * 1024U * 1024U;
}

LLIR_FN void llir_sock_resp_file(int s, const char* path) {
    if (s < 0) return;
    FILE* f = llir_fs_fopen_safe(path, "rb");
    if (!f) {
        llir_sock_resp(s, 404, "text/plain", "not found");
        return;
    }
#ifdef _WIN32
    if (_fseeki64(f, 0, SEEK_END) != 0) {
        fclose(f);
        llir_sock_resp(s, 500, "text/plain", "file read failed");
        return;
    }
    __int64 end = _ftelli64(f);
    int seek_start_ok = _fseeki64(f, 0, SEEK_SET) == 0;
#else
    if (fseeko(f, 0, SEEK_END) != 0) {
        fclose(f);
        llir_sock_resp(s, 500, "text/plain", "file read failed");
        return;
    }
    off_t end = ftello(f);
    int seek_start_ok = fseeko(f, 0, SEEK_SET) == 0;
#endif
    if (end < 0 || (uintmax_t)end > (uintmax_t)SIZE_MAX || !seek_start_ok) {
        fclose(f);
        llir_sock_resp(s, 500, "text/plain", "file read failed");
        return;
    }
    size_t len = (size_t)end;
    if (len > llir_resp_file_max()) {
        fclose(f);
        llir_sock_resp(s, 413, "text/plain", "payload too large");
        return;
    }
    char header[1024 + LLIR_RESP_CUSTOM_HEADERS_MAX];
    int ka = g_llir_tls_keep_alive;
    int hn = llir_resp_header(
        header, sizeof(header), 200, "application/octet-stream", len, ka,
        g_llir_tls_resp_headers, g_llir_tls_resp_headers_len
    );
    llir_resp_headers_reset();
    if (hn <= 0 || (size_t)hn >= sizeof(header) || len > SIZE_MAX - (size_t)hn) {
        fclose(f);
        llir_sock_resp(s, 500, "text/plain", "file read failed");
        return;
    }
    size_t total = (size_t)hn + len;
    if (g_llir_tls_resp_capture) {
        LlirSB* capture = g_llir_tls_resp_capture;
        if (!llir_sb_reserve_append(capture, total)) {
            fclose(f);
            llir_resp_capture_free(capture->data, capture->cap);
            capture->data = NULL;
            capture->len = 0;
            capture->cap = 0;
            llir_sock_resp(s, 500, "text/plain", "file read failed");
            return;
        }
        size_t old_len = capture->len;
        memcpy(capture->data + old_len, header, (size_t)hn);
        if (len && fread(capture->data + old_len + (size_t)hn, 1, len, f) != len) {
            capture->data[old_len] = '\0';
            fclose(f);
            llir_sock_resp(s, 500, "text/plain", "file read failed");
            return;
        }
        fclose(f);
        capture->len = old_len + total;
        capture->data[capture->len] = '\0';
        g_llir_tls_req_status = 200;
        return;
    }
    if (total > SIZE_MAX - 1) {
        fclose(f);
        llir_sock_resp(s, 500, "text/plain", "file read failed");
        return;
    }
    size_t alloc_size = total ? total : 1;
    if (!llir_resp_buffer_reserve(alloc_size)) {
        fclose(f);
        llir_sock_resp(s, 500, "text/plain", "response memory limit reached");
        return;
    }
    char* response = (char*)malloc(alloc_size);
    if (!response) {
        llir_resp_buffer_release(alloc_size);
        fclose(f);
        llir_sock_resp(s, 500, "text/plain", "file read failed");
        return;
    }
    memcpy(response, header, (size_t)hn);
    if (len && fread(response + hn, 1, len, f) != len) {
        free(response);
        llir_resp_buffer_release(alloc_size);
        fclose(f);
        llir_sock_resp(s, 500, "text/plain", "file read failed");
        return;
    }
    fclose(f);
    g_llir_tls_req_status = 200;
    llir_sock_write_n(s, response, total);
    free(response);
    llir_resp_buffer_release(alloc_size);
    if (!ka) {
        llir_sock_close(s);
        if (s == g_llir_tls_sock) g_llir_tls_sock = -1;
    }
}

typedef void (*LlirServeWorker)(int client_sock);

static void llir_sql_close_worker_read_db(void);

#define LLIR_SERVE_POOL_THREADS 16
#define LLIR_SERVE_MAX_THREADS 64
#define LLIR_SERVE_QUEUE_CAP 256

LLIR_FN int llir_serve_worker_count(void);

typedef struct LlirServePool {
    int socks[LLIR_SERVE_QUEUE_CAP];
    int head;
    int tail;
    int count;
    int stop;
    LlirServeWorker worker;
#ifdef _WIN32
    CRITICAL_SECTION mu;
    CONDITION_VARIABLE cv_nonempty;
#else
    pthread_mutex_t mu;
    pthread_cond_t cv_nonempty;
#endif
} LlirServePool;

#ifdef _WIN32
static DWORD WINAPI llir_serve_pool_win_worker(LPVOID p) {
    LlirServePool* pool = (LlirServePool*)p;
    for (;;) {
        EnterCriticalSection(&pool->mu);
        while (pool->count == 0 && !pool->stop) {
            SleepConditionVariableCS(&pool->cv_nonempty, &pool->mu, INFINITE);
        }
        if (pool->count == 0 && pool->stop) {
            LeaveCriticalSection(&pool->mu);
            break;
        }
        int csock = pool->socks[pool->head];
        pool->head = (pool->head + 1) % LLIR_SERVE_QUEUE_CAP;
        pool->count--;
        LeaveCriticalSection(&pool->mu);

        pool->worker(csock);
        llir_req_arena_leave();
        llir_scratch_reset();
    }
    llir_sql_close_worker_read_db();
    llir_scratch_thread_cleanup();
    return 0;
}
#else
static void* llir_serve_pool_posix_worker(void* p) {
    LlirServePool* pool = (LlirServePool*)p;
    for (;;) {
        pthread_mutex_lock(&pool->mu);
        while (pool->count == 0 && !pool->stop) {
            pthread_cond_wait(&pool->cv_nonempty, &pool->mu);
        }
        if (pool->count == 0 && pool->stop) {
            pthread_mutex_unlock(&pool->mu);
            break;
        }
        int csock = pool->socks[pool->head];
        pool->head = (pool->head + 1) % LLIR_SERVE_QUEUE_CAP;
        pool->count--;
        pthread_mutex_unlock(&pool->mu);

        pool->worker(csock);
        llir_req_arena_leave();
        llir_scratch_reset();
    }
    llir_sql_close_worker_read_db();
    llir_scratch_thread_cleanup();
    return NULL;
}
#endif

LLIR_FN void llir_sock_serve_run_legacy(int listen_sock, LlirServeWorker worker) {
    if (listen_sock < 0 || !worker) return;
    llir_install_sig_handlers();
    g_llir_stop = 0;

    LlirServePool pool;
    memset(&pool, 0, sizeof(pool));
    pool.worker = worker;
#ifdef _WIN32
    InitializeCriticalSection(&pool.mu);
    InitializeConditionVariable(&pool.cv_nonempty);
    HANDLE threads[LLIR_SERVE_MAX_THREADS];
    int spawned = 0;
    int worker_limit = llir_serve_worker_count();
    for (int i = 0; i < worker_limit; i++) {
        HANDLE h = CreateThread(NULL, 0, llir_serve_pool_win_worker, &pool, 0, NULL);
        if (h) threads[spawned++] = h;
    }
#else
    pthread_mutex_init(&pool.mu, NULL);
    pthread_cond_init(&pool.cv_nonempty, NULL);
    pthread_t threads[LLIR_SERVE_MAX_THREADS];
    int spawned = 0;
    int worker_limit = llir_serve_worker_count();
    for (int i = 0; i < worker_limit; i++) {
        if (pthread_create(&threads[spawned], NULL, llir_serve_pool_posix_worker, &pool) == 0) {
            spawned++;
        }
    }
#endif

    while (!g_llir_stop) {
#ifdef _WIN32
        fd_set rfds;
        FD_ZERO(&rfds);
        FD_SET((SOCKET)listen_sock, &rfds);
        struct timeval tv;
        tv.tv_sec = 0;
        tv.tv_usec = 200000;
        int ready = select(listen_sock + 1, &rfds, NULL, NULL, &tv);
#else
        struct pollfd pfd;
        pfd.fd = listen_sock;
        pfd.events = POLLIN;
        pfd.revents = 0;
        int ready = poll(&pfd, 1, 200);
#endif
        if (ready <= 0) continue;

        int csock = llir_sock_accept(listen_sock);
        if (csock < 0) continue;

#ifdef _WIN32
        DWORD rto = 5000;
        setsockopt((SOCKET)csock, SOL_SOCKET, SO_RCVTIMEO, (const char*)&rto, sizeof(rto));
#else
        struct timeval ctv;
        ctv.tv_sec = 5;
        ctv.tv_usec = 0;
        setsockopt(csock, SOL_SOCKET, SO_RCVTIMEO, &ctv, sizeof(ctv));
#endif

        int queued = 0;
        if (spawned > 0) {
#ifdef _WIN32
            EnterCriticalSection(&pool.mu);
            if (pool.count < LLIR_SERVE_QUEUE_CAP) {
                pool.socks[pool.tail] = csock;
                pool.tail = (pool.tail + 1) % LLIR_SERVE_QUEUE_CAP;
                pool.count++;
                queued = 1;
                WakeConditionVariable(&pool.cv_nonempty);
            }
            LeaveCriticalSection(&pool.mu);
#else
            pthread_mutex_lock(&pool.mu);
            if (pool.count < LLIR_SERVE_QUEUE_CAP) {
                pool.socks[pool.tail] = csock;
                pool.tail = (pool.tail + 1) % LLIR_SERVE_QUEUE_CAP;
                pool.count++;
                queued = 1;
                pthread_cond_signal(&pool.cv_nonempty);
            }
            pthread_mutex_unlock(&pool.mu);
#endif
        }
        if (!queued) {
            /* Backpressure: execute inline if pool unavailable or queue saturated */
            worker(csock);
            llir_req_arena_leave();
            llir_scratch_reset();
        }
    }

#ifdef _WIN32
    EnterCriticalSection(&pool.mu);
    pool.stop = 1;
    WakeAllConditionVariable(&pool.cv_nonempty);
    LeaveCriticalSection(&pool.mu);
    if (spawned > 0) {
        DWORD wait_rc = WaitForMultipleObjects((DWORD)spawned, threads, TRUE, 3000);
        if (wait_rc != WAIT_OBJECT_0) {
            /* Keep the stack-owned pool and its lock alive until every worker exits. */
            for (int i = 0; i < spawned; i++) {
                DWORD thread_rc;
                do {
                    thread_rc = WaitForSingleObject(threads[i], 1000);
                } while (thread_rc != WAIT_OBJECT_0);
            }
        }
        for (int i = 0; i < spawned; i++) CloseHandle(threads[i]);
    }
    DeleteCriticalSection(&pool.mu);
#else
    pthread_mutex_lock(&pool.mu);
    pool.stop = 1;
    pthread_cond_broadcast(&pool.cv_nonempty);
    pthread_mutex_unlock(&pool.mu);
    for (int i = 0; i < spawned; i++) {
        pthread_join(threads[i], NULL);
    }
    pthread_mutex_destroy(&pool.mu);
    pthread_cond_destroy(&pool.cv_nonempty);
#endif
    llir_sock_close(listen_sock);
}

LLIR_FN const char* llir_sock_find_eoh(const char* buf, size_t len, size_t* out_sep) {
    for (size_t i = 0; i < len; i++) {
        if (i + 3 < len && buf[i] == '\r' && buf[i + 1] == '\n' && buf[i + 2] == '\r' && buf[i + 3] == '\n') {
            *out_sep = 4;
            return buf + i;
        }
        if (i + 1 < len && buf[i] == '\n' && buf[i + 1] == '\n') {
            *out_sep = 2;
            return buf + i;
        }
    }
    return NULL;
}

#ifndef LLIR_RT_EXPORT
typedef struct LlirConnBuf {
    char leftover[16384];
    size_t leftover_len;
    int keep_alive;
} LlirConnBuf;
#endif

LLIR_FN int llir_http_validate_headers(
    const char* buf, const char* hdr_end, size_t max_body,
    size_t* out_cl, int* out_keep_alive
) {
    size_t cl = 0;
    int seen_cl = 0;
    int is_http10 = 0;
    int conn_close = 0;
    int conn_ka = 0;

    const char* nl0 = (const char*)memchr(buf, '\n', (size_t)(hdr_end - buf));
    if (nl0) {
        size_t rl_len = (size_t)(nl0 - buf);
        if (rl_len >= 8 && memcmp(nl0 - 8, "HTTP/1.0", 8) == 0) {
            is_http10 = 1;
        } else if (rl_len >= 9 && nl0[-1] == '\r' && memcmp(nl0 - 9, "HTTP/1.0", 8) == 0) {
            is_http10 = 1;
        }
    }
    const char* allowed_origin = getenv("LLIR_ALLOWED_ORIGIN");
    const char* req_origin_env = getenv("LLIR_REQUIRE_ORIGIN");
    int need_origin = (allowed_origin != NULL && allowed_origin[0] != '\0');
    int require_origin = (req_origin_env != NULL && req_origin_env[0] == '1');
    int seen_origin = 0;
    int origin_ok = !need_origin;

    const char* scan = nl0 ? (nl0 + 1) : hdr_end;
    while (scan < hdr_end) {
        const char* nl = (const char*)memchr(scan, '\n', (size_t)(hdr_end - scan));
        const char* line_end = nl ? nl : hdr_end;
        const char* clean_end = (line_end > scan && line_end[-1] == '\r') ? (line_end - 1) : line_end;
        size_t hlen = (size_t)(clean_end - scan);
        const char* colon = (const char*)memchr(scan, ':', hlen);
        if (!colon || !llir_http_valid_field_name(scan, (size_t)(colon - scan))) {
            llir_sec_log("http", "400 Bad Request: invalid header field name");
            return 0;
        }
        if (hlen >= 18 && llir_ascii_strncasecmp(scan, "Transfer-Encoding:", 18) == 0) {
            llir_sec_log("http", "400 Bad Request: disallowed Transfer-Encoding");
            return 0;
        }
        if (hlen >= 11 && llir_ascii_strncasecmp(scan, "Connection:", 11) == 0) {
            const char* cp = scan + 11;
            while (cp < clean_end && (*cp == ' ' || *cp == '\t')) cp++;
            size_t clen = (size_t)(clean_end - cp);
            if (clen >= 5 && llir_ascii_strncasecmp(cp, "close", 5) == 0) {
                conn_close = 1;
            } else if (clen >= 10 && llir_ascii_strncasecmp(cp, "keep-alive", 10) == 0) {
                conn_ka = 1;
            }
        }
        if ((need_origin || require_origin) && hlen >= 7 && llir_ascii_strncasecmp(scan, "Origin:", 7) == 0) {
            if (seen_origin) {
                llir_sec_log("http", "400 Bad Request: duplicate Origin header");
                return 0;
            }
            seen_origin = 1;
            if (need_origin) {
                const char* op = scan + 7;
                while (op < clean_end && (*op == ' ' || *op == '\t')) op++;
                size_t olen = (size_t)(clean_end - op);
                size_t alen = strlen(allowed_origin);
                origin_ok = (olen == alen && memcmp(op, allowed_origin, alen) == 0);
            }
        }
        if (hlen >= 15 && llir_ascii_strncasecmp(scan, "Content-Length:", 15) == 0) {
            if (seen_cl) {
                llir_sec_log("http", "400 Bad Request: duplicate Content-Length");
                return 0;
            }
            const char* p = scan + 15;
            while (p < clean_end && (*p == ' ' || *p == '\t')) p++;
            if (p >= clean_end || *p < '0' || *p > '9') {
                llir_sec_log("http", "400 Bad Request: invalid Content-Length");
                return 0;
            }
            while (p < clean_end && *p >= '0' && *p <= '9') {
                size_t d = (size_t)(*p - '0');
                if (cl > (max_body - d) / 10) {
                    llir_sec_log("http", "400 Bad Request: Content-Length exceeds 256 KiB");
                    return 0;
                }
                cl = cl * 10 + d;
                p++;
            }
            while (p < clean_end && (*p == ' ' || *p == '\t')) p++;
            if (p != clean_end) {
                llir_sec_log("http", "400 Bad Request: trailing chars in Content-Length");
                return 0;
            }
            seen_cl = 1;
        }
        if (!nl) break;
        scan = nl + 1;
    }

    if ((require_origin && !seen_origin) || !origin_ok) {
        llir_sec_log("http", "400 Bad Request: Origin mismatch or missing against LLIR_ALLOWED_ORIGIN");
        return 0;
    }
    if (out_cl) *out_cl = cl;
    if (out_keep_alive) *out_keep_alive = conn_close ? 0 : (is_http10 ? conn_ka : 1);
    return 1;
}

LLIR_FN LlirHttpRequest* llir_sock_read_req_ka(int s, LlirConnBuf* cbuf) {
    if (s < 0) {
        return llir_http_make_invalid();
    }
    const size_t MAX_HDR = 16384;
    const size_t MAX_BODY = 262144;
    char* buf = (char*)llir_scratch_alloc(MAX_HDR + 1);
    if (!buf) {
        return llir_http_make_invalid();
    }
    size_t total = 0;
    const char* hdr_end = NULL;
    size_t eoh_sep = 0;

    if (cbuf && cbuf->leftover_len > 0) {
        size_t copy_n = cbuf->leftover_len;
        if (copy_n > MAX_HDR) copy_n = MAX_HDR;
        memcpy(buf, cbuf->leftover, copy_n);
        total = copy_n;
        cbuf->leftover_len = 0;
        buf[total] = '\0';
        hdr_end = llir_sock_find_eoh(buf, total, &eoh_sep);
    }

    while (!hdr_end && total < MAX_HDR) {
        int n = llir_sock_recv_raw(s, buf + total, (int)(MAX_HDR - total));
        if (n <= 0) break;
        total += (size_t)n;
        buf[total] = '\0';
        hdr_end = llir_sock_find_eoh(buf, total, &eoh_sep);
    }
    if (total == 0 && cbuf != NULL) {
        return NULL; /* Clean EOF between keep-alive requests */
    }
    if (!hdr_end) {
        llir_sec_log("http", "400 Bad Request: incomplete or oversized headers");
        return llir_http_make_invalid();
    }

    size_t hdr_bytes = (size_t)(hdr_end - buf) + eoh_sep;
    size_t cl = 0;
    int ka = 1;
    if (!llir_http_validate_headers(buf, hdr_end, MAX_BODY, &cl, &ka)) {
        return llir_http_make_invalid();
    }
    if (cbuf) {
        cbuf->keep_alive = ka;
    }

    size_t want = hdr_bytes + cl;
    if (want > total) {
        if (want > MAX_HDR) {
            char* big = (char*)llir_scratch_alloc(want + 1);
            if (!big) {
                return llir_http_make_invalid();
            }
            memcpy(big, buf, total);
            buf = big;
        }
        while (total < want) {
            int m = llir_sock_recv_raw(s, buf + total, (int)(want - total));
            if (m <= 0) {
                return llir_http_make_invalid();
            }
            total += (size_t)m;
        }
        buf[total] = '\0';
    } else if (cbuf && total > want) {
        size_t extra = total - want;
        if (extra > sizeof(cbuf->leftover)) {
            extra = sizeof(cbuf->leftover);
        }
        memcpy(cbuf->leftover, buf + want, extra);
        cbuf->leftover_len = extra;
        buf[want] = '\0';
    }
    return llir_http_parse(buf, want);
}

LLIR_FN LlirHttpRequest* llir_sock_read_req(int s) {
    return llir_sock_read_req_ka(s, NULL);
}

#ifdef __linux__
#include <errno.h>
#include <sys/epoll.h>
#include <fcntl.h>
#elif !defined(_WIN32)
#include <errno.h>
#include <fcntl.h>
#endif

typedef enum {
    LLIR_CONN_FREE = 0,
    LLIR_CONN_TLS_HANDSHAKE,
    LLIR_CONN_READING_HEADERS,
    LLIR_CONN_READING_BODY,
    LLIR_CONN_QUEUED,
    LLIR_CONN_WRITING,
    LLIR_CONN_KEEPALIVE
} LlirConnState;

#define LLIR_EV_MAX_CONNS 1024
#define LLIR_EV_MAX_HDR 16384U
#define LLIR_EV_MAX_BODY 262144U
#define LLIR_EV_DONE_CAP 1024

typedef struct LlirEvConn {
    int sock;
    void* ssl;
    int tls_want_write;
#ifdef _WIN32
    _Atomic LlirConnState state;
#else
    LlirConnState state;
#endif
    uint32_t gen;
#ifdef _WIN32
    atomic_uint_fast64_t deadline_ms;
#else
    uint64_t deadline_ms;
#endif
    char* in_buf;
    size_t in_len;
    size_t in_cap;
    size_t hdr_bytes;
    size_t content_length;
    int keep_alive;
    int ka_count;
    char* out_buf;
    size_t out_len;
    size_t out_sent;
    size_t out_cap;
#ifdef _WIN32
    OVERLAPPED ov;
    OVERLAPPED done_ov;
    WSABUF wbuf;
    atomic_int io_op; /* 0 = none, 1 = recv, 2 = send */
    atomic_int io_pending;
#endif
} LlirEvConn;

typedef struct LlirEvWorkItem {
    int conn_id;
    uint32_t gen;
    int sock;
    char* raw_req;
    size_t req_len;
    size_t raw_req_cap;
    int keep_alive;
    char req_id[48];
} LlirEvWorkItem;

typedef struct LlirEvDoneItem {
    int conn_id;
    uint32_t gen;
    char* out_buf;
    size_t out_len;
    size_t out_cap;
    int keep_alive;
} LlirEvDoneItem;

typedef int (*LlirServeFastHandler)(int);
_Thread_local static LlirServeFastHandler g_llir_tls_fast_handler = NULL;

LLIR_FN void llir_sock_serve_set_fast_handler(LlirServeFastHandler fast_handler) {
    g_llir_tls_fast_handler = fast_handler;
}

typedef struct LlirEvServer {
    LlirEvConn conns[LLIR_EV_MAX_CONNS];
    LlirEvWorkItem work_q[LLIR_SERVE_QUEUE_CAP];
    int work_head;
    int work_tail;
    int work_count;
    LlirEvDoneItem done_q[LLIR_EV_DONE_CAP];
    int done_head;
    int done_tail;
    int done_count;
    int stop;
    LlirServeWorker worker;
    LlirServeFastHandler fast_handler;
    int metrics_enabled;
    int access_log_enabled;
    int max_cid;
    uint64_t last_sweep_ms;
    void* tls_ctx;
#ifdef _WIN32
    HANDLE iocp;
    int iocp_mode;
    atomic_int iocp_force_cancel;
#endif
    int wake_r;
    int wake_w;
    size_t max_conns;
    size_t max_queue;
    size_t max_hdr;
    size_t max_body;
    size_t max_ingress;
    atomic_size_t ingress_bytes;
    uint64_t tls_to_ms;
    uint64_t hdr_to_ms;
    uint64_t body_to_ms;
    uint64_t ka_to_ms;
    uint64_t write_to_ms;
    atomic_uint_fast64_t req_seq;
    atomic_uint_fast64_t m_requests;
    atomic_uint_fast64_t m_2xx;
    atomic_uint_fast64_t m_4xx;
    atomic_uint_fast64_t m_5xx;
    atomic_uint_fast64_t m_503;
    atomic_uint_fast64_t m_timeouts;
    atomic_uint_fast64_t m_lat_ms_sum;
    atomic_uint_fast64_t m_lat_ms_max;
    atomic_int m_active_conns;
#ifdef __linux__
    int epfd;
#endif
#ifdef _WIN32
    CRITICAL_SECTION mu;
    CONDITION_VARIABLE cv_work;
#else
    pthread_mutex_t mu;
    pthread_cond_t cv_work;
#endif
} LlirEvServer;

LLIR_FN uint64_t llir_monotonic_ms(void) {
#ifdef _WIN32
    return (uint64_t)GetTickCount64();
#else
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (uint64_t)ts.tv_sec * 1000ULL + (uint64_t)ts.tv_nsec / 1000000ULL;
#endif
}

LLIR_FN uint64_t llir_ev_timeout_ms(const char* env_name, uint64_t def_ms) {
    const char* v = getenv(env_name);
    if (v && v[0] >= '1' && v[0] <= '9') {
        uint64_t n = (uint64_t)strtoull(v, NULL, 10);
        if (n >= 50ULL && n <= 300000ULL) return n;
    }
    return def_ms;
}

LLIR_FN void llir_sock_set_nonblock(int s, int nb) {
    if (s < 0) return;
#ifdef _WIN32
    u_long mode = nb ? 1UL : 0UL;
    ioctlsocket((SOCKET)s, FIONBIO, &mode);
#else
    int fl = fcntl(s, F_GETFL, 0);
    if (fl >= 0) {
        fcntl(s, F_SETFL, nb ? (fl | O_NONBLOCK) : (fl & ~O_NONBLOCK));
    }
#endif
}

LLIR_FN int llir_ev_would_block(void) {
#ifdef _WIN32
    int e = WSAGetLastError();
    return (e == WSAEWOULDBLOCK || e == WSAEINTR);
#else
    return (errno == EAGAIN || errno == EWOULDBLOCK || errno == EINTR);
#endif
}

LLIR_FN void llir_ev_wake(LlirEvServer* ev) {
    if (!ev || ev->wake_w < 0) return;
    char b = 1;
#ifdef _WIN32
    send((SOCKET)ev->wake_w, &b, 1, 0);
#else
    ssize_t r = write(ev->wake_w, &b, 1);
    (void)r;
#endif
}

LLIR_FN void llir_ev_drain_wake(LlirEvServer* ev) {
    if (!ev || ev->wake_r < 0) return;
    char buf[64];
    for (;;) {
#ifdef _WIN32
        int n = recv((SOCKET)ev->wake_r, buf, sizeof(buf), 0);
#else
        ssize_t n = read(ev->wake_r, buf, sizeof(buf));
#endif
        if (n <= 0) break;
    }
}

LLIR_FN size_t llir_ev_limit(const char* env_name, size_t def_v, size_t min_v, size_t max_v) {
    const char* v = getenv(env_name);
    if (v && v[0] >= '1' && v[0] <= '9') {
        size_t n = (size_t)strtoull(v, NULL, 10);
        if (n >= min_v && n <= max_v) return n;
    }
    return def_v;
}

LLIR_FN int llir_serve_worker_count(void) {
    const char* configured = getenv("LLIR_SERVE_WORKERS");
    if (!configured || configured[0] < '1' || configured[0] > '9') {
        return LLIR_SERVE_POOL_THREADS;
    }
    char* end = NULL;
    unsigned long long count = strtoull(configured, &end, 10);
    if (!end || *end != '\0' || count < 1 || count > LLIR_SERVE_MAX_THREADS) {
        return LLIR_SERVE_POOL_THREADS;
    }
    return (int)count;
}

LLIR_FN int llir_ev_ingress_reserve(LlirEvServer* ev, size_t bytes) {
    if (!ev || bytes == 0) return 1;
    if (bytes > ev->max_ingress) return 0;
    size_t used = atomic_load_explicit(&ev->ingress_bytes, memory_order_relaxed);
    for (;;) {
        if (used > ev->max_ingress - bytes) return 0;
        if (atomic_compare_exchange_weak_explicit(
                &ev->ingress_bytes, &used, used + bytes,
                memory_order_acq_rel, memory_order_relaxed)) {
            return 1;
        }
    }
}

LLIR_FN void llir_ev_ingress_release(LlirEvServer* ev, size_t bytes) {
    if (ev && bytes) atomic_fetch_sub_explicit(&ev->ingress_bytes, bytes, memory_order_acq_rel);
}

LLIR_FN void llir_ev_extract_req_id(LlirEvServer* ev, const char* raw, size_t len, char out[48]) {
    const char* scan = raw;
    const char* end = raw + len;
    while (scan < end) {
        const char* nl = (const char*)memchr(scan, '\n', (size_t)(end - scan));
        const char* le = nl ? nl : end;
        const char* ce = (le > scan && le[-1] == '\r') ? (le - 1) : le;
        if (ce == scan) break;
        size_t hlen = (size_t)(ce - scan);
        if (hlen >= 13 && llir_ascii_strncasecmp(scan, "X-Request-Id:", 13) == 0) {
            const char* p = scan + 13;
            while (p < ce && (*p == ' ' || *p == '\t')) p++;
            size_t idlen = (size_t)(ce - p);
            if (idlen >= 1 && idlen < 47) {
                int ok = 1;
                for (size_t i = 0; i < idlen; i++) {
                    unsigned char ch = (unsigned char)p[i];
                    if (!((ch >= 'a' && ch <= 'z') || (ch >= 'A' && ch <= 'Z') ||
                          (ch >= '0' && ch <= '9') || ch == '-' || ch == '_')) {
                        ok = 0;
                        break;
                    }
                }
                if (ok) {
                    memcpy(out, p, idlen);
                    out[idlen] = '\0';
                    return;
                }
            }
        }
        if (!nl) break;
        scan = nl + 1;
    }
    uint64_t seq = atomic_fetch_add(&ev->req_seq, 1) + 1;
    snprintf(out, 48, "req-%08llx-%04llx", (unsigned long long)llir_monotonic_ms(), (unsigned long long)(seq & 0xFFFFULL));
}

LLIR_FN void* llir_ev_ssl_new_fd(void* ctx, int sock);
LLIR_FN int llir_ev_ssl_accept(void* ssl);
LLIR_FN int llir_ev_ssl_read(void* ssl, void* buf, int n);
LLIR_FN int llir_ev_ssl_write(void* ssl, const void* buf, int n);
LLIR_FN int llir_ev_ssl_get_error(void* ssl, int rc);
LLIR_FN void llir_ev_ssl_free(void* ssl);

LLIR_FN void llir_ev_close_conn(LlirEvServer* ev, int cid) {
    if (!ev || cid < 0 || cid >= LLIR_EV_MAX_CONNS) return;
    LlirEvConn* c = &ev->conns[cid];
    if (c->state == LLIR_CONN_FREE) return;
#ifdef __linux__
    if (ev->epfd >= 0 && c->sock >= 0) {
        epoll_ctl(ev->epfd, EPOLL_CTL_DEL, c->sock, NULL);
    }
#endif
    if (c->ssl) {
        llir_ev_ssl_free(c->ssl);
        c->ssl = NULL;
    }
    if (c->sock >= 0) llir_sock_close(c->sock);
    free(c->in_buf);
    llir_ev_ingress_release(ev, c->in_cap);
    free(c->out_buf);
    if (c->out_cap) atomic_fetch_sub_explicit(&g_llir_resp_capture_bytes, c->out_cap, memory_order_acq_rel);
    uint32_t next_gen = c->gen + 1;
    memset(c, 0, sizeof(*c));
    c->sock = -1;
    c->gen = next_gen;
    c->state = LLIR_CONN_FREE;
    atomic_fetch_sub(&ev->m_active_conns, 1);
}

LLIR_FN void llir_ev_set_static_resp(LlirEvServer* ev, int cid, int status, const char* msg, int ka) {
    LlirEvConn* c = &ev->conns[cid];
    const char* reason = (status == 400) ? "Bad Request" :
                         (status == 503) ? "Service Unavailable" : "Error";
    const char* body = msg ? msg : reason;
    size_t blen = strlen(body);
    size_t cap = blen + 192;
    if (!llir_resp_buffer_reserve(cap)) {
        llir_ev_close_conn(ev, cid);
        return;
    }
    char* ob = (char*)malloc(cap);
    if (!ob) {
        llir_resp_buffer_release(cap);
        llir_ev_close_conn(ev, cid);
        return;
    }
    int n = snprintf(
        ob, cap,
        "HTTP/1.1 %d %s\r\nContent-Type: text/plain\r\nContent-Length: %zu\r\nConnection: %s\r\n\r\n%s",
        status, reason, blen, ka ? "keep-alive" : "close", body
    );
    free(c->out_buf);
    if (c->out_cap) atomic_fetch_sub_explicit(&g_llir_resp_capture_bytes, c->out_cap, memory_order_acq_rel);
    c->out_buf = ob;
    c->out_cap = cap;
    c->out_len = (n > 0) ? (size_t)n : 0;
    c->out_sent = 0;
    c->keep_alive = ka;
    c->tls_want_write = 1;
    c->state = LLIR_CONN_WRITING;
    c->deadline_ms = llir_monotonic_ms() + ev->write_to_ms;
}

LLIR_FN void llir_ev_update_epoll(LlirEvServer* ev, int cid) {
#ifdef __linux__
    if (!ev || ev->epfd < 0 || cid < 0 || cid >= LLIR_EV_MAX_CONNS) return;
    LlirEvConn* c = &ev->conns[cid];
    if (c->state == LLIR_CONN_FREE || c->sock < 0) return;
    struct epoll_event e;
    memset(&e, 0, sizeof(e));
    e.data.u32 = (uint32_t)cid;
    if ((c->state == LLIR_CONN_WRITING &&
         (!c->ssl || c->tls_want_write)) ||
        (c->state == LLIR_CONN_TLS_HANDSHAKE && c->tls_want_write)) {
        e.events = EPOLLOUT | EPOLLERR | EPOLLHUP;
    } else if (c->state == LLIR_CONN_WRITING && c->ssl) {
        e.events = EPOLLIN | EPOLLERR | EPOLLHUP;
    } else if (c->state == LLIR_CONN_TLS_HANDSHAKE ||
               c->state == LLIR_CONN_READING_HEADERS ||
               c->state == LLIR_CONN_READING_BODY ||
               c->state == LLIR_CONN_KEEPALIVE) {
        e.events = EPOLLIN | EPOLLERR | EPOLLHUP;
    } else {
        e.events = EPOLLERR | EPOLLHUP;
    }
    epoll_ctl(ev->epfd, EPOLL_CTL_MOD, c->sock, &e);
#else
    (void)ev;
    (void)cid;
#endif
}

LLIR_FN int llir_ev_enqueue_work(LlirEvServer* ev, int cid, size_t req_len) {
    LlirEvConn* c = &ev->conns[cid];
    size_t rem = c->in_len - req_len;
    char* raw = NULL;
    size_t raw_cap = 0;
    if (rem == 0 && c->in_buf && c->in_cap > req_len) {
        raw = c->in_buf;
        raw_cap = c->in_cap;
        c->in_buf = NULL;
        c->in_cap = 0;
        raw[req_len] = '\0';
    } else {
        raw_cap = req_len + 1;
        if (!llir_ev_ingress_reserve(ev, raw_cap)) {
            atomic_fetch_add(&ev->m_503, 1);
            return 0;
        }
        raw = (char*)malloc(raw_cap);
        if (!raw) {
            llir_ev_ingress_release(ev, raw_cap);
            atomic_fetch_add(&ev->m_503, 1);
            return 0;
        }
        memcpy(raw, c->in_buf, req_len);
        raw[req_len] = '\0';
        if (rem > 0) {
            memmove(c->in_buf, c->in_buf + req_len, rem);
        }
    }
    c->in_len = rem;

    char req_id[48];
    llir_ev_extract_req_id(ev, raw, req_len, req_id);
    size_t req_id_len = strlen(req_id) + 1;

    int queued = 0;
    int qcap = (int)ev->max_queue;
#ifdef _WIN32
    EnterCriticalSection(&ev->mu);
    if (ev->work_count < qcap) {
        LlirEvWorkItem* w = &ev->work_q[ev->work_tail];
        w->conn_id = cid;
        w->gen = c->gen;
        w->sock = c->sock;
        w->raw_req = raw;
        w->req_len = req_len;
        w->raw_req_cap = raw_cap;
        w->keep_alive = (c->keep_alive && c->ka_count < 63) ? 1 : 0;
        memcpy(w->req_id, req_id, req_id_len);
        ev->work_tail = (ev->work_tail + 1) % LLIR_SERVE_QUEUE_CAP;
        ev->work_count++;
        queued = 1;
        WakeConditionVariable(&ev->cv_work);
    }
    LeaveCriticalSection(&ev->mu);
#else
    pthread_mutex_lock(&ev->mu);
    if (ev->work_count < qcap) {
        LlirEvWorkItem* w = &ev->work_q[ev->work_tail];
        w->conn_id = cid;
        w->gen = c->gen;
        w->sock = c->sock;
        w->raw_req = raw;
        w->req_len = req_len;
        w->raw_req_cap = raw_cap;
        w->keep_alive = (c->keep_alive && c->ka_count < 63) ? 1 : 0;
        memcpy(w->req_id, req_id, req_id_len);
        ev->work_tail = (ev->work_tail + 1) % LLIR_SERVE_QUEUE_CAP;
        ev->work_count++;
        queued = 1;
        pthread_cond_signal(&ev->cv_work);
    }
    pthread_mutex_unlock(&ev->mu);
#endif
    if (!queued) {
        atomic_fetch_add(&ev->m_503, 1);
        free(raw);
        llir_ev_ingress_release(ev, raw_cap);
        return 0;
    }
    c->state = LLIR_CONN_QUEUED;
    c->hdr_bytes = 0;
    c->content_length = 0;
    llir_ev_update_epoll(ev, cid);
    return 1;
}

LLIR_FN void llir_ev_handle_write(LlirEvServer* ev, int cid);
LLIR_FN void llir_ev_log_json(const char* req_id, const LlirHttpRequest* req, int status, uint64_t lat_ms, int ka);

LLIR_FN int llir_ev_try_fast_path(LlirEvServer* ev, int cid, size_t req_len, uint64_t now) {
    LlirEvConn* c = &ev->conns[cid];
    if (!ev->fast_handler || c->ssl) return 0;

    int metrics_enabled = ev->metrics_enabled;
    int access_log_enabled = ev->access_log_enabled;
    uint64_t t0 = (metrics_enabled || access_log_enabled) ? llir_monotonic_ms() : 0;

    char req_id[48];
    llir_ev_extract_req_id(ev, c->in_buf, req_len, req_id);
    int ka = (c->keep_alive && c->ka_count < 63) ? 1 : 0;

    llir_req_arena_enter();
    LlirHttpRequest* req = llir_http_parse(c->in_buf, req_len);
    LlirSB resp_sb = {0};
    g_llir_tls_resp_capture = &resp_sb;
    g_llir_tls_resp_capture_failed = 0;
    g_llir_tls_ev_req = req;
    g_llir_tls_ev_keep = ka;
    g_llir_tls_keep_alive = ka;
    snprintf(g_llir_tls_req_id, sizeof(g_llir_tls_req_id), "%s", req_id);
    g_llir_tls_req_status = 200;

    int handled = 0;
    if (metrics_enabled && req && req->valid && req->path) {
        if (strcmp(req->path, "/_health") == 0) {
            llir_sock_resp(c->sock, 200, "application/json", "{\"status\":\"ok\"}");
            handled = 1;
        } else if (strcmp(req->path, "/_metrics") == 0) {
            uint64_t reqs = atomic_load(&ev->m_requests);
            uint64_t s2 = atomic_load(&ev->m_2xx);
            uint64_t s4 = atomic_load(&ev->m_4xx);
            uint64_t s5 = atomic_load(&ev->m_5xx);
            uint64_t s503 = atomic_load(&ev->m_503);
            uint64_t tos = atomic_load(&ev->m_timeouts);
            uint64_t lsum = atomic_load(&ev->m_lat_ms_sum);
            uint64_t lmax = atomic_load(&ev->m_lat_ms_max);
            int aconns = atomic_load(&ev->m_active_conns);
            double avg = reqs > 0 ? ((double)lsum / (double)reqs) : 0.0;
            char mbuf[512];
            snprintf(
                mbuf, sizeof(mbuf),
                "{\"status\":\"ok\",\"active_conns\":%d,\"requests_total\":%llu,"
                "\"status_2xx\":%llu,\"status_4xx\":%llu,\"status_5xx\":%llu,"
                "\"rejected_503\":%llu,\"timeouts_total\":%llu,"
                "\"avg_latency_ms\":%.3f,\"max_latency_ms\":%llu}",
                aconns, (unsigned long long)reqs,
                (unsigned long long)s2, (unsigned long long)s4, (unsigned long long)s5,
                (unsigned long long)s503, (unsigned long long)tos,
                avg, (unsigned long long)lmax
            );
            llir_sock_resp(c->sock, 200, "application/json", mbuf);
            handled = 1;
        }
    }
    if (!handled) {
        handled = ev->fast_handler(c->sock);
    }

    if (!handled) {
        llir_resp_capture_free(resp_sb.data, resp_sb.cap);
        g_llir_tls_resp_capture = NULL;
        g_llir_tls_resp_capture_failed = 0;
        g_llir_tls_ev_req = NULL;
        g_llir_tls_ev_keep = 0;
        g_llir_tls_keep_alive = 0;
        g_llir_tls_req_id[0] = '\0';
        llir_req_arena_leave();
        llir_scratch_reset();
        return 0;
    }

    int final_status = g_llir_tls_req_status;
    uint64_t lat_ms = (metrics_enabled || access_log_enabled)
        ? llir_monotonic_ms() - t0
        : 0;
    if (metrics_enabled) {
        atomic_fetch_add(&ev->m_requests, 1);
        if (final_status >= 200 && final_status < 300) atomic_fetch_add(&ev->m_2xx, 1);
        else if (final_status >= 400 && final_status < 500) atomic_fetch_add(&ev->m_4xx, 1);
        else if (final_status >= 500) atomic_fetch_add(&ev->m_5xx, 1);
        atomic_fetch_add(&ev->m_lat_ms_sum, lat_ms);
        uint64_t prev_max = atomic_load(&ev->m_lat_ms_max);
        while (lat_ms > prev_max && !atomic_compare_exchange_weak(&ev->m_lat_ms_max, &prev_max, lat_ms)) {}
    }
    if (access_log_enabled) {
        llir_ev_log_json(req_id, req, final_status, lat_ms, ka);
    }

    int cap_failed = g_llir_tls_resp_capture_failed;
    g_llir_tls_resp_capture = NULL;
    g_llir_tls_resp_capture_failed = 0;
    g_llir_tls_ev_req = NULL;
    g_llir_tls_ev_keep = 0;
    g_llir_tls_keep_alive = 0;
    g_llir_tls_req_id[0] = '\0';
    llir_req_arena_leave();
    llir_scratch_reset();

    size_t rem = c->in_len - req_len;
    if (rem > 0) {
        memmove(c->in_buf, c->in_buf + req_len, rem);
    }
    c->in_len = rem;
    c->hdr_bytes = 0;
    c->content_length = 0;
    c->out_buf = resp_sb.data;
    c->out_len = resp_sb.len;
    c->out_cap = resp_sb.cap;
    c->out_sent = 0;
    c->keep_alive = cap_failed ? 0 : ka;
    c->state = LLIR_CONN_WRITING;
    c->deadline_ms = now + ev->write_to_ms;
#ifdef _WIN32
    if (!ev->iocp_mode) {
        llir_ev_handle_write(ev, cid);
    }
#else
    llir_ev_handle_write(ev, cid);
#endif
    return 1;
}

LLIR_FN void llir_ev_try_progress_inbuf(LlirEvServer* ev, int cid, uint64_t now) {
    LlirEvConn* c = &ev->conns[cid];
    if (c->state == LLIR_CONN_KEEPALIVE && c->in_len > 0) {
        c->state = LLIR_CONN_READING_HEADERS;
        c->deadline_ms = now + ev->hdr_to_ms;
    }
    if (c->state == LLIR_CONN_READING_HEADERS) {
        size_t eoh_sep = 0;
        const char* hdr_end = llir_sock_find_eoh(c->in_buf, c->in_len, &eoh_sep);
        if (!hdr_end) {
            if (c->in_len >= ev->max_hdr) {
                llir_sec_log("http", "400 Bad Request: oversized headers");
                llir_ev_set_static_resp(ev, cid, 400, "Bad Request", 0);
                llir_ev_update_epoll(ev, cid);
            }
            return;
        }
        size_t hdr_bytes = (size_t)(hdr_end - c->in_buf) + eoh_sep;
        if (hdr_bytes > ev->max_hdr) {
            llir_sec_log("http", "400 Bad Request: oversized headers");
            llir_ev_set_static_resp(ev, cid, 400, "Bad Request", 0);
            llir_ev_update_epoll(ev, cid);
            return;
        }
        size_t cl = 0;
        int ka = 1;
        if (!llir_http_validate_headers(c->in_buf, hdr_end, ev->max_body, &cl, &ka)) {
            llir_ev_set_static_resp(ev, cid, 400, "Bad Request", 0);
            llir_ev_update_epoll(ev, cid);
            return;
        }
        c->hdr_bytes = hdr_bytes;
        c->content_length = cl;
        c->keep_alive = ka;
        c->state = LLIR_CONN_READING_BODY;
        c->deadline_ms = now + ev->body_to_ms;
    }
    if (c->state == LLIR_CONN_READING_BODY) {
        size_t want = c->hdr_bytes + c->content_length;
        if (c->in_len >= want) {
            if (ev->fast_handler && !c->ssl && llir_ev_try_fast_path(ev, cid, want, now)) {
                return;
            }
            if (!llir_ev_enqueue_work(ev, cid, want)) {
                llir_ev_set_static_resp(ev, cid, 503, "Service Unavailable", 0);
                llir_ev_update_epoll(ev, cid);
            }
        }
    }
}

LLIR_FN void llir_ev_handle_tls_handshake(LlirEvServer* ev, int cid) {
    LlirEvConn* c = &ev->conns[cid];
    if (c->state != LLIR_CONN_TLS_HANDSHAKE || !c->ssl) return;
    int rc = llir_ev_ssl_accept(c->ssl);
    if (rc == 1) {
        c->tls_want_write = 0;
        c->state = LLIR_CONN_READING_HEADERS;
        c->deadline_ms = llir_monotonic_ms() + ev->hdr_to_ms;
        llir_ev_update_epoll(ev, cid);
        return;
    }
    int err = llir_ev_ssl_get_error(c->ssl, rc);
    if (err == 2 /* SSL_ERROR_WANT_READ */) {
        c->tls_want_write = 0;
        llir_ev_update_epoll(ev, cid);
    } else if (err == 3 /* SSL_ERROR_WANT_WRITE */) {
        c->tls_want_write = 1;
        llir_ev_update_epoll(ev, cid);
    } else {
        llir_ev_close_conn(ev, cid);
    }
}

LLIR_FN void llir_ev_handle_read(LlirEvServer* ev, int cid) {
    LlirEvConn* c = &ev->conns[cid];
    if (c->state == LLIR_CONN_TLS_HANDSHAKE) {
        llir_ev_handle_tls_handshake(ev, cid);
        return;
    }
    if (c->state != LLIR_CONN_READING_HEADERS &&
        c->state != LLIR_CONN_READING_BODY &&
        c->state != LLIR_CONN_KEEPALIVE) {
        return;
    }
    uint64_t now = llir_monotonic_ms();
    size_t max_in = (c->state == LLIR_CONN_READING_BODY)
        ? (c->hdr_bytes + c->content_length)
        : ev->max_hdr;
    if (max_in > ev->max_hdr + ev->max_body) {
        llir_ev_close_conn(ev, cid);
        return;
    }
    for (;;) {
        if (c->in_len >= max_in) break;
        if (c->in_len + 4096 > c->in_cap) {
            size_t new_cap = c->in_cap ? c->in_cap * 2 : 4096;
            if (new_cap < c->in_len + 4096) new_cap = c->in_len + 4096;
            if (new_cap > ev->max_hdr + ev->max_body + 1) {
                new_cap = ev->max_hdr + ev->max_body + 1;
            }
            if (new_cap <= c->in_cap) break;
            /* A moving realloc may hold both buffers until the old one is freed. */
            size_t old_cap = c->in_cap;
            size_t reserve = new_cap;
            if (!llir_ev_ingress_reserve(ev, reserve)) {
                atomic_fetch_add(&ev->m_503, 1);
                llir_ev_set_static_resp(ev, cid, 503, "Service Unavailable", 0);
                llir_ev_update_epoll(ev, cid);
                return;
            }
            char* nb = (char*)realloc(c->in_buf, new_cap);
            if (!nb) {
                llir_ev_ingress_release(ev, reserve);
                llir_ev_close_conn(ev, cid);
                return;
            }
            llir_ev_ingress_release(ev, old_cap);
            c->in_buf = nb;
            c->in_cap = new_cap;
        }
        size_t avail = c->in_cap - c->in_len - 1;
        if (avail > 65536U) avail = 65536U;
        if (c->state == LLIR_CONN_READING_HEADERS && c->in_len < ev->max_hdr) {
            size_t hdr_avail = ev->max_hdr - c->in_len;
            if (avail > hdr_avail) avail = hdr_avail;
        }
        if (avail == 0) break;
        int n = c->ssl
            ? llir_ev_ssl_read(c->ssl, c->in_buf + c->in_len, (int)avail)
            : (int)recv((
#ifdef _WIN32
                SOCKET
#else
                int
#endif
            )c->sock, c->in_buf + c->in_len, (int)avail, 0);
        if (n > 0) {
            c->in_len += (size_t)n;
            c->in_buf[c->in_len] = '\0';
            if (c->state == LLIR_CONN_KEEPALIVE) {
                c->state = LLIR_CONN_READING_HEADERS;
                c->deadline_ms = now + ev->hdr_to_ms;
            }
            if (c->state == LLIR_CONN_READING_HEADERS) {
                size_t dummy = 0;
                if (llir_sock_find_eoh(c->in_buf, c->in_len, &dummy)) break;
                if (c->in_len >= ev->max_hdr) break;
            } else if (c->state == LLIR_CONN_READING_BODY) {
                if (c->in_len >= c->hdr_bytes + c->content_length) break;
            }
        } else if (c->ssl) {
            int serr = llir_ev_ssl_get_error(c->ssl, n);
            if (serr == 2) {
                c->tls_want_write = 0;
                break;
            }
            if (serr == 3) {
                c->tls_want_write = 1;
                break;
            }
            llir_ev_close_conn(ev, cid);
            return;
        } else if (n == 0) {
            llir_ev_close_conn(ev, cid);
            return;
        } else {
            if (llir_ev_would_block()) break;
            llir_ev_close_conn(ev, cid);
            return;
        }
    }
    llir_ev_try_progress_inbuf(ev, cid, now);
}

LLIR_FN void llir_ev_handle_write(LlirEvServer* ev, int cid) {
    LlirEvConn* c = &ev->conns[cid];
    if (c->state == LLIR_CONN_TLS_HANDSHAKE) {
        llir_ev_handle_tls_handshake(ev, cid);
        return;
    }
    if (c->state != LLIR_CONN_WRITING) return;
    while (c->out_sent < c->out_len) {
        size_t rem = c->out_len - c->out_sent;
        int chunk = (rem > 65536U) ? 65536 : (int)rem;
        int n = c->ssl
            ? llir_ev_ssl_write(c->ssl, c->out_buf + c->out_sent, chunk)
            : (int)send((
#ifdef _WIN32
                SOCKET
#else
                int
#endif
            )c->sock, c->out_buf + c->out_sent, chunk, 0);
        if (n > 0) {
            c->out_sent += (size_t)n;
        } else if (c->ssl) {
            int serr = llir_ev_ssl_get_error(c->ssl, n);
            if (serr == 2) {
                c->tls_want_write = 0;
                llir_ev_update_epoll(ev, cid);
                return;
            }
            if (serr == 3) {
                c->tls_want_write = 1;
                llir_ev_update_epoll(ev, cid);
                return;
            }
            llir_ev_close_conn(ev, cid);
            return;
        } else if (n < 0 && llir_ev_would_block()) {
            llir_ev_update_epoll(ev, cid);
            return;
        } else {
            llir_ev_close_conn(ev, cid);
            return;
        }
    }
    free(c->out_buf);
    if (c->out_cap) atomic_fetch_sub_explicit(&g_llir_resp_capture_bytes, c->out_cap, memory_order_acq_rel);
    c->out_buf = NULL;
    c->out_cap = 0;
    c->out_len = 0;
    c->out_sent = 0;
    if (c->keep_alive && c->ka_count < 63 && !ev->stop) {
        c->ka_count++;
        c->state = LLIR_CONN_KEEPALIVE;
        uint64_t now = llir_monotonic_ms();
        c->deadline_ms = now + ev->ka_to_ms;
        llir_ev_update_epoll(ev, cid);
        if (c->in_len > 0) {
            llir_ev_try_progress_inbuf(ev, cid, now);
        }
    } else {
        llir_ev_close_conn(ev, cid);
    }
}

LLIR_FN void llir_ev_handle_ready(LlirEvServer* ev, int cid, int readable, int writable) {
    if (!ev || cid < 0 || cid >= LLIR_EV_MAX_CONNS) return;
    LlirEvConn* c = &ev->conns[cid];
    if (readable) {
        if (c->state == LLIR_CONN_WRITING && c->ssl && !c->tls_want_write) {
            llir_ev_handle_write(ev, cid);
        } else {
            llir_ev_handle_read(ev, cid);
        }
    }
    c = &ev->conns[cid];
    if (writable &&
        ((c->state == LLIR_CONN_WRITING && (!c->ssl || c->tls_want_write)) ||
         (c->state == LLIR_CONN_TLS_HANDSHAKE && c->tls_want_write))) {
        llir_ev_handle_write(ev, cid);
    }
}

LLIR_FN void llir_ev_process_done(LlirEvServer* ev) {
    llir_ev_drain_wake(ev);
    for (;;) {
        LlirEvDoneItem d = {0};
        int has = 0;
#ifdef _WIN32
        EnterCriticalSection(&ev->mu);
        if (ev->done_count > 0) {
            d = ev->done_q[ev->done_head];
            ev->done_head = (ev->done_head + 1) % LLIR_EV_DONE_CAP;
            ev->done_count--;
            has = 1;
        }
        LeaveCriticalSection(&ev->mu);
#else
        pthread_mutex_lock(&ev->mu);
        if (ev->done_count > 0) {
            d = ev->done_q[ev->done_head];
            ev->done_head = (ev->done_head + 1) % LLIR_EV_DONE_CAP;
            ev->done_count--;
            has = 1;
        }
        pthread_mutex_unlock(&ev->mu);
#endif
        if (!has) break;
        if (d.conn_id >= 0 && d.conn_id < LLIR_EV_MAX_CONNS) {
            LlirEvConn* c = &ev->conns[d.conn_id];
            if (c->state == LLIR_CONN_QUEUED && c->gen == d.gen) {
                free(c->out_buf);
                if (c->out_cap) atomic_fetch_sub_explicit(&g_llir_resp_capture_bytes, c->out_cap, memory_order_acq_rel);
                c->out_buf = d.out_buf;
                c->out_len = d.out_len;
                c->out_cap = d.out_cap;
                c->out_sent = 0;
                c->keep_alive = d.keep_alive;
                c->tls_want_write = 1;
                c->state = LLIR_CONN_WRITING;
                c->deadline_ms = llir_monotonic_ms() + ev->write_to_ms;
                if (c->ssl) llir_ev_update_epoll(ev, d.conn_id);
                llir_ev_handle_write(ev, d.conn_id);
                continue;
            }
        }
        llir_resp_capture_free(d.out_buf, d.out_cap);
    }
}

LLIR_FN void llir_ev_log_json(const char* req_id, const LlirHttpRequest* req, int status, uint64_t lat_ms, int ka) {
    const char* m = (req && req->method) ? req->method : "-";
    const char* p = (req && req->path) ? req->path : "/";
    fprintf(stderr, "{\"ts\":%llu,\"req_id\":\"%s\",\"method\":\"", (unsigned long long)llir_monotonic_ms(), req_id ? req_id : "");
    for (const char* q = m; *q; q++) {
        unsigned char ch = (unsigned char)*q;
        if (ch == '"' || ch == '\\') fputc('\\', stderr);
        if (ch >= 0x20) fputc(ch, stderr);
    }
    fprintf(stderr, "\",\"path\":\"");
    for (const char* q = p; *q; q++) {
        unsigned char ch = (unsigned char)*q;
        if (ch == '"' || ch == '\\') fputc('\\', stderr);
        if (ch >= 0x20) fputc(ch, stderr);
    }
    fprintf(stderr, "\",\"status\":%d,\"latency_ms\":%llu,\"keep_alive\":%d}\n", status, (unsigned long long)lat_ms, ka);
    fflush(stderr);
}

LLIR_FN void llir_ev_run_worker_item(LlirEvServer* ev, const LlirEvWorkItem* item) {
    int metrics_enabled = ev->metrics_enabled;
    int access_log_enabled = ev->access_log_enabled;
    uint64_t t0 = (metrics_enabled || access_log_enabled) ? llir_monotonic_ms() : 0;
    llir_req_arena_enter();
    LlirHttpRequest* req = llir_http_parse(item->raw_req, item->req_len);
    LlirHttpRequest log_req_storage = {0};
    const LlirHttpRequest* log_req = req;
    char* log_method_copy = NULL;
    char* log_path_copy = NULL;
    if (access_log_enabled && req) {
        log_req_storage = *req;
        log_req_storage.method = "-";
        log_req_storage.path = "/";
        if (req->method) {
            size_t method_len = strlen(req->method);
            log_method_copy = (char*)malloc(method_len + 1);
            if (log_method_copy) {
                memcpy(log_method_copy, req->method, method_len + 1);
                log_req_storage.method = log_method_copy;
            }
        }
        if (req->path) {
            size_t path_len = strlen(req->path);
            log_path_copy = (char*)malloc(path_len + 1);
            if (log_path_copy) {
                memcpy(log_path_copy, req->path, path_len + 1);
                log_req_storage.path = log_path_copy;
            }
        }
        log_req = &log_req_storage;
    }
    free(item->raw_req);
    llir_ev_ingress_release(ev, item->raw_req_cap);

    LlirSB resp_sb = {0};
    g_llir_tls_resp_capture = &resp_sb;
    g_llir_tls_resp_capture_failed = 0;
    g_llir_tls_ev_req = req;
    g_llir_tls_ev_keep = item->keep_alive;
    g_llir_tls_keep_alive = item->keep_alive;
    snprintf(g_llir_tls_req_id, sizeof(g_llir_tls_req_id), "%s", item->req_id);
    g_llir_tls_req_status = 200;

    int handled_builtin = 0;
    if (metrics_enabled && req && req->valid && req->path) {
        if (strcmp(req->path, "/_health") == 0) {
            llir_sock_resp(item->sock, 200, "application/json", "{\"status\":\"ok\"}");
            handled_builtin = 1;
        } else if (strcmp(req->path, "/_metrics") == 0) {
            uint64_t reqs = atomic_load(&ev->m_requests);
            uint64_t s2 = atomic_load(&ev->m_2xx);
            uint64_t s4 = atomic_load(&ev->m_4xx);
            uint64_t s5 = atomic_load(&ev->m_5xx);
            uint64_t s503 = atomic_load(&ev->m_503);
            uint64_t tos = atomic_load(&ev->m_timeouts);
            uint64_t lsum = atomic_load(&ev->m_lat_ms_sum);
            uint64_t lmax = atomic_load(&ev->m_lat_ms_max);
            int aconns = atomic_load(&ev->m_active_conns);
            double avg = reqs > 0 ? ((double)lsum / (double)reqs) : 0.0;
            char mbuf[512];
            snprintf(
                mbuf, sizeof(mbuf),
                "{\"status\":\"ok\",\"active_conns\":%d,\"requests_total\":%llu,"
                "\"status_2xx\":%llu,\"status_4xx\":%llu,\"status_5xx\":%llu,"
                "\"rejected_503\":%llu,\"timeouts_total\":%llu,"
                "\"avg_latency_ms\":%.3f,\"max_latency_ms\":%llu}",
                aconns, (unsigned long long)reqs,
                (unsigned long long)s2, (unsigned long long)s4, (unsigned long long)s5,
                (unsigned long long)s503, (unsigned long long)tos,
                avg, (unsigned long long)lmax
            );
            llir_sock_resp(item->sock, 200, "application/json", mbuf);
            handled_builtin = 1;
        }
    }
    if (!handled_builtin) {
        ev->worker(item->sock);
    }

    int final_status = g_llir_tls_req_status;
    uint64_t lat_ms = (metrics_enabled || access_log_enabled)
        ? llir_monotonic_ms() - t0
        : 0;
    if (metrics_enabled) {
        atomic_fetch_add(&ev->m_requests, 1);
        if (final_status >= 200 && final_status < 300) atomic_fetch_add(&ev->m_2xx, 1);
        else if (final_status >= 400 && final_status < 500) atomic_fetch_add(&ev->m_4xx, 1);
        else if (final_status >= 500) atomic_fetch_add(&ev->m_5xx, 1);
        atomic_fetch_add(&ev->m_lat_ms_sum, lat_ms);
        uint64_t prev_max = atomic_load(&ev->m_lat_ms_max);
        while (lat_ms > prev_max && !atomic_compare_exchange_weak(&ev->m_lat_ms_max, &prev_max, lat_ms)) {}
    }

    if (access_log_enabled) {
        llir_ev_log_json(item->req_id, log_req, final_status, lat_ms, item->keep_alive);
    }
    free(log_method_copy);
    free(log_path_copy);

    g_llir_tls_resp_capture = NULL;
    g_llir_tls_ev_req = NULL;
    g_llir_tls_ev_keep = 0;
    g_llir_tls_req_id[0] = '\0';

    char* ob = resp_sb.data;
    size_t olen = resp_sb.len;
    size_t ocap = resp_sb.cap;
    resp_sb.data = NULL;
    resp_sb.len = 0;
    resp_sb.cap = 0;
    llir_req_arena_leave();
    llir_scratch_reset();

#ifdef _WIN32
    EnterCriticalSection(&ev->mu);
    if (ev->iocp_mode) {
        LlirEvConn* c = &ev->conns[item->conn_id];
        if (c->state == LLIR_CONN_QUEUED && c->gen == item->gen) {
            c->out_buf = ob;
            c->out_len = olen;
            c->out_sent = 0;
            c->out_cap = ocap;
            c->keep_alive = g_llir_tls_resp_capture_failed ? 0 : item->keep_alive;
            c->state = LLIR_CONN_WRITING;
            PostQueuedCompletionStatus(ev->iocp, 0, (ULONG_PTR)item->conn_id, &c->done_ov);
        } else {
            llir_resp_capture_free(ob, ocap);
        }
        LeaveCriticalSection(&ev->mu);
        return;
    }
    if (ev->done_count < LLIR_EV_DONE_CAP) {
        LlirEvDoneItem* d = &ev->done_q[ev->done_tail];
        d->conn_id = item->conn_id;
        d->gen = item->gen;
        d->out_buf = ob;
        d->out_len = olen;
        d->out_cap = ocap;
        d->keep_alive = g_llir_tls_resp_capture_failed ? 0 : item->keep_alive;
        ev->done_tail = (ev->done_tail + 1) % LLIR_EV_DONE_CAP;
        ev->done_count++;
    } else {
        llir_resp_capture_free(ob, ocap);
    }
    LeaveCriticalSection(&ev->mu);
#else
    pthread_mutex_lock(&ev->mu);
    if (ev->done_count < LLIR_EV_DONE_CAP) {
        LlirEvDoneItem* d = &ev->done_q[ev->done_tail];
        d->conn_id = item->conn_id;
        d->gen = item->gen;
        d->out_buf = ob;
        d->out_len = olen;
        d->out_cap = ocap;
        d->keep_alive = g_llir_tls_resp_capture_failed ? 0 : item->keep_alive;
        ev->done_tail = (ev->done_tail + 1) % LLIR_EV_DONE_CAP;
        ev->done_count++;
    } else {
        llir_resp_capture_free(ob, ocap);
    }
    pthread_mutex_unlock(&ev->mu);
#endif
    llir_ev_wake(ev);
}

#ifdef _WIN32
static DWORD WINAPI llir_ev_win_worker(LPVOID p) {
    LlirEvServer* ev = (LlirEvServer*)p;
    for (;;) {
        EnterCriticalSection(&ev->mu);
        while (ev->work_count == 0 && !ev->stop) {
            SleepConditionVariableCS(&ev->cv_work, &ev->mu, INFINITE);
        }
        if (ev->work_count == 0 && ev->stop) {
            LeaveCriticalSection(&ev->mu);
            break;
        }
        LlirEvWorkItem item = ev->work_q[ev->work_head];
        ev->work_head = (ev->work_head + 1) % LLIR_SERVE_QUEUE_CAP;
        ev->work_count--;
        LeaveCriticalSection(&ev->mu);
        llir_ev_run_worker_item(ev, &item);
    }
    llir_sql_close_worker_read_db();
    llir_scratch_thread_cleanup();
    return 0;
}

LLIR_FN void llir_ev_make_wake_pair(int* out_r, int* out_w) {
    *out_r = -1;
    *out_w = -1;
    SOCKET ls = socket(AF_INET, SOCK_STREAM, IPPROTO_TCP);
    if (ls == INVALID_SOCKET) return;
    struct sockaddr_in addr;
    memset(&addr, 0, sizeof(addr));
    addr.sin_family = AF_INET;
    addr.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    addr.sin_port = 0;
    if (bind(ls, (struct sockaddr*)&addr, sizeof(addr)) != 0 || listen(ls, 1) != 0) {
        closesocket(ls);
        return;
    }
    int alen = (int)sizeof(addr);
    getsockname(ls, (struct sockaddr*)&addr, &alen);
    SOCKET ws = socket(AF_INET, SOCK_STREAM, IPPROTO_TCP);
    if (ws == INVALID_SOCKET || connect(ws, (struct sockaddr*)&addr, sizeof(addr)) != 0) {
        if (ws != INVALID_SOCKET) closesocket(ws);
        closesocket(ls);
        return;
    }
    SOCKET rs = accept(ls, NULL, NULL);
    closesocket(ls);
    if (rs == INVALID_SOCKET) {
        closesocket(ws);
        return;
    }
    llir_sock_set_nonblock((int)rs, 1);
    llir_sock_set_nonblock((int)ws, 1);
    *out_r = (int)rs;
    *out_w = (int)ws;
}
#else
static void* llir_ev_posix_worker(void* p) {
    LlirEvServer* ev = (LlirEvServer*)p;
    for (;;) {
        pthread_mutex_lock(&ev->mu);
        while (ev->work_count == 0 && !ev->stop) {
            pthread_cond_wait(&ev->cv_work, &ev->mu);
        }
        if (ev->work_count == 0 && ev->stop) {
            pthread_mutex_unlock(&ev->mu);
            break;
        }
        LlirEvWorkItem item = ev->work_q[ev->work_head];
        ev->work_head = (ev->work_head + 1) % LLIR_SERVE_QUEUE_CAP;
        ev->work_count--;
        pthread_mutex_unlock(&ev->mu);
        llir_ev_run_worker_item(ev, &item);
    }
    llir_sql_close_worker_read_db();
    llir_scratch_thread_cleanup();
    return NULL;
}
#endif

LLIR_FN void llir_ev_accept_all(LlirEvServer* ev, int listen_sock) {
    uint64_t now = llir_monotonic_ms();
    for (;;) {
        int csock = llir_sock_accept(listen_sock);
        if (csock < 0) break;
        llir_sock_set_nonblock(csock, 1);
#ifdef TCP_NODELAY
        {
            int nodelay = 1;
            setsockopt(
#ifdef _WIN32
                (SOCKET)csock,
#else
                csock,
#endif
                IPPROTO_TCP, TCP_NODELAY, (const char*)&nodelay, sizeof(nodelay));
        }
#endif
        int cid = -1;
        for (size_t i = 0; i < ev->max_conns; i++) {
            if (ev->conns[i].state == LLIR_CONN_FREE) {
                cid = (int)i;
                break;
            }
        }
        if (cid < 0) {
            llir_sock_close(csock);
            continue;
        }
        LlirEvConn* c = &ev->conns[cid];
        if (cid > ev->max_cid) ev->max_cid = cid;
        c->sock = csock;
        c->ssl = NULL;
        c->tls_want_write = 0;
        c->in_len = 0;
        c->hdr_bytes = 0;
        c->content_length = 0;
        c->keep_alive = 1;
        c->ka_count = 0;
        if (ev->tls_ctx) {
            void* ssl = llir_ev_ssl_new_fd(ev->tls_ctx, csock);
            if (!ssl) {
                llir_sock_close(csock);
                c->sock = -1;
                continue;
            }
            c->ssl = ssl;
            c->state = LLIR_CONN_TLS_HANDSHAKE;
            c->deadline_ms = now + ev->tls_to_ms;
        } else {
            c->state = LLIR_CONN_READING_HEADERS;
            c->deadline_ms = now + ev->hdr_to_ms;
        }
        atomic_fetch_add(&ev->m_active_conns, 1);
#ifdef __linux__
        struct epoll_event e;
        memset(&e, 0, sizeof(e));
        e.events = EPOLLIN | EPOLLERR | EPOLLHUP;
        e.data.u32 = (uint32_t)cid;
        if (epoll_ctl(ev->epfd, EPOLL_CTL_ADD, csock, &e) != 0) {
            llir_ev_close_conn(ev, cid);
            continue;
        }
#endif
        if (c->state == LLIR_CONN_TLS_HANDSHAKE) {
            llir_ev_handle_tls_handshake(ev, cid);
        }
    }
}

LLIR_FN int llir_ev_sweep_timeouts(LlirEvServer* ev, int draining) {
    if (!draining && ev->max_cid < 0) return 0;
    uint64_t now = llir_monotonic_ms();
    if (!draining && ev->last_sweep_ms != 0 && (now - ev->last_sweep_ms) < 50ULL) {
        return ev->max_cid + 1;
    }
    ev->last_sweep_ms = now;
    int active = 0;
    int highest = -1;
    int limit = ev->max_cid;
    if (limit >= LLIR_EV_MAX_CONNS) limit = LLIR_EV_MAX_CONNS - 1;
    for (int i = 0; i <= limit; i++) {
        LlirEvConn* c = &ev->conns[i];
        if (c->state == LLIR_CONN_FREE) continue;
        if (draining && (c->state == LLIR_CONN_KEEPALIVE ||
                         (c->state == LLIR_CONN_READING_HEADERS && c->in_len == 0) ||
                         c->state == LLIR_CONN_TLS_HANDSHAKE)) {
            llir_ev_close_conn(ev, i);
            continue;
        }
        if ((c->state == LLIR_CONN_TLS_HANDSHAKE ||
             c->state == LLIR_CONN_READING_HEADERS ||
             c->state == LLIR_CONN_READING_BODY ||
             c->state == LLIR_CONN_WRITING ||
             c->state == LLIR_CONN_KEEPALIVE) &&
            now >= c->deadline_ms) {
            atomic_fetch_add(&ev->m_timeouts, 1);
            llir_ev_close_conn(ev, i);
            continue;
        }
        highest = i;
        active++;
    }
    ev->max_cid = highest;
    return active;
}

#ifdef _WIN32
LLIR_FN void llir_iocp_close_conn(LlirEvServer* ev, int cid) {
    if (!ev || cid < 0 || cid >= LLIR_EV_MAX_CONNS) return;
    EnterCriticalSection(&ev->mu);
    LlirEvConn* c = &ev->conns[cid];
    if (c->state == LLIR_CONN_FREE) {
        LeaveCriticalSection(&ev->mu);
        return;
    }
    if (atomic_load_explicit(&c->io_pending, memory_order_acquire) == 1) {
        if (c->sock >= 0) CancelIoEx((HANDLE)(SOCKET)c->sock, NULL);
        LeaveCriticalSection(&ev->mu);
        return;
    }
    if (c->sock >= 0) {
        shutdown((SOCKET)c->sock, SD_SEND);
        llir_sock_close(c->sock);
        c->sock = -1;
    }
    if (c->in_buf) {
        free(c->in_buf);
        c->in_buf = NULL;
        llir_ev_ingress_release(ev, c->in_cap);
        c->in_cap = 0;
        c->in_len = 0;
    }
    if (c->out_buf) {
        llir_resp_capture_free(c->out_buf, c->out_cap);
        c->out_buf = NULL;
        c->out_cap = 0;
        c->out_len = 0;
        c->out_sent = 0;
    }
    c->io_op = 0;
    atomic_store_explicit(&c->io_pending, 0, memory_order_relaxed);
    c->state = LLIR_CONN_FREE;
    c->gen++;
    atomic_fetch_sub(&ev->m_active_conns, 1);
    LeaveCriticalSection(&ev->mu);
}

LLIR_FN void llir_iocp_post_recv(LlirEvServer* ev, int cid);
LLIR_FN void llir_iocp_progress_inbuf(LlirEvServer* ev, int cid);

LLIR_FN void llir_iocp_finish_send(LlirEvServer* ev, int cid) {
    LlirEvConn* c = &ev->conns[cid];
    if (c->out_buf) {
        if (c->out_cap) {
            llir_resp_capture_free(c->out_buf, c->out_cap);
        } else {
            free(c->out_buf);
        }
        c->out_buf = NULL;
        c->out_cap = 0;
        c->out_len = 0;
        c->out_sent = 0;
    }
    if (c->keep_alive && c->ka_count < 63 && !g_llir_stop) {
        c->ka_count++;
        c->state = LLIR_CONN_KEEPALIVE;
        c->deadline_ms = llir_monotonic_ms() + ev->ka_to_ms;
        if (c->in_len > 0) {
            llir_iocp_progress_inbuf(ev, cid);
        } else {
            llir_iocp_post_recv(ev, cid);
        }
    } else {
        llir_iocp_close_conn(ev, cid);
    }
}

LLIR_FN void llir_iocp_post_send(LlirEvServer* ev, int cid) {
    LlirEvConn* c = &ev->conns[cid];
    for (;;) {
        EnterCriticalSection(&ev->mu);
        if (atomic_load_explicit(&ev->iocp_force_cancel, memory_order_acquire)) {
            LeaveCriticalSection(&ev->mu);
            llir_iocp_close_conn(ev, cid);
            return;
        }
        if (c->out_sent >= c->out_len) {
            LeaveCriticalSection(&ev->mu);
            llir_iocp_finish_send(ev, cid);
            return;
        }
        size_t rem = c->out_len - c->out_sent;
        int chunk_i = (rem > 65536U) ? 65536 : (int)rem;
        int n = send((SOCKET)c->sock, c->out_buf + c->out_sent, chunk_i, 0);
        if (n > 0) {
            c->out_sent += (size_t)n;
            LeaveCriticalSection(&ev->mu);
            continue;
        }
        if (n == 0 || WSAGetLastError() != WSAEWOULDBLOCK) {
            LeaveCriticalSection(&ev->mu);
            llir_iocp_close_conn(ev, cid);
            return;
        }
        ULONG chunk = (rem > 65536U) ? 65536U : (ULONG)rem;
        memset(&c->ov, 0, sizeof(c->ov));
        c->io_op = 2;
        c->wbuf.buf = c->out_buf + c->out_sent;
        c->wbuf.len = chunk;
        atomic_store_explicit(&c->io_pending, 1, memory_order_release);
        DWORD sent = 0;
        int rc = WSASend((SOCKET)c->sock, &c->wbuf, 1, &sent, 0, &c->ov, NULL);
        int failed = rc == SOCKET_ERROR && WSAGetLastError() != WSA_IO_PENDING;
        if (failed) {
            atomic_store_explicit(&c->io_pending, 0, memory_order_relaxed);
        }
        LeaveCriticalSection(&ev->mu);
        if (failed) {
            llir_iocp_close_conn(ev, cid);
        }
        return;
    }
}

LLIR_FN void llir_iocp_send_static(LlirEvServer* ev, int cid, int status, const char* msg) {
    LlirEvConn* c = &ev->conns[cid];
    char buf[512];
    size_t blen = strlen(msg);
    int n = snprintf(
        buf, sizeof(buf),
        "HTTP/1.1 %d %s\r\nContent-Type: text/plain\r\nContent-Length: %zu\r\n"
        "Connection: close\r\nX-Content-Type-Options: nosniff\r\n\r\n%s",
        status, msg, blen, msg
    );
    if (n <= 0) {
        llir_iocp_close_conn(ev, cid);
        return;
    }
    char* ob = (char*)malloc((size_t)n);
    if (!ob) {
        llir_iocp_close_conn(ev, cid);
        return;
    }
    memcpy(ob, buf, (size_t)n);
    if (c->out_buf) {
        llir_resp_capture_free(c->out_buf, c->out_cap);
    }
    c->out_buf = ob;
    c->out_len = (size_t)n;
    c->out_sent = 0;
    c->out_cap = 0;
    c->keep_alive = 0;
    c->state = LLIR_CONN_WRITING;
    c->deadline_ms = llir_monotonic_ms() + ev->write_to_ms;
    llir_iocp_post_send(ev, cid);
}

LLIR_FN void llir_iocp_post_recv(LlirEvServer* ev, int cid) {
    LlirEvConn* c = &ev->conns[cid];
    size_t max_in = (c->state == LLIR_CONN_READING_BODY)
        ? (c->hdr_bytes + c->content_length)
        : ev->max_hdr;
    if (max_in > ev->max_hdr + ev->max_body) {
        llir_iocp_close_conn(ev, cid);
        return;
    }
    if (c->in_cap == 0 || (c->in_cap - c->in_len <= 512 && c->in_len < max_in)) {
        size_t new_cap = c->in_cap ? c->in_cap * 2 : 4096;
        if (new_cap < c->in_len + 4096) new_cap = c->in_len + 4096;
        if (new_cap > ev->max_hdr + ev->max_body + 1) {
            new_cap = ev->max_hdr + ev->max_body + 1;
        }
        if (new_cap > c->in_cap) {
            size_t old_cap = c->in_cap;
            if (!llir_ev_ingress_reserve(ev, new_cap)) {
                atomic_fetch_add(&ev->m_503, 1);
                llir_iocp_send_static(ev, cid, 503, "Service Unavailable");
                return;
            }
            char* nb = (char*)realloc(c->in_buf, new_cap);
            if (!nb) {
                llir_ev_ingress_release(ev, new_cap);
                llir_iocp_close_conn(ev, cid);
                return;
            }
            c->in_buf = nb;
            c->in_cap = new_cap;
            llir_ev_ingress_release(ev, old_cap);
        }
    }
    if (c->in_cap <= c->in_len + 1) {
        llir_iocp_send_static(ev, cid, 400, "Bad Request");
        return;
    }
    size_t avail = c->in_cap - c->in_len - 1;
    if (avail > 65536U) avail = 65536U;
    EnterCriticalSection(&ev->mu);
    if (g_llir_stop || atomic_load_explicit(&ev->iocp_force_cancel, memory_order_acquire)) {
        LeaveCriticalSection(&ev->mu);
        llir_iocp_close_conn(ev, cid);
        return;
    }
    int rn = recv((SOCKET)c->sock, c->in_buf + c->in_len, (int)avail, 0);
    if (rn > 0) {
        c->in_len += (size_t)rn;
        c->in_buf[c->in_len] = '\0';
        LeaveCriticalSection(&ev->mu);
        llir_iocp_progress_inbuf(ev, cid);
        return;
    }
    if (rn == 0 || WSAGetLastError() != WSAEWOULDBLOCK) {
        LeaveCriticalSection(&ev->mu);
        llir_iocp_close_conn(ev, cid);
        return;
    }
    memset(&c->ov, 0, sizeof(c->ov));
    c->io_op = 1;
    c->wbuf.buf = c->in_buf + c->in_len;
    c->wbuf.len = (ULONG)avail;
    atomic_store_explicit(&c->io_pending, 1, memory_order_release);
    DWORD flags = 0;
    DWORD recvd = 0;
    int rc = WSARecv((SOCKET)c->sock, &c->wbuf, 1, &recvd, &flags, &c->ov, NULL);
    int failed = rc == SOCKET_ERROR && WSAGetLastError() != WSA_IO_PENDING;
    if (failed) {
        atomic_store_explicit(&c->io_pending, 0, memory_order_relaxed);
    }
    LeaveCriticalSection(&ev->mu);
    if (failed) {
        llir_iocp_close_conn(ev, cid);
    }
}

LLIR_FN void llir_iocp_progress_inbuf(LlirEvServer* ev, int cid) {
    LlirEvConn* c = &ev->conns[cid];
    uint64_t now = llir_monotonic_ms();
    if (c->state == LLIR_CONN_KEEPALIVE && c->in_len > 0) {
        c->state = LLIR_CONN_READING_HEADERS;
        c->deadline_ms = now + ev->hdr_to_ms;
    }
    if (c->state == LLIR_CONN_READING_HEADERS) {
        size_t eoh_sep = 0;
        const char* hdr_end = llir_sock_find_eoh(c->in_buf, c->in_len, &eoh_sep);
        if (!hdr_end) {
            if (c->in_len >= ev->max_hdr) {
                llir_sec_log("http", "400 Bad Request: oversized headers");
                llir_iocp_send_static(ev, cid, 400, "Bad Request");
                return;
            }
            llir_iocp_post_recv(ev, cid);
            return;
        }
        size_t hdr_bytes = (size_t)(hdr_end - c->in_buf) + eoh_sep;
        if (hdr_bytes > ev->max_hdr) {
            llir_sec_log("http", "400 Bad Request: oversized headers");
            llir_iocp_send_static(ev, cid, 400, "Bad Request");
            return;
        }
        size_t cl = 0;
        int ka = 1;
        if (!llir_http_validate_headers(c->in_buf, hdr_end, ev->max_body, &cl, &ka)) {
            llir_iocp_send_static(ev, cid, 400, "Bad Request");
            return;
        }
        c->hdr_bytes = hdr_bytes;
        c->content_length = cl;
        c->keep_alive = ka;
        c->state = LLIR_CONN_READING_BODY;
        c->deadline_ms = now + ev->body_to_ms;
    }
    if (c->state == LLIR_CONN_READING_BODY) {
        size_t want = c->hdr_bytes + c->content_length;
        if (c->in_len >= want) {
            if (ev->fast_handler && llir_ev_try_fast_path(ev, cid, want, now)) {
                llir_iocp_post_send(ev, cid);
                return;
            }
            if (!llir_ev_enqueue_work(ev, cid, want)) {
                llir_iocp_send_static(ev, cid, 503, "Service Unavailable");
            }
            return;
        }
        llir_iocp_post_recv(ev, cid);
    }
}

static DWORD WINAPI llir_iocp_worker_thread(LPVOID p) {
    LlirEvServer* ev = (LlirEvServer*)p;
    for (;;) {
        DWORD bytes = 0;
        ULONG_PTR key = 0;
        LPOVERLAPPED ov = NULL;
        BOOL ok = GetQueuedCompletionStatus(ev->iocp, &bytes, &key, &ov, INFINITE);
        if (key == (ULONG_PTR)0xFFFFFFFFU && ov == NULL) {
            break;
        }
        int cid = (int)key;
        if (cid < 0 || cid >= LLIR_EV_MAX_CONNS) continue;
        LlirEvConn* c = &ev->conns[cid];
        if (ov == &c->done_ov) {
            if (atomic_load_explicit(&ev->iocp_force_cancel, memory_order_acquire)) {
                llir_iocp_close_conn(ev, cid);
                continue;
            }
            c->deadline_ms = llir_monotonic_ms() + ev->write_to_ms;
            llir_iocp_post_send(ev, cid);
            continue;
        }
        atomic_store_explicit(&c->io_pending, 0, memory_order_relaxed);
        int io_op = atomic_load_explicit(&c->io_op, memory_order_relaxed);
        if (atomic_load_explicit(&ev->iocp_force_cancel, memory_order_acquire) ||
            (g_llir_stop && io_op == 1)) {
            llir_iocp_close_conn(ev, cid);
            continue;
        }
        if (!ok || bytes == 0) {
            llir_iocp_close_conn(ev, cid);
            continue;
        }
        if (io_op == 1) {
            c->in_len += (size_t)bytes;
            if (c->in_len < c->in_cap) c->in_buf[c->in_len] = '\0';
            llir_iocp_progress_inbuf(ev, cid);
        } else if (io_op == 2) {
            c->out_sent += (size_t)bytes;
            if (c->out_sent < c->out_len) {
                llir_iocp_post_send(ev, cid);
                continue;
            }
            llir_iocp_finish_send(ev, cid);
        }
    }
    llir_sql_close_worker_read_db();
    llir_scratch_thread_cleanup();
    return 0;
}

LLIR_FN void llir_iocp_accept_all(LlirEvServer* ev, int listen_sock) {
    uint64_t now = llir_monotonic_ms();
    for (;;) {
        int csock = llir_sock_accept(listen_sock);
        if (csock < 0) break;
        llir_sock_set_nonblock(csock, 1);
        {
            int nodelay = 1;
            setsockopt((SOCKET)csock, IPPROTO_TCP, TCP_NODELAY,
                       (const char*)&nodelay, sizeof(nodelay));
        }
        EnterCriticalSection(&ev->mu);
        int cid = -1;
        for (size_t i = 0; i < ev->max_conns; i++) {
            if (ev->conns[i].state == LLIR_CONN_FREE) {
                cid = (int)i;
                break;
            }
        }
        if (cid < 0) {
            LeaveCriticalSection(&ev->mu);
            llir_sock_close(csock);
            continue;
        }
        LlirEvConn* c = &ev->conns[cid];
        if (cid > ev->max_cid) ev->max_cid = cid;
        c->sock = csock;
        c->ssl = NULL;
        c->tls_want_write = 0;
        c->in_len = 0;
        c->hdr_bytes = 0;
        c->content_length = 0;
        c->keep_alive = 1;
        c->ka_count = 0;
        c->out_buf = NULL;
        c->out_len = 0;
        c->out_sent = 0;
        c->out_cap = 0;
        c->io_op = 0;
        atomic_store_explicit(&c->io_pending, 0, memory_order_relaxed);
        c->state = LLIR_CONN_READING_HEADERS;
        c->deadline_ms = now + ev->hdr_to_ms;
        c->gen++;
        atomic_fetch_add(&ev->m_active_conns, 1);
        LeaveCriticalSection(&ev->mu);

        if (!CreateIoCompletionPort((HANDLE)(SOCKET)csock, ev->iocp, (ULONG_PTR)cid, 0)) {
            llir_iocp_close_conn(ev, cid);
            continue;
        }
        llir_iocp_post_recv(ev, cid);
    }
}

LLIR_FN int llir_iocp_sweep_timeouts(LlirEvServer* ev, int draining) {
    uint64_t now = llir_monotonic_ms();
    if (!draining && ev->last_sweep_ms != 0 && (now - ev->last_sweep_ms) < 50ULL) {
        return ev->max_cid + 1;
    }
    ev->last_sweep_ms = now;
    int active = atomic_load(&ev->m_active_conns);
    EnterCriticalSection(&ev->mu);
    int limit = ev->max_cid;
    if (limit >= LLIR_EV_MAX_CONNS) limit = LLIR_EV_MAX_CONNS - 1;
    for (int i = 0; i <= limit; i++) {
        LlirEvConn* c = &ev->conns[i];
        if (atomic_load_explicit(&c->io_pending, memory_order_acquire) == 1 && c->sock >= 0) {
            int io_op = atomic_load_explicit(&c->io_op, memory_order_relaxed);
            int force_cancel = atomic_load_explicit(&ev->iocp_force_cancel, memory_order_acquire);
            if ((draining && (force_cancel || io_op == 1)) || now >= c->deadline_ms) {
                if (!draining) atomic_fetch_add(&ev->m_timeouts, 1);
                CancelIoEx((HANDLE)(SOCKET)c->sock, NULL);
            }
        }
    }
    LeaveCriticalSection(&ev->mu);
    return active;
}

LLIR_FN size_t llir_iocp_pending_io_count(LlirEvServer* ev) {
    size_t pending = 0;
    for (size_t i = 0; i < ev->max_conns; i++) {
        if (atomic_load_explicit(&ev->conns[i].io_pending, memory_order_acquire) == 1) {
            pending++;
        }
    }
    return pending;
}

LLIR_FN void llir_win_iocp_serve_run(LlirEvServer* ev, int listen_sock) {
    ev->iocp = CreateIoCompletionPort(INVALID_HANDLE_VALUE, NULL, 0, 0);
    if (!ev->iocp) {
        llir_sock_close(listen_sock);
        return;
    }
    ev->iocp_mode = 1;

    SYSTEM_INFO si;
    GetSystemInfo(&si);
    int n_iocp = (int)si.dwNumberOfProcessors;
    if (n_iocp < 2) n_iocp = 2;
    if (n_iocp > 8) n_iocp = 8;
    HANDLE iocp_threads[8];
    int iocp_spawned = 0;
    for (int i = 0; i < n_iocp; i++) {
        HANDLE h = CreateThread(NULL, 0, llir_iocp_worker_thread, ev, 0, NULL);
        if (h) iocp_threads[iocp_spawned++] = h;
    }
    if (iocp_spawned == 0) {
        ev->iocp_mode = 0;
        CloseHandle(ev->iocp);
        ev->iocp = NULL;
        llir_sock_close(listen_sock);
        return;
    }

    int listener_open = 1;
    uint64_t drain_end = 0;
    for (;;) {
        int draining = g_llir_stop ? 1 : 0;
        if (draining) {
            if (drain_end == 0) {
                if (listener_open) {
                    llir_sock_close(listen_sock);
                    listener_open = 0;
                }
                drain_end = llir_monotonic_ms() + 2000ULL;
            }
            llir_iocp_sweep_timeouts(ev, 1);
            if (llir_monotonic_ms() >= drain_end) {
                EnterCriticalSection(&ev->mu);
                atomic_store_explicit(&ev->iocp_force_cancel, 1, memory_order_release);
                LeaveCriticalSection(&ev->mu);
                llir_iocp_sweep_timeouts(ev, 1);
                while (llir_iocp_pending_io_count(ev) != 0) Sleep(1);
                break;
            }
            if (atomic_load(&ev->m_active_conns) == 0 && llir_iocp_pending_io_count(ev) == 0) {
                break;
            }
            Sleep(10);
            continue;
        }
        llir_iocp_sweep_timeouts(ev, 0);
        struct pollfd lpfd;
        lpfd.fd = (SOCKET)listen_sock;
        lpfd.events = POLLRDNORM;
        lpfd.revents = 0;
        int pr = WSAPoll(&lpfd, 1, 50);
        if (pr > 0 && (lpfd.revents & POLLRDNORM)) {
            llir_iocp_accept_all(ev, listen_sock);
        }
    }

    for (int i = 0; i < iocp_spawned; i++) {
        PostQueuedCompletionStatus(ev->iocp, 0, (ULONG_PTR)0xFFFFFFFFU, NULL);
    }
    if (iocp_spawned > 0) {
        WaitForMultipleObjects((DWORD)iocp_spawned, iocp_threads, TRUE, INFINITE);
        for (int i = 0; i < iocp_spawned; i++) CloseHandle(iocp_threads[i]);
    }
    /* Keep the completion port and connection storage alive while blocking workers drain. */
    if (listener_open) llir_sock_close(listen_sock);
}
#endif

LLIR_FN void llir_sock_serve_run_ev_ex(int listen_sock, LlirServeWorker worker, void* tls_ctx) {
    if (listen_sock < 0 || !worker) return;
    llir_install_sig_handlers();
    g_llir_stop = 0;

    LlirEvServer* ev = (LlirEvServer*)calloc(1, sizeof(LlirEvServer));
    if (!ev) return;
    for (int i = 0; i < LLIR_EV_MAX_CONNS; i++) {
        ev->conns[i].sock = -1;
#ifdef _WIN32
        atomic_init(&ev->conns[i].state, LLIR_CONN_FREE);
        atomic_init(&ev->conns[i].deadline_ms, 0);
        atomic_init(&ev->conns[i].io_op, 0);
        atomic_init(&ev->conns[i].io_pending, 0);
#endif
    }
    ev->worker = worker;
    const char* fpe = getenv("LLIR_EV_FAST_PATH");
    ev->fast_handler = (!tls_ctx && !(fpe && fpe[0] == '0')) ? g_llir_tls_fast_handler : NULL;
    const char* me = getenv("LLIR_METRICS");
    ev->metrics_enabled = (me && me[0] == '1') ? 1 : 0;
    const char* ae = getenv("LLIR_ACCESS_LOG");
    ev->access_log_enabled = (ae && ae[0] == '1') ? 1 : 0;
    ev->tls_ctx = tls_ctx;
    ev->max_cid = -1;
    ev->last_sweep_ms = 0;
    ev->wake_r = -1;
    ev->wake_w = -1;
    ev->max_conns = llir_ev_limit("LLIR_MAX_CONNS", LLIR_EV_MAX_CONNS, 1, LLIR_EV_MAX_CONNS);
    ev->max_queue = llir_ev_limit("LLIR_QUEUE_CAP", LLIR_SERVE_QUEUE_CAP, 1, LLIR_SERVE_QUEUE_CAP);
    ev->max_hdr = llir_ev_limit("LLIR_MAX_HDR", LLIR_EV_MAX_HDR, 1024U, 65536U);
    ev->max_body = llir_ev_limit("LLIR_MAX_BODY", LLIR_EV_MAX_BODY, 1024U, 16777216U);
    ev->max_ingress = llir_ev_limit("LLIR_INGRESS_BUFFER_MAX", 64U * 1024U * 1024U, 4096U, 1073741824U);
    atomic_init(&ev->ingress_bytes, 0);
    ev->tls_to_ms = llir_ev_timeout_ms("LLIR_TLS_HANDSHAKE_TIMEOUT_MS", 5000ULL);
    ev->hdr_to_ms = llir_ev_timeout_ms("LLIR_HEADER_TIMEOUT_MS", 5000ULL);
    ev->body_to_ms = llir_ev_timeout_ms("LLIR_BODY_TIMEOUT_MS", 15000ULL);
    ev->ka_to_ms = llir_ev_timeout_ms("LLIR_KEEPALIVE_TIMEOUT_MS", 10000ULL);
    ev->write_to_ms = llir_ev_timeout_ms("LLIR_WRITE_TIMEOUT_MS", 15000ULL);

    llir_sock_set_nonblock(listen_sock, 1);

#ifdef _WIN32
    InitializeCriticalSection(&ev->mu);
    InitializeConditionVariable(&ev->cv_work);
    atomic_init(&ev->iocp_force_cancel, 0);
    const char* iocp_env = getenv("LLIR_WIN_IOCP");
    int use_iocp = (!tls_ctx && !(iocp_env && iocp_env[0] == '0')) ? 1 : 0;
    if (!use_iocp) {
        llir_ev_make_wake_pair(&ev->wake_r, &ev->wake_w);
    }
    HANDLE threads[LLIR_SERVE_MAX_THREADS];
    int spawned = 0;
    int worker_limit = llir_serve_worker_count();
    for (int i = 0; i < worker_limit; i++) {
        HANDLE h = CreateThread(NULL, 0, llir_ev_win_worker, ev, 0, NULL);
        if (h) threads[spawned++] = h;
    }
    if (use_iocp) {
        llir_win_iocp_serve_run(ev, listen_sock);
        EnterCriticalSection(&ev->mu);
        ev->stop = 1;
        WakeAllConditionVariable(&ev->cv_work);
        LeaveCriticalSection(&ev->mu);
        for (int i = 0; i < spawned; i++) {
            WaitForSingleObject(threads[i], INFINITE);
            CloseHandle(threads[i]);
        }
        for (int i = 0; i < LLIR_EV_MAX_CONNS; i++) {
            if (ev->conns[i].state != LLIR_CONN_FREE) llir_iocp_close_conn(ev, i);
        }
        if (ev->iocp) {
            CloseHandle(ev->iocp);
            ev->iocp = NULL;
        }
        ev->iocp_mode = 0;
        DeleteCriticalSection(&ev->mu);
        free(ev);
        return;
    }
#else
    pthread_mutex_init(&ev->mu, NULL);
    pthread_cond_init(&ev->cv_work, NULL);
    int wp[2] = {-1, -1};
    if (pipe(wp) == 0) {
        llir_sock_set_nonblock(wp[0], 1);
        llir_sock_set_nonblock(wp[1], 1);
        ev->wake_r = wp[0];
        ev->wake_w = wp[1];
    }
    pthread_t threads[LLIR_SERVE_MAX_THREADS];
    int spawned = 0;
    int worker_limit = llir_serve_worker_count();
    for (int i = 0; i < worker_limit; i++) {
        if (pthread_create(&threads[spawned], NULL, llir_ev_posix_worker, ev) == 0) {
            spawned++;
        }
    }
#endif

    int listener_open = 1;
#ifdef __linux__
    ev->epfd = epoll_create1(EPOLL_CLOEXEC);
    if (ev->epfd >= 0) {
        struct epoll_event le = {0};
        le.events = EPOLLIN;
        le.data.u32 = 0xFFFFFFFEU;
        epoll_ctl(ev->epfd, EPOLL_CTL_ADD, listen_sock, &le);
        if (ev->wake_r >= 0) {
            struct epoll_event we = {0};
            we.events = EPOLLIN;
            we.data.u32 = 0xFFFFFFFFU;
            epoll_ctl(ev->epfd, EPOLL_CTL_ADD, ev->wake_r, &we);
        }
    }
    struct epoll_event events[128];
    uint64_t drain_end = 0;
    for (;;) {
        int draining = g_llir_stop ? 1 : 0;
        if (draining) {
            if (drain_end == 0) {
                if (ev->epfd >= 0) epoll_ctl(ev->epfd, EPOLL_CTL_DEL, listen_sock, NULL);
                if (listener_open) {
                    llir_sock_close(listen_sock);
                    listener_open = 0;
                }
                drain_end = llir_monotonic_ms() + 2000ULL;
            }
            if (llir_ev_sweep_timeouts(ev, 1) == 0 || llir_monotonic_ms() >= drain_end) break;
        } else {
            llir_ev_sweep_timeouts(ev, 0);
        }
        if (ev->epfd < 0) break;
        int nfds = epoll_wait(ev->epfd, events, 128, 100);
        for (int i = 0; i < nfds; i++) {
            uint32_t tag = events[i].data.u32;
            uint32_t evf = events[i].events;
            if (tag == 0xFFFFFFFEU) {
                if (!draining) llir_ev_accept_all(ev, listen_sock);
            } else if (tag == 0xFFFFFFFFU) {
                llir_ev_process_done(ev);
            } else if (tag < LLIR_EV_MAX_CONNS) {
                int cid = (int)tag;
                if ((evf & (EPOLLIN | EPOLLOUT)) != 0) {
                    llir_ev_handle_ready(ev, cid, (evf & EPOLLIN) != 0,
                                         (evf & EPOLLOUT) != 0);
                } else if (evf & (EPOLLERR | EPOLLHUP)) {
                    llir_ev_close_conn(ev, cid);
                }
            }
        }
        llir_ev_process_done(ev);
    }
    if (ev->epfd >= 0) close(ev->epfd);
#else
    struct pollfd pfds[LLIR_EV_MAX_CONNS + 2];
    int pfd_cids[LLIR_EV_MAX_CONNS + 2];
    uint64_t drain_end = 0;
    for (;;) {
        int draining = g_llir_stop ? 1 : 0;
        if (draining) {
            if (drain_end == 0) {
                if (listener_open) {
                    llir_sock_close(listen_sock);
                    listener_open = 0;
                }
                drain_end = llir_monotonic_ms() + 2000ULL;
            }
            if (llir_ev_sweep_timeouts(ev, 1) == 0 || llir_monotonic_ms() >= drain_end) break;
        } else {
            llir_ev_sweep_timeouts(ev, 0);
        }
        int nfds = 0;
        if (!draining) {
#ifdef _WIN32
            pfds[nfds].fd = (SOCKET)listen_sock;
            pfds[nfds].events = POLLRDNORM;
#else
            pfds[nfds].fd = listen_sock;
            pfds[nfds].events = POLLIN;
#endif
            pfds[nfds].revents = 0;
            pfd_cids[nfds++] = -2;
        }
        if (ev->wake_r >= 0) {
#ifdef _WIN32
            pfds[nfds].fd = (SOCKET)ev->wake_r;
            pfds[nfds].events = POLLRDNORM;
#else
            pfds[nfds].fd = ev->wake_r;
            pfds[nfds].events = POLLIN;
#endif
            pfds[nfds].revents = 0;
            pfd_cids[nfds++] = -3;
        }
        int scan_limit = ev->max_cid;
        if (scan_limit >= LLIR_EV_MAX_CONNS) scan_limit = LLIR_EV_MAX_CONNS - 1;
        for (int i = 0; i <= scan_limit; i++) {
            LlirEvConn* c = &ev->conns[i];
            if (c->state == LLIR_CONN_FREE || c->sock < 0) continue;
            short evs = 0;
            if ((c->state == LLIR_CONN_WRITING &&
                 (!c->ssl || c->tls_want_write)) ||
                (c->state == LLIR_CONN_TLS_HANDSHAKE && c->tls_want_write)) {
                evs =
#ifdef _WIN32
                    POLLWRNORM;
#else
                    POLLOUT;
#endif
            } else if ((c->state == LLIR_CONN_WRITING && c->ssl) ||
                       c->state == LLIR_CONN_TLS_HANDSHAKE ||
                       c->state == LLIR_CONN_READING_HEADERS ||
                       c->state == LLIR_CONN_READING_BODY ||
                       c->state == LLIR_CONN_KEEPALIVE) {
                evs =
#ifdef _WIN32
                    POLLRDNORM;
#else
                    POLLIN;
#endif
            } else {
                continue;
            }
#ifdef _WIN32
            pfds[nfds].fd = (SOCKET)c->sock;
#else
            pfds[nfds].fd = c->sock;
#endif
            pfds[nfds].events = evs;
            pfds[nfds].revents = 0;
            pfd_cids[nfds++] = i;
        }
        int pr =
#ifdef _WIN32
            WSAPoll(pfds, (ULONG)nfds, 100);
#else
            poll(pfds, (nfds_t)nfds, 100);
#endif
        if (pr > 0) {
            for (int i = 0; i < nfds; i++) {
                short rev = pfds[i].revents;
                if (!rev) continue;
                int cid = pfd_cids[i];
                if (cid == -2) {
                    llir_ev_accept_all(ev, listen_sock);
                } else if (cid == -3) {
                    llir_ev_process_done(ev);
                } else if (cid >= 0) {
                    if (rev & (POLLERR | POLLHUP | POLLNVAL)) {
                        if (rev & (
#ifdef _WIN32
                            POLLRDNORM
#else
                            POLLIN
#endif
                        )) {
                            llir_ev_handle_ready(ev, cid, 1, 0);
                        } else {
                            llir_ev_close_conn(ev, cid);
                        }
                    } else {
                        llir_ev_handle_ready(ev, cid, (rev & (
#ifdef _WIN32
                            POLLRDNORM
#else
                            POLLIN
#endif
                        )) != 0, (rev & (
#ifdef _WIN32
                            POLLWRNORM
#else
                            POLLOUT
#endif
                        )) != 0);
                    }
                }
            }
        }
        llir_ev_process_done(ev);
    }
#endif

#ifdef _WIN32
    EnterCriticalSection(&ev->mu);
    ev->stop = 1;
    WakeAllConditionVariable(&ev->cv_work);
    LeaveCriticalSection(&ev->mu);
    if (spawned > 0) {
        DWORD wait_rc = WaitForMultipleObjects((DWORD)spawned, threads, TRUE, 3000);
        if (wait_rc != WAIT_OBJECT_0) {
            /* Keep ev and its synchronization state alive until every worker exits. */
            for (int i = 0; i < spawned; i++) {
                DWORD thread_rc;
                do {
                    thread_rc = WaitForSingleObject(threads[i], 1000);
                } while (thread_rc != WAIT_OBJECT_0);
            }
        }
        for (int i = 0; i < spawned; i++) CloseHandle(threads[i]);
    }
    DeleteCriticalSection(&ev->mu);
    if (ev->wake_r >= 0) llir_sock_close(ev->wake_r);
    if (ev->wake_w >= 0) llir_sock_close(ev->wake_w);
#else
    pthread_mutex_lock(&ev->mu);
    ev->stop = 1;
    pthread_cond_broadcast(&ev->cv_work);
    pthread_mutex_unlock(&ev->mu);
    for (int i = 0; i < spawned; i++) pthread_join(threads[i], NULL);
    pthread_mutex_destroy(&ev->mu);
    pthread_cond_destroy(&ev->cv_work);
    if (ev->wake_r >= 0) close(ev->wake_r);
    if (ev->wake_w >= 0) close(ev->wake_w);
#endif
    for (int i = 0; i < LLIR_EV_MAX_CONNS; i++) llir_ev_close_conn(ev, i);
    while (ev->work_count > 0) {
        free(ev->work_q[ev->work_head].raw_req);
        llir_ev_ingress_release(ev, ev->work_q[ev->work_head].raw_req_cap);
        ev->work_head = (ev->work_head + 1) % LLIR_SERVE_QUEUE_CAP;
        ev->work_count--;
    }
    while (ev->done_count > 0) {
        llir_resp_capture_free(ev->done_q[ev->done_head].out_buf, ev->done_q[ev->done_head].out_cap);
        ev->done_head = (ev->done_head + 1) % LLIR_EV_DONE_CAP;
        ev->done_count--;
    }
    free(ev);
    if (listener_open) llir_sock_close(listen_sock);
}

LLIR_FN void llir_sock_serve_run_ev(int listen_sock, LlirServeWorker worker) {
    llir_sock_serve_run_ev_ex(listen_sock, worker, NULL);
}

LLIR_FN void llir_sock_serve_run_tls(int listen_sock, LlirServeWorker worker, void* tls_ctx) {
    const char* leg = getenv("LLIR_LEGACY_SERVE");
    if (leg && leg[0] == '1') {
        llir_sock_serve_run_legacy(listen_sock, worker);
        return;
    }
    llir_sock_serve_run_ev_ex(listen_sock, worker, tls_ctx);
}

LLIR_FN void llir_sock_serve_run(int listen_sock, LlirServeWorker worker) {
    const char* leg = getenv("LLIR_LEGACY_SERVE");
    if (leg && leg[0] == '1') {
        llir_sock_serve_run_legacy(listen_sock, worker);
        return;
    }
    llir_sock_serve_run_ev(listen_sock, worker);
}

LLIR_FN void llir_win_msg(const char* title, const char* body) {
#ifdef _WIN32
    MessageBoxA(NULL, body ? body : "", title ? title : "", MB_OK | MB_ICONINFORMATION);
#else
    printf("[%s] %s\n", title ? title : "", body ? body : "");
#endif
}

LLIR_FN void llir_win_create(const char* title, int width, int height) {
#ifdef _WIN32
    if (llir_ui_win_open(title, width, height) == 0) llir_ui_run();
#else
    printf("[Native Window: %s (%dx%d)]\n", title ? title : "", width, height);
#endif
}

#ifdef _WIN32
LLIR_FN void llir_win32_append_arg(char** buf, size_t* len, size_t* cap, const char* arg) {
    size_t alen = strlen(arg);
    size_t needed = *len + alen * 2 + 5;
    if (needed > *cap) {
        size_t ncap = needed * 2;
        char* nb = (char*)llir_realloc(*buf, ncap);
        if (!nb) return;
        *buf = nb;
        *cap = ncap;
    }
    if (*len > 0) {
        (*buf)[(*len)++] = ' ';
    }
    (*buf)[(*len)++] = '"';
    for (size_t i = 0; i < alen; i++) {
        size_t bs = 0;
        while (i < alen && arg[i] == '\\') {
            bs++;
            i++;
        }
        if (i == alen) {
            for (size_t k = 0; k < bs * 2; k++) (*buf)[(*len)++] = '\\';
            break;
        } else if (arg[i] == '"') {
            for (size_t k = 0; k < bs * 2 + 1; k++) (*buf)[(*len)++] = '\\';
            (*buf)[(*len)++] = '"';
        } else {
            for (size_t k = 0; k < bs; k++) (*buf)[(*len)++] = '\\';
            (*buf)[(*len)++] = arg[i];
        }
    }
    (*buf)[(*len)++] = '"';
    (*buf)[*len] = '\0';
}
#endif

LLIR_FN const char* llir_exec_argv_status(const char* const* argv, int* out_code) {
    if (out_code) *out_code = -1;
    if (!argv || !argv[0]) return "";
#ifdef _WIN32
    size_t cap = 512;
    size_t len = 0;
    char* cmdline = (char*)llir_alloc(cap);
    if (!cmdline) return "";
    for (size_t i = 0; argv[i] != NULL; i++) {
        llir_win32_append_arg(&cmdline, &len, &cap, argv[i]);
    }
    SECURITY_ATTRIBUTES sa;
    sa.nLength = sizeof(sa);
    sa.lpSecurityDescriptor = NULL;
    sa.bInheritHandle = TRUE;
    HANDLE hRead = NULL, hWrite = NULL;
    if (!CreatePipe(&hRead, &hWrite, &sa, 0)) {
        llir_free(cmdline);
        return "";
    }
    SetHandleInformation(hRead, HANDLE_FLAG_INHERIT, 0);
    STARTUPINFOA si;
    ZeroMemory(&si, sizeof(si));
    si.cb = sizeof(si);
    si.hStdOutput = hWrite;
    si.hStdError = hWrite;
    si.dwFlags |= STARTF_USESTDHANDLES;
    PROCESS_INFORMATION pi;
    ZeroMemory(&pi, sizeof(pi));
    BOOL ok = CreateProcessA(NULL, cmdline, NULL, NULL, TRUE, CREATE_NO_WINDOW, NULL, NULL, &si, &pi);
    CloseHandle(hWrite);
    llir_free(cmdline);
    if (!ok) {
        CloseHandle(hRead);
        return "";
    }
    size_t out_cap = 4096;
    size_t out_len = 0;
    const size_t max_out = 16U * 1024U * 1024U;
    char* out_buf = (char*)llir_alloc(out_cap);
    if (out_buf) {
        for (;;) {
            if (out_len + 1 >= out_cap) {
                if (out_cap >= max_out) break;
                size_t ncap = (out_cap <= max_out / 2) ? (out_cap * 2) : (max_out + 1);
                char* nb = (char*)llir_realloc(out_buf, ncap);
                if (!nb) break;
                out_buf = nb;
                out_cap = ncap;
            }
            DWORD bytes_read = 0;
            if (!ReadFile(hRead, out_buf + out_len, (DWORD)(out_cap - out_len - 1), &bytes_read, NULL) || bytes_read == 0) {
                break;
            }
            out_len += (size_t)bytes_read;
        }
        out_buf[out_len] = '\0';
    }
    CloseHandle(hRead);
    WaitForSingleObject(pi.hProcess, INFINITE);
    DWORD exit_code = 0;
    if (GetExitCodeProcess(pi.hProcess, &exit_code) && out_code) {
        *out_code = (int)exit_code;
    }
    CloseHandle(pi.hProcess);
    CloseHandle(pi.hThread);
    return out_buf ? out_buf : "";
#else
    int pipefd[2];
    if (pipe(pipefd) != 0) return "";
    pid_t pid = fork();
    if (pid < 0) {
        close(pipefd[0]);
        close(pipefd[1]);
        return "";
    }
    if (pid == 0) {
        close(pipefd[0]);
        dup2(pipefd[1], STDOUT_FILENO);
        close(pipefd[1]);
        execvp(argv[0], (char* const*)argv);
        _exit(127);
    }
    close(pipefd[1]);
    size_t out_cap = 4096;
    size_t out_len = 0;
    const size_t max_out = 16U * 1024U * 1024U;
    char* out_buf = (char*)llir_alloc(out_cap);
    if (out_buf) {
        for (;;) {
            if (out_len + 1 >= out_cap) {
                if (out_cap >= max_out) break;
                size_t ncap = (out_cap <= max_out / 2) ? (out_cap * 2) : (max_out + 1);
                char* nb = (char*)llir_realloc(out_buf, ncap);
                if (!nb) break;
                out_buf = nb;
                out_cap = ncap;
            }
            ssize_t nr = read(pipefd[0], out_buf + out_len, out_cap - out_len - 1);
            if (nr <= 0) break;
            out_len += (size_t)nr;
        }
        out_buf[out_len] = '\0';
    }
    close(pipefd[0]);
    int status = 0;
    waitpid(pid, &status, 0);
    if (out_code) {
        if (WIFEXITED(status)) *out_code = WEXITSTATUS(status);
        else *out_code = -1;
    }
    return out_buf ? out_buf : "";
#endif
}

LLIR_FN const char* llir_exec_argv(const char* const* argv) {
    return llir_exec_argv_status(argv, NULL);
}

LLIR_FN const char* llir_env_get(const char* name, const char* fallback) {
    if (!name || name[0] == '\0') return fallback ? fallback : "";
    const char* v = getenv(name);
    if (!v) return fallback ? fallback : "";
    return v;
}

LLIR_FN const char* llir_sh_exec_line(const char* cmd) {
    if (!cmd || cmd[0] == '\0') return "";
    const char* argv[65];
    int argc = 0;
    const char* p = cmd;
    while (*p && argc < 64) {
        while (*p == ' ' || *p == '\t' || *p == '\n' || *p == '\r') p++;
        if (!*p) break;
        char quote = 0;
        if (*p == '"' || *p == '\'') quote = *p++;
        const char* st = p;
        if (quote) {
            while (*p && *p != quote) p++;
        } else {
            while (*p && *p != ' ' && *p != '\t' && *p != '\n' && *p != '\r') p++;
        }
        size_t len = (size_t)(p - st);
        char* arg = (char*)llir_scratch_alloc(len + 1);
        if (!arg) break;
        if (len > 0) memcpy(arg, st, len);
        arg[len] = '\0';
        argv[argc++] = arg;
        if (quote && *p == quote) p++;
    }
    argv[argc] = NULL;
    if (argc == 0) return "";
    int code = 0;
    const char* out = llir_exec_argv_status(argv, &code);
    if (code != 0) llir_set_err("command failed");
    return out;
}

LLIR_FN const char* llir_sh_exec_argv(int argc, const char* const* argv) {
    if (argc <= 0 || !argv) return "";
    int code = 0;
    const char* out = llir_exec_argv_status(argv, &code);
    if (code != 0) llir_set_err("command failed");
    return out;
}

LLIR_FN int llir_hdr_is_safe(const char* s) {
    if (!s) return 0;
    for (const char* p = s; *p; p++) {
        if (*p == '\r' || *p == '\n' || *p == '\0') return 0;
    }
    return 1;
}

LLIR_FN size_t llir_http_max_body(void) {
    const char* env = getenv("LLIR_HTTP_MAX_BODY");
    if (env && env[0] >= '1' && env[0] <= '9') {
        size_t v = (size_t)strtoull(env, NULL, 10);
        if (v >= 1024U && v <= 256U * 1024U * 1024U) return v;
    }
    return 16U * 1024U * 1024U;
}

#ifndef _WIN32
typedef void LLIR_CURL;
typedef struct llir_curl_slist llir_curl_slist;
typedef LLIR_CURL* (*llir_curl_init_fn)(void);
typedef void (*llir_curl_cleanup_fn)(LLIR_CURL*);
typedef void (*llir_curl_reset_fn)(LLIR_CURL*);
typedef int (*llir_curl_setopt_fn)(LLIR_CURL*, int, ...);
typedef int (*llir_curl_perform_fn)(LLIR_CURL*);
typedef int (*llir_curl_getinfo_fn)(LLIR_CURL*, int, ...);
typedef llir_curl_slist* (*llir_curl_slist_append_fn)(llir_curl_slist*, const char*);
typedef void (*llir_curl_slist_free_fn)(llir_curl_slist*);

typedef struct LlirCurlApi {
    int loaded;
    int ok;
    llir_curl_init_fn easy_init;
    llir_curl_cleanup_fn easy_cleanup;
    llir_curl_reset_fn easy_reset;
    llir_curl_setopt_fn easy_setopt;
    llir_curl_perform_fn easy_perform;
    llir_curl_getinfo_fn easy_getinfo;
    llir_curl_slist_append_fn slist_append;
    llir_curl_slist_free_fn slist_free_all;
} LlirCurlApi;

LLIR_GLOBAL LlirCurlApi g_llir_curl = {0};
static pthread_once_t g_llir_curl_once = PTHREAD_ONCE_INIT;
static _Thread_local LLIR_CURL* g_llir_curl_worker_handle = NULL;

LLIR_FN void llir_http_thread_cleanup(void) {
    if (g_llir_curl_worker_handle && g_llir_curl.easy_cleanup) {
        g_llir_curl.easy_cleanup(g_llir_curl_worker_handle);
        g_llir_curl_worker_handle = NULL;
    }
}

static void llir_curl_load_once(void) {
    g_llir_curl.loaded = 1;
    void* lib = dlopen("libcurl.so.4", RTLD_LAZY);
    if (!lib) lib = dlopen("libcurl-gnutls.so.4", RTLD_LAZY);
    if (!lib) lib = dlopen("libcurl.so", RTLD_LAZY);
    if (!lib) return;
    llir_s3_load_sym(lib, "curl_easy_init", &g_llir_curl.easy_init, sizeof(void*));
    llir_s3_load_sym(lib, "curl_easy_cleanup", &g_llir_curl.easy_cleanup, sizeof(void*));
    llir_s3_load_sym(lib, "curl_easy_reset", &g_llir_curl.easy_reset, sizeof(void*));
    llir_s3_load_sym(lib, "curl_easy_setopt", &g_llir_curl.easy_setopt, sizeof(void*));
    llir_s3_load_sym(lib, "curl_easy_perform", &g_llir_curl.easy_perform, sizeof(void*));
    llir_s3_load_sym(lib, "curl_easy_getinfo", &g_llir_curl.easy_getinfo, sizeof(void*));
    llir_s3_load_sym(lib, "curl_slist_append", &g_llir_curl.slist_append, sizeof(void*));
    llir_s3_load_sym(lib, "curl_slist_free_all", &g_llir_curl.slist_free_all, sizeof(void*));
    g_llir_curl.ok = (g_llir_curl.easy_init && g_llir_curl.easy_cleanup && g_llir_curl.easy_reset &&
                      g_llir_curl.easy_setopt && g_llir_curl.easy_perform &&
                      g_llir_curl.easy_getinfo) ? 1 : 0;
}

LLIR_FN int llir_curl_ensure(void) {
    if (pthread_once(&g_llir_curl_once, llir_curl_load_once) != 0) return 0;
    return g_llir_curl.ok;
}

static size_t llir_curl_write_cb(char* ptr, size_t size, size_t nmemb, void* userdata) {
    if (size > 0 && nmemb > SIZE_MAX / size) return 0;
    size_t total = size * nmemb;
    LlirSB* sb = (LlirSB*)userdata;
    if (!sb) return 0;
    const size_t max_body = llir_http_max_body();
    if (total > max_body || sb->len > max_body - total) {
        return 0;
    }
    if (total == 0) return 0;
    if (!ptr || !llir_sb_reserve_append(sb, total)) return 0;
    memcpy(sb->data + sb->len, ptr, total);
    sb->len += total;
    sb->data[sb->len] = '\0';
    return total;
}

LLIR_FN const char* llir_http_inproc(
    const char* method, const char* url, const char* body,
    const char** hdrs, int nhdrs, int block_priv, int* handled
) {
    *handled = 0;
    if (!llir_curl_ensure()) return "";
    LLIR_CURL* c = g_llir_curl_worker_handle;
    if (!c) {
        c = g_llir_curl.easy_init();
        if (!c) return "";
        g_llir_curl_worker_handle = c;
    } else {
        g_llir_curl.easy_reset(c);
    }
    *handled = 1;

    llir_curl_slist* list = NULL;
    llir_curl_slist* resolve_list = NULL;
    const char* setup_error = "http request setup failed";
    if (nhdrs > 0 && (!g_llir_curl.slist_append || !g_llir_curl.slist_free_all)) goto setup_failed;
    for (int i = 0; i < nhdrs; i++) {
        llir_curl_slist* next = g_llir_curl.slist_append(list, hdrs[i]);
        if (!next) goto setup_failed;
        list = next;
    }
    if (block_priv) {
        LlirUrlParts up;
        char pin_ip[128] = {0};
        if (!llir_parse_url(url, &up) || !llir_resolve_validate_host(up.host, up.port, 1, pin_ip, sizeof(pin_ip))) {
            setup_error = "private network target blocked";
            goto setup_failed;
        }
        setup_error = "http address pinning failed";
        if (!pin_ip[0]) goto setup_failed;
        /* An IPv6 literal in the URL is already an unambiguous pinned target.
           --resolve did not accept IPv6 host components before curl 8.13. */
        if (!strchr(up.host, ':')) {
            if (!g_llir_curl.slist_append || !g_llir_curl.slist_free_all) goto setup_failed;
            char rspec[512];
            int is_ipv6 = strchr(pin_ip, ':') != NULL;
            int n = is_ipv6
                ? snprintf(rspec, sizeof(rspec), "%s:%d:[%s]", up.host, up.port, pin_ip)
                : snprintf(rspec, sizeof(rspec), "%s:%d:%s", up.host, up.port, pin_ip);
            if (n < 0 || (size_t)n >= sizeof(rspec)) goto setup_failed;
            resolve_list = g_llir_curl.slist_append(NULL, rspec);
            if (!resolve_list || g_llir_curl.easy_setopt(c, 10203 /*CURLOPT_RESOLVE*/, resolve_list) != 0) {
                goto setup_failed;
            }
        }
        setup_error = "HTTP proxy bypass setup failed";
        if (g_llir_curl.easy_setopt(c, 10177 /*CURLOPT_NOPROXY*/, "*") != 0) goto setup_failed;
    }
    setup_error = "http request setup failed";
    if (list && g_llir_curl.easy_setopt(c, 10023 /*HTTPHEADER*/, list) != 0) goto setup_failed;
    LlirSB sb;
    if (g_llir_curl.easy_setopt(c, 10002 /*URL*/, url) != 0 ||
        g_llir_curl.easy_setopt(c, 10036 /*CUSTOMREQUEST*/, method) != 0 ||
        g_llir_curl.easy_setopt(c, 13 /*TIMEOUT*/, 30L) != 0 ||
        g_llir_curl.easy_setopt(c, 52 /*FOLLOWLOCATION*/, block_priv ? 0L : 1L) != 0 ||
        g_llir_curl.easy_setopt(c, 68 /*MAXREDIRS*/, block_priv ? 0L : 10L) != 0 ||
        g_llir_curl.easy_setopt(c, 181 /*CURLOPT_PROTOCOLS*/, 3L /*HTTP|HTTPS*/) != 0 ||
        g_llir_curl.easy_setopt(c, 182 /*CURLOPT_REDIR_PROTOCOLS*/, 3L /*HTTP|HTTPS*/) != 0 ||
        g_llir_curl.easy_setopt(c, 99 /*NOSIGNAL*/, 1L) != 0 ||
        g_llir_curl.easy_setopt(c, 20011 /*WRITEFUNCTION*/, llir_curl_write_cb) != 0 ||
        g_llir_curl.easy_setopt(c, 10001 /*WRITEDATA*/, &sb) != 0) {
        goto setup_failed;
    }
    if (body && body[0] != '\0') {
        size_t blen = strlen(body);
        if (blen > (size_t)LONG_MAX ||
            g_llir_curl.easy_setopt(c, 10015 /*POSTFIELDS*/, body) != 0 ||
            g_llir_curl.easy_setopt(c, 60 /*POSTFIELDSIZE*/, (long)blen) != 0) {
            goto setup_failed;
        }
    }

    llir_sb_init(&sb);
    if (!sb.data) goto setup_failed;
    int rc = g_llir_curl.easy_perform(c);
    long status = 0;
    if (rc == 0) {
        g_llir_curl.easy_getinfo(c, 0x200002 /*CURLINFO_RESPONSE_CODE*/, &status);
        g_llir_tls_http_status = (int)status;
    } else {
        llir_set_err("http request failed");
    }
    if (list && g_llir_curl.slist_free_all) g_llir_curl.slist_free_all(list);
    if (resolve_list && g_llir_curl.slist_free_all) g_llir_curl.slist_free_all(resolve_list);
    return llir_sb_finish_scratch(&sb);

setup_failed:
    g_llir_curl.easy_reset(c);
    if (list) g_llir_curl.slist_free_all(list);
    if (resolve_list) g_llir_curl.slist_free_all(resolve_list);
    llir_set_err(setup_error);
    return "";
}
#else
LLIR_FN void llir_http_thread_cleanup(void) {}

typedef void* LLIR_HINTERNET;
typedef LLIR_HINTERNET (WINAPI *llir_wh_open_fn)(LPCWSTR, DWORD, LPCWSTR, LPCWSTR, DWORD);
typedef LLIR_HINTERNET (WINAPI *llir_wh_connect_fn)(LLIR_HINTERNET, LPCWSTR, unsigned short, DWORD);
typedef LLIR_HINTERNET (WINAPI *llir_wh_openreq_fn)(LLIR_HINTERNET, LPCWSTR, LPCWSTR, LPCWSTR, LPCWSTR, LPCWSTR*, DWORD);
typedef BOOL (WINAPI *llir_wh_addhdr_fn)(LLIR_HINTERNET, LPCWSTR, DWORD, DWORD);
typedef BOOL (WINAPI *llir_wh_send_fn)(LLIR_HINTERNET, LPCWSTR, DWORD, LPVOID, DWORD, DWORD, DWORD_PTR);
typedef BOOL (WINAPI *llir_wh_recv_fn)(LLIR_HINTERNET, LPVOID);
typedef BOOL (WINAPI *llir_wh_qhdr_fn)(LLIR_HINTERNET, DWORD, LPCWSTR, LPVOID, LPDWORD, LPDWORD);
typedef BOOL (WINAPI *llir_wh_qavail_fn)(LLIR_HINTERNET, LPDWORD);
typedef BOOL (WINAPI *llir_wh_read_fn)(LLIR_HINTERNET, LPVOID, DWORD, LPDWORD);
typedef BOOL (WINAPI *llir_wh_close_fn)(LLIR_HINTERNET);
typedef BOOL (WINAPI *llir_wh_timeout_fn)(LLIR_HINTERNET, int, int, int, int);
typedef BOOL (WINAPI *llir_wh_setopt_fn)(LLIR_HINTERNET, DWORD, LPVOID, DWORD);

#ifndef LLIR_HTTP_TOTAL_TIMEOUT_MS
#define LLIR_HTTP_TOTAL_TIMEOUT_MS 30000ULL
#endif
#define LLIR_HTTP_PHASE_TIMEOUT_MS 5000ULL

typedef struct LlirWinHttpApi {
    int loaded;
    int ok;
    llir_wh_open_fn open;
    llir_wh_connect_fn connect;
    llir_wh_openreq_fn open_req;
    llir_wh_addhdr_fn add_hdr;
    llir_wh_send_fn send_req;
    llir_wh_recv_fn recv_resp;
    llir_wh_qhdr_fn query_hdrs;
    llir_wh_qavail_fn query_avail;
    llir_wh_read_fn read_data;
    llir_wh_close_fn close_h;
    llir_wh_timeout_fn set_to;
    llir_wh_setopt_fn set_opt;
} LlirWinHttpApi;

LLIR_GLOBAL LlirWinHttpApi g_llir_wh = {0};

static void llir_winhttp_init(void) {
    g_llir_wh.loaded = 1;
    HMODULE lib = LoadLibraryExA("winhttp.dll", NULL, LOAD_LIBRARY_SEARCH_SYSTEM32);
    if (!lib) return;
    llir_s3_load_sym(lib, "WinHttpOpen", &g_llir_wh.open, sizeof(void*));
    llir_s3_load_sym(lib, "WinHttpConnect", &g_llir_wh.connect, sizeof(void*));
    llir_s3_load_sym(lib, "WinHttpOpenRequest", &g_llir_wh.open_req, sizeof(void*));
    llir_s3_load_sym(lib, "WinHttpAddRequestHeaders", &g_llir_wh.add_hdr, sizeof(void*));
    llir_s3_load_sym(lib, "WinHttpSendRequest", &g_llir_wh.send_req, sizeof(void*));
    llir_s3_load_sym(lib, "WinHttpReceiveResponse", &g_llir_wh.recv_resp, sizeof(void*));
    llir_s3_load_sym(lib, "WinHttpQueryHeaders", &g_llir_wh.query_hdrs, sizeof(void*));
    llir_s3_load_sym(lib, "WinHttpQueryDataAvailable", &g_llir_wh.query_avail, sizeof(void*));
    llir_s3_load_sym(lib, "WinHttpReadData", &g_llir_wh.read_data, sizeof(void*));
    llir_s3_load_sym(lib, "WinHttpCloseHandle", &g_llir_wh.close_h, sizeof(void*));
    llir_s3_load_sym(lib, "WinHttpSetTimeouts", &g_llir_wh.set_to, sizeof(void*));
    llir_s3_load_sym(lib, "WinHttpSetOption", &g_llir_wh.set_opt, sizeof(void*));
    g_llir_wh.ok = (g_llir_wh.open && g_llir_wh.connect && g_llir_wh.open_req &&
                    g_llir_wh.send_req && g_llir_wh.recv_resp && g_llir_wh.query_hdrs &&
                    g_llir_wh.query_avail && g_llir_wh.read_data && g_llir_wh.close_h &&
                    g_llir_wh.set_to) ? 1 : 0;
}

LLIR_ONCE_DEFINE(g_llir_wh_once, llir_winhttp_init)

LLIR_FN int llir_winhttp_ensure(void) {
    if (!g_llir_wh_once_run()) return 0;
    return g_llir_wh.ok;
}

LLIR_FN int llir_winhttp_set_remaining_timeout(LLIR_HINTERNET h, uint64_t deadline_ms) {
    uint64_t now = llir_monotonic_ms();
    if (now >= deadline_ms) {
        llir_set_err("http request timed out");
        return 0;
    }
    uint64_t remaining = deadline_ms - now;
    if (remaining > LLIR_HTTP_PHASE_TIMEOUT_MS) remaining = LLIR_HTTP_PHASE_TIMEOUT_MS;
    int timeout_ms = (int)remaining;
    if (timeout_ms < 1) timeout_ms = 1;
    if (!h || !g_llir_wh.set_to(h, timeout_ms, timeout_ms, timeout_ms, timeout_ms)) {
        llir_set_err("http timeout setup failed");
        return 0;
    }
    return 1;
}

LLIR_FN void llir_winhttp_set_request_error(uint64_t deadline_ms) {
    DWORD winhttp_error = GetLastError();
    if (winhttp_error == 12002u /* ERROR_WINHTTP_TIMEOUT */ || llir_monotonic_ms() >= deadline_ms) {
        llir_set_err("http request timed out");
    } else {
        llir_set_err("http request failed");
    }
}

LLIR_FN const char* llir_http_inproc(
    const char* method, const char* url, const char* body,
    const char** hdrs, int nhdrs, int block_priv, int* handled
) {
    *handled = 0;
    /* WinHTTP has no per-request address pin.  In private-net blocking mode,
       use the curl path below, which connects to the address we validated. */
    if (block_priv) return "";
    LlirUrlParts up;
    if (!llir_parse_url(url, &up) || !llir_winhttp_ensure()) return "";
    *handled = 1;
    uint64_t deadline_ms = llir_monotonic_ms() + LLIR_HTTP_TOTAL_TIMEOUT_MS;

    WCHAR whost[256], wpath[1024], wmeth[32];
    if (MultiByteToWideChar(CP_UTF8, 0, up.host, -1, whost, 256) <= 0 ||
        MultiByteToWideChar(CP_UTF8, 0, up.path, -1, wpath, 1024) <= 0 ||
        MultiByteToWideChar(CP_UTF8, 0, method, -1, wmeth, 32) <= 0) {
        llir_set_err("http url/method encoding error");
        return "";
    }
    LLIR_HINTERNET sess = g_llir_wh.open(L"llir/0.2", 0, NULL, NULL, 0);
    if (!sess) { llir_set_err("WinHttpOpen failed"); return ""; }
    if (!llir_winhttp_set_remaining_timeout(sess, deadline_ms)) {
        g_llir_wh.close_h(sess);
        return "";
    }
    LLIR_HINTERNET conn = g_llir_wh.connect(sess, whost, (unsigned short)up.port, 0);
    if (!conn) {
        llir_winhttp_set_request_error(deadline_ms);
        g_llir_wh.close_h(sess);
        return "";
    }
    LLIR_HINTERNET req = g_llir_wh.open_req(
        conn, wmeth, wpath, NULL, NULL, NULL, up.is_tls ? 0x00800000u : 0u
    );
    if (!req) {
        g_llir_wh.close_h(conn);
        g_llir_wh.close_h(sess);
        llir_set_err("WinHttpOpenRequest failed");
        return "";
    }
    if (llir_private_net_blocked() && g_llir_wh.set_opt) {
        DWORD never_redir = 0u; /* WINHTTP_OPTION_REDIRECT_POLICY_NEVER */
        g_llir_wh.set_opt(req, 88u /* WINHTTP_OPTION_REDIRECT_POLICY */, &never_redir, sizeof(never_redir));
    }
    if (g_llir_wh.add_hdr) {
        for (int i = 0; i < nhdrs; i++) {
            WCHAR wh[512];
            if (MultiByteToWideChar(CP_UTF8, 0, hdrs[i], -1, wh, 512) > 0) {
                g_llir_wh.add_hdr(req, wh, (DWORD)-1L, 0x20000000u);
            }
        }
    }
    DWORD blen = (body && body[0] != '\0') ? (DWORD)strlen(body) : 0;
    BOOL ok = llir_winhttp_set_remaining_timeout(req, deadline_ms);
    if (ok) {
        ok = g_llir_wh.send_req(req, NULL, 0, (LPVOID)(blen ? body : NULL), blen, blen, 0);
        if (!ok) llir_winhttp_set_request_error(deadline_ms);
        else if (llir_monotonic_ms() >= deadline_ms) {
            llir_set_err("http request timed out");
            ok = FALSE;
        }
    }
    if (ok) {
        if (!llir_winhttp_set_remaining_timeout(req, deadline_ms)) ok = FALSE;
        else {
            ok = g_llir_wh.recv_resp(req, NULL);
            if (!ok) llir_winhttp_set_request_error(deadline_ms);
            else if (llir_monotonic_ms() >= deadline_ms) {
                llir_set_err("http request timed out");
                ok = FALSE;
            }
        }
    }
    LlirSB sb;
    llir_sb_init(&sb);
    const size_t max_body = llir_http_max_body();
    if (ok) {
        DWORD st = 0, st_sz = sizeof(st);
        if (g_llir_wh.query_hdrs(req, 0x20000013u, NULL, &st, &st_sz, NULL)) {
            g_llir_tls_http_status = (int)st;
        }
        DWORD avail = 0;
        while (sb.len < max_body) {
            if (!llir_winhttp_set_remaining_timeout(req, deadline_ms)) {
                ok = FALSE;
                break;
            }
            if (!g_llir_wh.query_avail(req, &avail)) {
                llir_winhttp_set_request_error(deadline_ms);
                ok = FALSE;
                break;
            }
            if (llir_monotonic_ms() >= deadline_ms) {
                llir_set_err("http request timed out");
                ok = FALSE;
                break;
            }
            if (avail == 0) break;
            if (avail > 65536u) avail = 65536u;
            if ((size_t)avail > max_body - sb.len) avail = (DWORD)(max_body - sb.len);
            char chunk[65536];
            DWORD read_n = 0;
            if (!llir_winhttp_set_remaining_timeout(req, deadline_ms)) {
                ok = FALSE;
                break;
            }
            if (!g_llir_wh.read_data(req, chunk, avail, &read_n)) {
                llir_winhttp_set_request_error(deadline_ms);
                ok = FALSE;
                break;
            }
            if (llir_monotonic_ms() >= deadline_ms) {
                llir_set_err("http request timed out");
                ok = FALSE;
                break;
            }
            if (read_n == 0) break;
            llir_sb_append_n(&sb, chunk, read_n);
        }
    }
    g_llir_wh.close_h(req);
    g_llir_wh.close_h(conn);
    g_llir_wh.close_h(sess);
    return llir_sb_finish_scratch(&sb);
}
#endif

LLIR_FN const char* llir_http_exec_ex(
    const char* method, const char* url, const char* body,
    const LlirMap* hmap, const LlirDynMap* dhmap, const char* raw_hdr
) {
    g_llir_tls_http_status = 0;
    if (!method || !url || !llir_hdr_is_safe(method) || !llir_hdr_is_safe(url)) return "";
    if (llir_ascii_strncasecmp(url, "http://", 7) != 0 &&
        llir_ascii_strncasecmp(url, "https://", 8) != 0) {
        llir_set_err("unsupported url scheme");
        return "";
    }
    int block_priv = llir_private_net_blocked();
    int needs_resolve_pin = 0;
    char pin_ip[128] = {0};
    char resolve_arg[512] = {0};
    if (block_priv) {
        LlirUrlParts up;
        llir_net_init();
        if (!llir_parse_url(url, &up) || !llir_resolve_validate_host(up.host, up.port, 1, pin_ip, sizeof(pin_ip))) {
            llir_set_err("private network target blocked");
            return "";
        }
        /* IPv6 literals need no DNS override; their URL host is the address. */
        needs_resolve_pin = strchr(up.host, ':') == NULL;
        if (needs_resolve_pin && pin_ip[0] != '\0') {
            int is_ipv6 = strchr(pin_ip, ':') != NULL;
            int written = is_ipv6
                ? snprintf(resolve_arg, sizeof(resolve_arg), "%s:%d:[%s]", up.host, up.port, pin_ip)
                : snprintf(resolve_arg, sizeof(resolve_arg), "%s:%d:%s", up.host, up.port, pin_ip);
            if (written < 0 || (size_t)written >= sizeof(resolve_arg)) {
                llir_set_err("private network target pin failed");
                return "";
            }
        }
    }

    const char* hdrs[64];
    int nhdrs = 0;
    int has_ct = 0;
    if (hmap && hmap->buckets) {
        for (size_t i = 0; i < hmap->cap && nhdrs < 60; i++) {
            LlirMapEntry* e = hmap->buckets[i];
            while (e && nhdrs < 60) {
                if (llir_hdr_is_safe(e->key) && llir_hdr_is_safe(e->val)) {
                    if (llir_ascii_strncasecmp(e->key, "content-type", 12) == 0 && strlen(e->key) == 12) {
                        has_ct = 1;
                    }
                    hdrs[nhdrs++] = llir_str_concat(e->key, llir_str_concat(": ", e->val));
                }
                e = e->next;
            }
        }
    }
    if (dhmap && dhmap->buckets) {
        for (size_t i = 0; i < dhmap->cap && nhdrs < 60; i++) {
            LlirDynMapEntry* e = dhmap->buckets[i];
            while (e && nhdrs < 60) {
                const char* val_s = llir_val_to_str(e->val);
                if (llir_hdr_is_safe(e->key) && llir_hdr_is_safe(val_s)) {
                    if (llir_ascii_strncasecmp(e->key, "content-type", 12) == 0 && strlen(e->key) == 12) {
                        has_ct = 1;
                    }
                    hdrs[nhdrs++] = llir_str_concat(e->key, llir_str_concat(": ", val_s));
                }
                e = e->next;
            }
        }
    }
    if (raw_hdr && raw_hdr[0] != '\0' && llir_hdr_is_safe(raw_hdr) && nhdrs < 60) {
        if (llir_ascii_strncasecmp(raw_hdr, "content-type:", 13) == 0) has_ct = 1;
        hdrs[nhdrs++] = raw_hdr;
    }
    if (body && body[0] != '\0' && !has_ct && nhdrs < 62) {
        hdrs[nhdrs++] = "Content-Type: application/json";
    }

    int handled = 0;
    const char* inproc = llir_http_inproc(method, url, body, hdrs, nhdrs, block_priv, &handled);
    if (handled) return inproc;

    const char* tool =
#ifdef _WIN32
        "curl.exe";
#else
        "curl";
#endif
#ifdef _WIN32
    char trusted_curl[MAX_PATH + 16];
    if (block_priv) {
        char system_dir[MAX_PATH];
        UINT system_dir_len = GetSystemDirectoryA(system_dir, MAX_PATH);
        if (system_dir_len == 0 || system_dir_len >= MAX_PATH) {
            llir_set_err("guarded HTTP requires trusted System32 curl.exe");
            return "";
        }
        int path_len = snprintf(trusted_curl, sizeof(trusted_curl), "%s\\curl.exe", system_dir);
        if (path_len < 0 || (size_t)path_len >= sizeof(trusted_curl)) {
            llir_set_err("guarded HTTP curl path is too long");
            return "";
        }
        DWORD attrs = GetFileAttributesA(trusted_curl);
        if (attrs == INVALID_FILE_ATTRIBUTES || (attrs & FILE_ATTRIBUTE_DIRECTORY) != 0 ||
            (attrs & FILE_ATTRIBUTE_REPARSE_POINT) != 0) {
            llir_set_err("guarded HTTP requires trusted System32 curl.exe");
            return "";
        }
        tool = trusted_curl;
    }
#endif
    const char* argv[140];
    int argc = 0;
    argv[argc++] = tool;
    if (block_priv) argv[argc++] = "--disable"; /* Ignore curlrc before any other option. */
    if (block_priv) {
        argv[argc++] = "--noproxy";
        argv[argc++] = "*";
    }
    argv[argc++] = "-sS";
    argv[argc++] = "--proto";
    argv[argc++] = "=http,https";
    argv[argc++] = "--proto-redir";
    argv[argc++] = "=http,https";
    argv[argc++] = "--max-redirs";
    argv[argc++] = block_priv ? "0" : "10";
    if (block_priv && needs_resolve_pin && resolve_arg[0] != '\0') {
        argv[argc++] = "--resolve";
        argv[argc++] = resolve_arg;
    } else if (block_priv && needs_resolve_pin) {
        llir_set_err("private network target pin failed");
        return "";
    }
    argv[argc++] = "--max-time";
    argv[argc++] = "30";
    argv[argc++] = "-X";
    argv[argc++] = method;
    for (int i = 0; i < nhdrs && argc + 2 < 130; i++) {
        argv[argc++] = "-H";
        argv[argc++] = hdrs[i];
    }
    if (body && body[0] != '\0') {
        /* Do not let curl interpret a body beginning with '@' as a file path. */
        argv[argc++] = "--data-raw";
        argv[argc++] = body;
    }
    argv[argc++] = "-w";
    argv[argc++] = "\n__LLIR_HTTP_ST__:%{http_code}";
    argv[argc++] = url;
    argv[argc] = NULL;

    int exit_code = 0;
    const char* raw_out = llir_exec_argv_status(argv, &exit_code);
    if (!raw_out) return "";
    if (block_priv && exit_code == -1) {
        llir_set_err("guarded HTTP could not start trusted System32 curl.exe");
        return "";
    }
    const char* marker = "\n__LLIR_HTTP_ST__:";
    const char* pos = strstr(raw_out, marker);
    if (pos) {
        const char* next = pos;
        while ((next = strstr(next + 1, marker)) != NULL) {
            pos = next;
        }
        g_llir_tls_http_status = llir_str_to_int(pos + strlen(marker));
        return llir_scratch_strndup(raw_out, (size_t)(pos - raw_out));
    }
    if (exit_code != 0) llir_set_err("http request failed");
    return raw_out;
}

LLIR_FN const char* llir_http_exec(const char* method, const char* url, const char* body) {
    return llir_http_exec_ex(method, url, body, NULL, NULL, NULL);
}

/* Parameterized SQLite Engine (in-process libsqlite3 via dlopen on Linux, safe fallback on Win32) */

#define LLIR_SQL_BIND_TEXT 0
#define LLIR_SQL_BIND_INT  1
#define LLIR_SQL_BIND_FLT  2

#ifndef LLIR_RT_EXPORT
typedef struct LlirSqlBind {
    int kind;
    int64_t i;
    double f;
    const char* s;
} LlirSqlBind;
#endif

LLIR_FN LlirSqlBind llir_sql_bind_str(const char* s) {
    LlirSqlBind b;
    b.kind = LLIR_SQL_BIND_TEXT;
    b.i = 0;
    b.f = 0.0;
    b.s = s ? s : "";
    return b;
}

LLIR_FN LlirSqlBind llir_sql_bind_int(int64_t i) {
    LlirSqlBind b;
    b.kind = LLIR_SQL_BIND_INT;
    b.i = i;
    b.f = 0.0;
    b.s = NULL;
    return b;
}

LLIR_FN LlirSqlBind llir_sql_bind_flt(double f) {
    LlirSqlBind b;
    b.kind = LLIR_SQL_BIND_FLT;
    b.i = 0;
    b.f = f;
    b.s = NULL;
    return b;
}

LLIR_FN LlirSqlBind llir_sql_bind_val(LlirVal v) {
    if (v.tag == LLIR_VAL_INT) return llir_sql_bind_int(v.i);
    if (v.tag == LLIR_VAL_FLT) return llir_sql_bind_flt(v.f);
    return llir_sql_bind_str(llir_val_to_str(v));
}

LLIR_FN const char* llir_sql_format_cli_query(const char* sql, int nparams, const LlirSqlBind* params) {
    if (!sql) return "";
    if (nparams <= 0 || !params) return sql;
    LlirSB sb;
    llir_sb_init(&sb);
    int pi = 0;
    int in_sq = 0;
    int in_line_cmt = 0;
    int in_blk_cmt = 0;
    for (const char* p = sql; *p; p++) {
        if (in_line_cmt) {
            llir_sb_append_n(&sb, p, 1);
            if (*p == '\n') in_line_cmt = 0;
        } else if (in_blk_cmt) {
            if (*p == '*' && p[1] == '/') {
                llir_sb_append_n(&sb, "*/", 2);
                in_blk_cmt = 0;
                p++;
            } else {
                llir_sb_append_n(&sb, p, 1);
            }
        } else if (in_sq) {
            if (*p == '\'') {
                if (p[1] == '\'') {
                    llir_sb_append_n(&sb, "''", 2);
                    p++;
                } else {
                    in_sq = 0;
                    llir_sb_append_n(&sb, p, 1);
                }
            } else {
                llir_sb_append_n(&sb, p, 1);
            }
        } else if (*p == '-' && p[1] == '-') {
            in_line_cmt = 1;
            llir_sb_append_n(&sb, "--", 2);
            p++;
        } else if (*p == '/' && p[1] == '*') {
            in_blk_cmt = 1;
            llir_sb_append_n(&sb, "/*", 2);
            p++;
        } else if (*p == '\'') {
            in_sq = 1;
            llir_sb_append_n(&sb, p, 1);
        } else if (*p == '?' && pi < nparams) {
            const LlirSqlBind* b = &params[pi++];
            char nbuf[64];
            if (b->kind == LLIR_SQL_BIND_INT) {
                snprintf(nbuf, sizeof(nbuf), "%lld", (long long)b->i);
                llir_sb_append(&sb, nbuf);
            } else if (b->kind == LLIR_SQL_BIND_FLT) {
                if (!isfinite(b->f)) {
                    llir_sb_append(&sb, "NULL");
                } else {
                    snprintf(nbuf, sizeof(nbuf), "%.15g", b->f);
                    llir_sb_append(&sb, nbuf);
                }
            } else {
                llir_sb_append_n(&sb, "'", 1);
                const char* s = b->s ? b->s : "";
                for (const char* sp = s; *sp; sp++) {
                    if (*sp == '\'') llir_sb_append_n(&sb, "''", 2);
                    else llir_sb_append_n(&sb, sp, 1);
                }
                llir_sb_append_n(&sb, "'", 1);
            }
        } else {
            llir_sb_append_n(&sb, p, 1);
        }
    }
    return llir_sb_finish_scratch(&sb);
}

LLIR_FN int llir_file_exists(const char* path) {
    return llir_fs_exists_safe(path);
}

LLIR_FN int llir_mkdir(const char* path) {
    return llir_fs_mkdir_safe(path);
}

static void llir_dir_list_emit(void* ctx, const char* name) {
    llir_dynvec_push((LlirDynVec*)ctx, llir_val_str(name));
}

LLIR_FN LlirDynVec* llir_dir_list(const char* path) {
    LlirDynVec* dv = llir_dynvec_new();
    if (dv) {
        llir_fs_dir_list_safe(path, llir_dir_list_emit, dv);
    }
    return dv;
}

typedef struct sqlite3 sqlite3;
typedef struct sqlite3_stmt sqlite3_stmt;

typedef int (*llir_s3_open_fn)(const char*, sqlite3**);
typedef int (*llir_s3_open_v2_fn)(const char*, sqlite3**, int, const char*);
typedef int (*llir_s3_authorizer_cb)(void*, int, const char*, const char*, const char*, const char*);
typedef int (*llir_s3_authorizer_fn)(sqlite3*, llir_s3_authorizer_cb, void*);
typedef int (*llir_s3_close_fn)(sqlite3*);
typedef int (*llir_s3_busy_fn)(sqlite3*, int);
typedef int (*llir_s3_prep_fn)(sqlite3*, const char*, int, sqlite3_stmt**, const char**);
typedef int (*llir_s3_btext_fn)(sqlite3_stmt*, int, const char*, int, void(*)(void*));
typedef int (*llir_s3_bint64_fn)(sqlite3_stmt*, int, int64_t);
typedef int (*llir_s3_bdbl_fn)(sqlite3_stmt*, int, double);
typedef int (*llir_s3_step_fn)(sqlite3_stmt*);
typedef int (*llir_s3_reset_fn)(sqlite3_stmt*);
typedef int (*llir_s3_clr_bind_fn)(sqlite3_stmt*);
typedef int (*llir_s3_fin_fn)(sqlite3_stmt*);
typedef int (*llir_s3_colcnt_fn)(sqlite3_stmt*);
typedef const char* (*llir_s3_colname_fn)(sqlite3_stmt*, int);
typedef int (*llir_s3_coltype_fn)(sqlite3_stmt*, int);
typedef int64_t (*llir_s3_colint_fn)(sqlite3_stmt*, int);
typedef double (*llir_s3_coldbl_fn)(sqlite3_stmt*, int);
typedef const unsigned char* (*llir_s3_coltxt_fn)(sqlite3_stmt*, int);
typedef int (*llir_s3_colbytes_fn)(sqlite3_stmt*, int);
typedef int (*llir_s3_changes_fn)(sqlite3*);
typedef int64_t (*llir_s3_lastid_fn)(sqlite3*);
typedef const char* (*llir_s3_errmsg_fn)(sqlite3*);

typedef struct LlirSqliteApi {
    int loaded;
    int ok;
    llir_s3_open_fn open;
    llir_s3_open_v2_fn open_v2;
    llir_s3_authorizer_fn set_authorizer;
    llir_s3_close_fn close;
    llir_s3_busy_fn busy_timeout;
    llir_s3_prep_fn prepare_v2;
    llir_s3_btext_fn bind_text;
    llir_s3_bint64_fn bind_int64;
    llir_s3_bdbl_fn bind_double;
    llir_s3_step_fn step;
    llir_s3_reset_fn reset;
    llir_s3_clr_bind_fn clear_bindings;
    llir_s3_fin_fn finalize;
    llir_s3_colcnt_fn column_count;
    llir_s3_colname_fn column_name;
    llir_s3_coltype_fn column_type;
    llir_s3_colint_fn column_int64;
    llir_s3_coldbl_fn column_double;
    llir_s3_coltxt_fn column_text;
    llir_s3_colbytes_fn column_bytes;
    llir_s3_changes_fn changes;
    llir_s3_lastid_fn last_insert_rowid;
    llir_s3_errmsg_fn errmsg;
} LlirSqliteApi;

LLIR_GLOBAL LlirSqliteApi g_llir_s3 = {0};

static void llir_s3_init(void) {
    g_llir_s3.loaded = 1;
#ifdef _WIN32
    llir_s3_lib_t lib = LoadLibraryExA("winsqlite3.dll", NULL, LOAD_LIBRARY_SEARCH_SYSTEM32);
    if (!lib) lib = LoadLibraryA("sqlite3.dll");
#else
    llir_s3_lib_t lib = dlopen("libsqlite3.so.0", RTLD_LAZY);
    if (!lib) lib = dlopen("libsqlite3.so", RTLD_LAZY);
#endif
    if (!lib) {
        g_llir_s3.ok = 0;
        return;
    }
    llir_s3_load_sym(lib, "sqlite3_open", &g_llir_s3.open, sizeof(void*));
    llir_s3_load_sym(lib, "sqlite3_open_v2", &g_llir_s3.open_v2, sizeof(void*));
    llir_s3_load_sym(lib, "sqlite3_set_authorizer", &g_llir_s3.set_authorizer, sizeof(void*));
    llir_s3_load_sym(lib, "sqlite3_close", &g_llir_s3.close, sizeof(void*));
    llir_s3_load_sym(lib, "sqlite3_busy_timeout", &g_llir_s3.busy_timeout, sizeof(void*));
    llir_s3_load_sym(lib, "sqlite3_prepare_v2", &g_llir_s3.prepare_v2, sizeof(void*));
    llir_s3_load_sym(lib, "sqlite3_bind_text", &g_llir_s3.bind_text, sizeof(void*));
    llir_s3_load_sym(lib, "sqlite3_bind_int64", &g_llir_s3.bind_int64, sizeof(void*));
    llir_s3_load_sym(lib, "sqlite3_bind_double", &g_llir_s3.bind_double, sizeof(void*));
    llir_s3_load_sym(lib, "sqlite3_step", &g_llir_s3.step, sizeof(void*));
    llir_s3_load_sym(lib, "sqlite3_reset", &g_llir_s3.reset, sizeof(void*));
    llir_s3_load_sym(lib, "sqlite3_clear_bindings", &g_llir_s3.clear_bindings, sizeof(void*));
    llir_s3_load_sym(lib, "sqlite3_finalize", &g_llir_s3.finalize, sizeof(void*));
    llir_s3_load_sym(lib, "sqlite3_column_count", &g_llir_s3.column_count, sizeof(void*));
    llir_s3_load_sym(lib, "sqlite3_column_name", &g_llir_s3.column_name, sizeof(void*));
    llir_s3_load_sym(lib, "sqlite3_column_type", &g_llir_s3.column_type, sizeof(void*));
    llir_s3_load_sym(lib, "sqlite3_column_int64", &g_llir_s3.column_int64, sizeof(void*));
    llir_s3_load_sym(lib, "sqlite3_column_double", &g_llir_s3.column_double, sizeof(void*));
    llir_s3_load_sym(lib, "sqlite3_column_text", &g_llir_s3.column_text, sizeof(void*));
    llir_s3_load_sym(lib, "sqlite3_column_bytes", &g_llir_s3.column_bytes, sizeof(void*));
    llir_s3_load_sym(lib, "sqlite3_changes", &g_llir_s3.changes, sizeof(void*));
    llir_s3_load_sym(lib, "sqlite3_last_insert_rowid", &g_llir_s3.last_insert_rowid, sizeof(void*));
    llir_s3_load_sym(lib, "sqlite3_errmsg", &g_llir_s3.errmsg, sizeof(void*));
    g_llir_s3.ok = (g_llir_s3.open && g_llir_s3.close && g_llir_s3.prepare_v2 &&
                    g_llir_s3.step && g_llir_s3.finalize && g_llir_s3.column_count &&
                    g_llir_s3.column_name && g_llir_s3.column_type &&
                    g_llir_s3.column_int64 && g_llir_s3.column_double &&
                    g_llir_s3.column_text) ? 1 : 0;
}

LLIR_ONCE_DEFINE(g_llir_s3_once, llir_s3_init)

LLIR_FN int llir_s3_ensure(void) {
    if (!g_llir_s3_once_run()) return 0;
    return g_llir_s3.ok;
}

#define LLIR_SQL_STMT_CACHE_CAP 16

typedef struct LlirSqlCachedStmt {
    char* query;
    size_t query_len;
    sqlite3_stmt* stmt;
    uint64_t last_used;
} LlirSqlCachedStmt;

static _Thread_local sqlite3* llir_sql_worker_read_db;
static _Thread_local char* llir_sql_worker_read_path;
static _Thread_local LlirSqlCachedStmt llir_sql_worker_stmts[LLIR_SQL_STMT_CACHE_CAP];
static _Thread_local uint64_t llir_sql_worker_stmt_clock;

static void llir_sql_clear_worker_stmts(void) {
    for (int i = 0; i < LLIR_SQL_STMT_CACHE_CAP; i++) {
        if (llir_sql_worker_stmts[i].stmt) {
            g_llir_s3.finalize(llir_sql_worker_stmts[i].stmt);
            llir_sql_worker_stmts[i].stmt = NULL;
        }
        free(llir_sql_worker_stmts[i].query);
        llir_sql_worker_stmts[i].query = NULL;
        llir_sql_worker_stmts[i].query_len = 0;
        llir_sql_worker_stmts[i].last_used = 0;
    }
}

static void llir_sql_close_worker_read_db(void) {
    llir_sql_clear_worker_stmts();
    if (llir_sql_worker_read_db) g_llir_s3.close(llir_sql_worker_read_db);
    free(llir_sql_worker_read_path);
    llir_sql_worker_read_db = NULL;
    llir_sql_worker_read_path = NULL;
}

static int llir_sql_stmt_cache_enabled(void) {
    if (!g_llir_s3.reset || !g_llir_s3.clear_bindings) return 0;
    const char* env = getenv("LLIR_SQL_STMT_CACHE");
    if (env && strcmp(env, "0") == 0) return 0;
    return 1;
}

static int llir_sql_worker_read_authorize(void* ctx, int action, const char* arg1,
    const char* arg2, const char* database, const char* origin) {
    (void)ctx;
    (void)arg1;
    (void)arg2;
    (void)origin;
    enum { SQLITE_DENY = 1, SQLITE_READ = 20, SQLITE_SELECT = 21 };
    if (action == SQLITE_SELECT) return 0;
    if (action == SQLITE_READ && database && strcmp(database, "main") == 0) return 0;
    return SQLITE_DENY;
}

/* Opt in for a stable absolute filesystem path. SQL that needs anything
 * beyond reading main goes through the original fresh-connection path. */
static sqlite3* llir_sql_prepare_worker_read_ex(
    const char* path, const char* query, sqlite3_stmt** stmt, int* out_from_cache, int* out_cacheable
) {
    if (out_from_cache) *out_from_cache = 0;
    if (out_cacheable) *out_cacheable = 0;
    if (!g_llir_tls_ev_req || !g_llir_s3.open_v2 || !g_llir_s3.set_authorizer) return NULL;
    const char* setting = getenv("LLIR_SQL_REUSE_READ_DB");
    if (!setting || strcmp(setting, path) != 0) return NULL;
#ifdef _WIN32
    if (!isalpha((unsigned char)path[0]) || path[1] != ':' ||
        (path[2] != '/' && path[2] != 92)) return NULL;
#else
    if (path[0] != '/') return NULL;
#endif
    if (llir_sql_worker_read_path && strcmp(llir_sql_worker_read_path, path) != 0) {
        llir_sql_close_worker_read_db();
    }
    if (!llir_sql_worker_read_db) {
        enum { SQLITE_OPEN_READONLY = 1 };
        if (g_llir_s3.open_v2(path, &llir_sql_worker_read_db, SQLITE_OPEN_READONLY, NULL) != 0 ||
            g_llir_s3.set_authorizer(llir_sql_worker_read_db, llir_sql_worker_read_authorize, NULL) != 0) {
            llir_sql_close_worker_read_db();
            return NULL;
        }
        size_t size = strlen(path) + 1;
        llir_sql_worker_read_path = (char*)malloc(size);
        if (!llir_sql_worker_read_path) {
            llir_sql_close_worker_read_db();
            return NULL;
        }
        memcpy(llir_sql_worker_read_path, path, size);
        if (g_llir_s3.busy_timeout) g_llir_s3.busy_timeout(llir_sql_worker_read_db, 3000);
    }
    int cache_enabled = out_from_cache && out_cacheable && llir_sql_stmt_cache_enabled();
    size_t qlen = strlen(query);
    if (cache_enabled) {
        for (int i = 0; i < LLIR_SQL_STMT_CACHE_CAP; i++) {
            LlirSqlCachedStmt* entry = &llir_sql_worker_stmts[i];
            if (entry->stmt && entry->query_len == qlen &&
                memcmp(entry->query, query, qlen) == 0) {
                entry->last_used = ++llir_sql_worker_stmt_clock;
                *stmt = entry->stmt;
                *out_from_cache = 1;
                *out_cacheable = 1;
                return llir_sql_worker_read_db;
            }
        }
    }
    const char* tail = NULL;
    if (g_llir_s3.prepare_v2(llir_sql_worker_read_db, query, -1, stmt, &tail) != 0 || !*stmt) {
        if (*stmt) g_llir_s3.finalize(*stmt);
        *stmt = NULL;
        return NULL;
    }
    if (cache_enabled) {
        if (tail) {
            while (*tail == ' ' || *tail == '\t' || *tail == '\n' || *tail == '\r') tail++;
            if (*tail != '\0') cache_enabled = 0;
        }
        *out_cacheable = cache_enabled;
    }
    return llir_sql_worker_read_db;
}

static void llir_sql_release_worker_read_stmt(
    const char* query, sqlite3_stmt* stmt, int from_cache, int keep
) {
    if (!stmt) return;
    if ((from_cache || keep) && g_llir_s3.reset && g_llir_s3.clear_bindings) {
        int r_rc = g_llir_s3.reset(stmt);
        int c_rc = g_llir_s3.clear_bindings(stmt);
        if (keep && r_rc == 0 && c_rc == 0) {
            if (from_cache) return;
            size_t qlen = strlen(query);
            int slot = -1;
            uint64_t oldest_tick = UINT64_MAX;
            int oldest_slot = 0;
            for (int i = 0; i < LLIR_SQL_STMT_CACHE_CAP; i++) {
                if (!llir_sql_worker_stmts[i].stmt) {
                    slot = i;
                    break;
                }
                if (llir_sql_worker_stmts[i].last_used < oldest_tick) {
                    oldest_tick = llir_sql_worker_stmts[i].last_used;
                    oldest_slot = i;
                }
            }
            if (slot < 0) {
                slot = oldest_slot;
                g_llir_s3.finalize(llir_sql_worker_stmts[slot].stmt);
                free(llir_sql_worker_stmts[slot].query);
                llir_sql_worker_stmts[slot].stmt = NULL;
                llir_sql_worker_stmts[slot].query = NULL;
                llir_sql_worker_stmts[slot].query_len = 0;
            }
            char* copy = (char*)malloc(qlen + 1);
            if (copy) {
                memcpy(copy, query, qlen + 1);
                llir_sql_worker_stmts[slot].query = copy;
                llir_sql_worker_stmts[slot].query_len = qlen;
                llir_sql_worker_stmts[slot].stmt = stmt;
                llir_sql_worker_stmts[slot].last_used = ++llir_sql_worker_stmt_clock;
                return;
            }
        }
        if (from_cache) {
            for (int i = 0; i < LLIR_SQL_STMT_CACHE_CAP; i++) {
                if (llir_sql_worker_stmts[i].stmt == stmt) {
                    free(llir_sql_worker_stmts[i].query);
                    llir_sql_worker_stmts[i].query = NULL;
                    llir_sql_worker_stmts[i].query_len = 0;
                    llir_sql_worker_stmts[i].stmt = NULL;
                    llir_sql_worker_stmts[i].last_used = 0;
                    break;
                }
            }
        }
    }
    g_llir_s3.finalize(stmt);
}

static int llir_s3_bind_params(sqlite3* db, sqlite3_stmt* stmt, int nparams, const LlirSqlBind* params) {
    if (nparams > 0 && !params) {
        llir_set_err("sqlite bind failed");
        return 0;
    }
    for (int i = 0; i < nparams; i++) {
        const LlirSqlBind* b = &params[i];
        int rc = -1;
        if (b->kind == LLIR_SQL_BIND_INT) {
            if (g_llir_s3.bind_int64) rc = g_llir_s3.bind_int64(stmt, i + 1, b->i);
        } else if (b->kind == LLIR_SQL_BIND_FLT) {
            if (g_llir_s3.bind_double) rc = g_llir_s3.bind_double(stmt, i + 1, b->f);
        } else {
            if (g_llir_s3.bind_text) {
                rc = g_llir_s3.bind_text(stmt, i + 1, b->s ? b->s : "", -1, (void(*)(void*))(intptr_t)-1);
            }
        }
        if (rc != 0) {
            llir_set_err(g_llir_s3.errmsg ? g_llir_s3.errmsg(db) : "sqlite bind failed");
            return 0;
        }
    }
    return 1;
}

LLIR_FN const char* llir_sql_exec_params(const char* db_path, const char* query, int nparams, const LlirSqlBind* params) {
    if (!db_path || !query) return "[]";
    if (llir_s3_ensure()) {
        sqlite3_stmt* stmt = NULL;
        int from_cache = 0;
        int cacheable = 0;
        sqlite3* db = llir_sql_prepare_worker_read_ex(db_path, query, &stmt, &from_cache, &cacheable);
        int reused = db != NULL;
        if (!reused) {
            if (g_llir_s3.open(db_path, &db) != 0) {
                llir_set_err(db && g_llir_s3.errmsg ? g_llir_s3.errmsg(db) : "sqlite open failed");
                if (db) g_llir_s3.close(db);
                return "[]";
            }
            if (g_llir_s3.busy_timeout) g_llir_s3.busy_timeout(db, 3000);
            if (g_llir_s3.prepare_v2(db, query, -1, &stmt, NULL) != 0 || !stmt) {
                llir_set_err(g_llir_s3.errmsg ? g_llir_s3.errmsg(db) : "sqlite prepare failed");
                g_llir_s3.close(db);
                return "[]";
            }
        }
        if (!llir_s3_bind_params(db, stmt, nparams, params)) {
            if (reused) {
                llir_sql_release_worker_read_stmt(query, stmt, from_cache, 0);
            } else {
                g_llir_s3.finalize(stmt);
                g_llir_s3.close(db);
            }
            return "[]";
        }
        LlirSB sb;
        llir_sb_init(&sb);
        llir_sb_append_n(&sb, "[", 1);
        int ncols = g_llir_s3.column_count(stmt);
        int first_row = 1;
        int rc;
        while ((rc = g_llir_s3.step(stmt)) == 100) { /* SQLITE_ROW == 100 */
            if (!first_row) llir_sb_append_n(&sb, ",", 1);
            first_row = 0;
            llir_sb_append_n(&sb, "{", 1);
            for (int c = 0; c < ncols; c++) {
                if (c > 0) llir_sb_append_n(&sb, ",", 1);
                const char* cname = g_llir_s3.column_name(stmt, c);
                llir_sb_append_json_str(&sb, cname ? cname : "");
                llir_sb_append_n(&sb, ":", 1);
                int ctype = g_llir_s3.column_type(stmt, c);
                char nbuf[64];
                if (ctype == 1) { /* SQLITE_INTEGER */
                    snprintf(nbuf, sizeof(nbuf), "%lld", (long long)g_llir_s3.column_int64(stmt, c));
                    llir_sb_append(&sb, nbuf);
                } else if (ctype == 2) { /* SQLITE_FLOAT */
                    double fv = g_llir_s3.column_double(stmt, c);
                    if (!isfinite(fv)) {
                        llir_sb_append(&sb, "null");
                    } else {
                        snprintf(nbuf, sizeof(nbuf), "%.15g", fv);
                        llir_sb_append(&sb, nbuf);
                    }
                } else if (ctype == 5) { /* SQLITE_NULL */
                    llir_sb_append(&sb, "null");
                } else {
                    const unsigned char* txt = g_llir_s3.column_text(stmt, c);
                    llir_sb_append_json_str(&sb, txt ? (const char*)txt : "");
                }
            }
            llir_sb_append_n(&sb, "}", 1);
        }
        llir_sb_append_n(&sb, "]", 1);
        if (rc != 101 && rc != 100) { /* SQLITE_DONE == 101 */
            llir_set_err(g_llir_s3.errmsg ? g_llir_s3.errmsg(db) : "sqlite step error");
        }
        g_llir_tls_sql_changes = g_llir_s3.changes ? g_llir_s3.changes(db) : 0;
        g_llir_tls_sql_last_id = g_llir_s3.last_insert_rowid ? (int)g_llir_s3.last_insert_rowid(db) : 0;
        if (reused) {
            llir_sql_release_worker_read_stmt(query, stmt, from_cache, cacheable && rc == 101);
        } else {
            g_llir_s3.finalize(stmt);
            g_llir_s3.close(db);
        }
        return llir_sb_finish_scratch(&sb);
    }
    const char* eff_q = llir_sql_format_cli_query(query, nparams, params);
    const char* tool =
#ifdef _WIN32
        "sqlite3.exe";
#else
        "sqlite3";
#endif
    const char* argv[] = { tool, "-json", db_path, eff_q, NULL };
    int code = 0;
    const char* res = llir_exec_argv_status(argv, &code);
    if (code != 0) llir_set_err("sqlite command failed");
    return (res && res[0] != '\0') ? res : "[]";
}

LLIR_FN int llir_sql_stmt_params(const char* db_path, const char* query, int nparams, const LlirSqlBind* params) {
    if (!db_path || !query) return 0;
    if (llir_s3_ensure()) {
        sqlite3* db = NULL;
        if (g_llir_s3.open(db_path, &db) != 0) {
            llir_set_err(db && g_llir_s3.errmsg ? g_llir_s3.errmsg(db) : "sqlite open failed");
            if (db) g_llir_s3.close(db);
            return -1;
        }
        if (g_llir_s3.busy_timeout) g_llir_s3.busy_timeout(db, 3000);
        sqlite3_stmt* stmt = NULL;
        if (g_llir_s3.prepare_v2(db, query, -1, &stmt, NULL) != 0) {
            llir_set_err(g_llir_s3.errmsg ? g_llir_s3.errmsg(db) : "sqlite prepare failed");
            g_llir_s3.close(db);
            return -1;
        }
        if (!llir_s3_bind_params(db, stmt, nparams, params)) {
            g_llir_s3.finalize(stmt);
            g_llir_s3.close(db);
            return -1;
        }
        int rc = g_llir_s3.step(stmt);
        while (rc == 100) {
            rc = g_llir_s3.step(stmt);
        }
        int chg = g_llir_s3.changes ? g_llir_s3.changes(db) : 0;
        g_llir_tls_sql_changes = chg;
        g_llir_tls_sql_last_id = g_llir_s3.last_insert_rowid ? (int)g_llir_s3.last_insert_rowid(db) : 0;
        if (rc != 101) {
            llir_set_err(g_llir_s3.errmsg ? g_llir_s3.errmsg(db) : "sqlite exec failed");
            chg = -1;
        }
        g_llir_s3.finalize(stmt);
        g_llir_s3.close(db);
        return chg;
    }
    const char* eff_q = llir_sql_format_cli_query(query, nparams, params);
    const char* wrapped = llir_str_concat(eff_q, "; SELECT changes() AS c, last_insert_rowid() AS id;");
    const char* tool =
#ifdef _WIN32
        "sqlite3.exe";
#else
        "sqlite3";
#endif
    const char* argv[] = { tool, "-json", db_path, wrapped, NULL };
    int code = 0;
    const char* out = llir_exec_argv_status(argv, &code);
    if (code != 0) {
        llir_set_err("sqlite stmt failed");
        return -1;
    }
    if (out && out[0] == '[') {
        const char* id_s = llir_json_get(out + 1, "id");
        const char* chg_s = llir_json_get(out + 1, "c");
        if (id_s) g_llir_tls_sql_last_id = llir_str_to_int(id_s);
        if (chg_s) g_llir_tls_sql_changes = llir_str_to_int(chg_s);
    }
    return g_llir_tls_sql_changes;
}

LLIR_FN const char* llir_sql_exec(const char* db_path, const char* query) {
    return llir_sql_exec_params(db_path, query, 0, NULL);
}

/* =========================================================================
 * WebSocket Client Engine (RFC 6455 ws:// & wss:// via OpenSSL dlopen)
 * ========================================================================= */

typedef struct LLIR_SSL LLIR_SSL;
typedef struct LLIR_SSL_CTX LLIR_SSL_CTX;
typedef struct LLIR_SSL_METHOD LLIR_SSL_METHOD;

typedef const LLIR_SSL_METHOD* (*llir_tls_method_fn)(void);
typedef LLIR_SSL_CTX* (*llir_ssl_ctx_new_fn)(const LLIR_SSL_METHOD*);
typedef void (*llir_ssl_ctx_free_fn)(LLIR_SSL_CTX*);
typedef int (*llir_ssl_ctx_defverify_fn)(LLIR_SSL_CTX*);
typedef LLIR_SSL* (*llir_ssl_new_fn)(LLIR_SSL_CTX*);
typedef void (*llir_ssl_free_fn)(LLIR_SSL*);
typedef int (*llir_ssl_set_fd_fn)(LLIR_SSL*, int);
typedef long (*llir_ssl_ctrl_fn)(LLIR_SSL*, int, long, void*);
typedef int (*llir_ssl_connect_fn)(LLIR_SSL*);
typedef int (*llir_ssl_accept_fn)(LLIR_SSL*);
typedef int (*llir_ssl_use_cert_fn)(LLIR_SSL_CTX*, const char*);
typedef int (*llir_ssl_use_key_fn)(LLIR_SSL_CTX*, const char*, int);
typedef int (*llir_ssl_check_key_fn)(const LLIR_SSL_CTX*);
typedef void (*llir_ssl_ctx_set_verify_fn)(LLIR_SSL_CTX*, int, void*);
typedef int (*llir_ssl_set1_host_fn)(LLIR_SSL*, const char*);
typedef void* (*llir_ssl_get0_param_fn)(LLIR_SSL*);
typedef int (*llir_x509_set1_ip_asc_fn)(void*, const char*);
typedef int (*llir_ssl_read_fn)(LLIR_SSL*, void*, int);
typedef int (*llir_ssl_write_fn)(LLIR_SSL*, const void*, int);
typedef int (*llir_ssl_get_error_fn)(const LLIR_SSL*, int);
typedef int (*llir_ssl_pending_fn)(const LLIR_SSL*);

typedef struct LlirSslApi {
    int loaded;
    int ok;
    llir_tls_method_fn client_method;
    llir_tls_method_fn server_method;
    llir_ssl_ctx_new_fn ctx_new;
    llir_ssl_ctx_free_fn ctx_free;
    llir_ssl_ctx_defverify_fn ctx_defverify;
    llir_ssl_ctx_set_verify_fn ctx_set_verify;
    llir_ssl_use_cert_fn ctx_use_chain;
    llir_ssl_use_key_fn ctx_use_key;
    llir_ssl_check_key_fn ctx_check_key;
    llir_ssl_new_fn ssl_new;
    llir_ssl_free_fn ssl_free;
    llir_ssl_set_fd_fn ssl_set_fd;
    llir_ssl_ctrl_fn ssl_ctrl;
    llir_ssl_set1_host_fn ssl_set1_host;
    llir_ssl_get0_param_fn ssl_get0_param;
    llir_x509_set1_ip_asc_fn param_set1_ip_asc;
    llir_ssl_connect_fn ssl_connect;
    llir_ssl_accept_fn ssl_accept;
    llir_ssl_read_fn ssl_read;
    llir_ssl_write_fn ssl_write;
    llir_ssl_get_error_fn ssl_get_error;
    llir_ssl_pending_fn ssl_pending;
    LLIR_SSL_CTX* shared_ctx;
    int client_verify_ok;
} LlirSslApi;

LLIR_GLOBAL LlirSslApi g_llir_ssl = {0};

static void llir_ssl_init(void) {
    g_llir_ssl.loaded = 1;
#ifdef _WIN32
    llir_s3_lib_t lib = LoadLibraryA("libssl-3-x64.dll");
    if (!lib) lib = LoadLibraryA("libssl-1_1-x64.dll");
#else
    llir_s3_lib_t lib = dlopen("libssl.so.3", RTLD_LAZY);
    if (!lib) lib = dlopen("libssl.so.1.1", RTLD_LAZY);
    if (!lib) lib = dlopen("libssl.so", RTLD_LAZY);
#endif
    if (!lib) return;
    llir_s3_load_sym(lib, "TLS_client_method", &g_llir_ssl.client_method, sizeof(void*));
    if (!g_llir_ssl.client_method) llir_s3_load_sym(lib, "SSLv23_client_method", &g_llir_ssl.client_method, sizeof(void*));
    llir_s3_load_sym(lib, "TLS_server_method", &g_llir_ssl.server_method, sizeof(void*));
    if (!g_llir_ssl.server_method) llir_s3_load_sym(lib, "SSLv23_server_method", &g_llir_ssl.server_method, sizeof(void*));
    llir_s3_load_sym(lib, "SSL_CTX_new", &g_llir_ssl.ctx_new, sizeof(void*));
    llir_s3_load_sym(lib, "SSL_CTX_free", &g_llir_ssl.ctx_free, sizeof(void*));
    llir_s3_load_sym(lib, "SSL_CTX_set_default_verify_paths", &g_llir_ssl.ctx_defverify, sizeof(void*));
    llir_s3_load_sym(lib, "SSL_CTX_set_verify", &g_llir_ssl.ctx_set_verify, sizeof(void*));
    llir_s3_load_sym(lib, "SSL_CTX_use_certificate_chain_file", &g_llir_ssl.ctx_use_chain, sizeof(void*));
    llir_s3_load_sym(lib, "SSL_CTX_use_PrivateKey_file", &g_llir_ssl.ctx_use_key, sizeof(void*));
    llir_s3_load_sym(lib, "SSL_CTX_check_private_key", &g_llir_ssl.ctx_check_key, sizeof(void*));
    llir_s3_load_sym(lib, "SSL_new", &g_llir_ssl.ssl_new, sizeof(void*));
    llir_s3_load_sym(lib, "SSL_free", &g_llir_ssl.ssl_free, sizeof(void*));
    llir_s3_load_sym(lib, "SSL_set_fd", &g_llir_ssl.ssl_set_fd, sizeof(void*));
    llir_s3_load_sym(lib, "SSL_ctrl", &g_llir_ssl.ssl_ctrl, sizeof(void*));
    llir_s3_load_sym(lib, "SSL_set1_host", &g_llir_ssl.ssl_set1_host, sizeof(void*));
    llir_s3_load_sym(lib, "SSL_get0_param", &g_llir_ssl.ssl_get0_param, sizeof(void*));
    llir_s3_load_sym(lib, "X509_VERIFY_PARAM_set1_ip_asc", &g_llir_ssl.param_set1_ip_asc, sizeof(void*));
    llir_s3_load_sym(lib, "SSL_connect", &g_llir_ssl.ssl_connect, sizeof(void*));
    llir_s3_load_sym(lib, "SSL_accept", &g_llir_ssl.ssl_accept, sizeof(void*));
    llir_s3_load_sym(lib, "SSL_read", &g_llir_ssl.ssl_read, sizeof(void*));
    llir_s3_load_sym(lib, "SSL_write", &g_llir_ssl.ssl_write, sizeof(void*));
    llir_s3_load_sym(lib, "SSL_get_error", &g_llir_ssl.ssl_get_error, sizeof(void*));
    llir_s3_load_sym(lib, "SSL_pending", &g_llir_ssl.ssl_pending, sizeof(void*));
    if (g_llir_ssl.client_method && g_llir_ssl.ctx_new && g_llir_ssl.ssl_new &&
        g_llir_ssl.ssl_set_fd && g_llir_ssl.ssl_connect && g_llir_ssl.ssl_read && g_llir_ssl.ssl_write) {
        g_llir_ssl.shared_ctx = g_llir_ssl.ctx_new(g_llir_ssl.client_method());
        if (g_llir_ssl.shared_ctx) {
            if (g_llir_ssl.ctx_defverify && g_llir_ssl.ctx_set_verify &&
                g_llir_ssl.ctx_defverify(g_llir_ssl.shared_ctx) > 0) {
                g_llir_ssl.ctx_set_verify(g_llir_ssl.shared_ctx, 1 /*SSL_VERIFY_PEER*/, NULL);
                g_llir_ssl.client_verify_ok = 1;
            }
            g_llir_ssl.ok = 1;
        }
    }
}

LLIR_ONCE_DEFINE(g_llir_ssl_once, llir_ssl_init)

LLIR_FN int llir_ssl_ensure(void) {
    if (!g_llir_ssl_once_run()) return 0;
    return g_llir_ssl.ok;
}

static int llir_tls_srv_read_shim(void* ssl, void* buf, int n) {
    return g_llir_ssl.ssl_read((LLIR_SSL*)ssl, buf, n);
}

static int llir_tls_srv_write_shim(void* ssl, const void* buf, int n) {
    return g_llir_ssl.ssl_write((LLIR_SSL*)ssl, buf, n);
}

static void llir_tls_srv_free_shim(void* ssl) {
    if (g_llir_ssl.ssl_free) g_llir_ssl.ssl_free((LLIR_SSL*)ssl);
}

LLIR_FN void* llir_tls_srv_bind(const char* cert_path, const char* key_path) {
    if (!cert_path || !key_path || !llir_ssl_ensure() ||
        !g_llir_ssl.server_method || !g_llir_ssl.ctx_use_chain ||
        !g_llir_ssl.ctx_use_key || !g_llir_ssl.ssl_accept) {
        llir_set_err("libssl server support unavailable");
        return NULL;
    }
    LLIR_SSL_CTX* ctx = g_llir_ssl.ctx_new(g_llir_ssl.server_method());
    if (!ctx) { llir_set_err("SSL_CTX_new failed"); return NULL; }
    if (g_llir_ssl.ctx_use_chain(ctx, cert_path) <= 0 ||
        g_llir_ssl.ctx_use_key(ctx, key_path, 1 /*SSL_FILETYPE_PEM*/) <= 0 ||
        (g_llir_ssl.ctx_check_key && g_llir_ssl.ctx_check_key(ctx) <= 0)) {
        llir_set_err("invalid TLS cert or private key");
        if (g_llir_ssl.ctx_free) g_llir_ssl.ctx_free(ctx);
        return NULL;
    }
    return (void*)ctx;
}

LLIR_FN int llir_tls_srv_accept(void* ctx_ptr, int sock) {
    if (!ctx_ptr || sock < 0 || !llir_ssl_ensure()) return 0;
    LLIR_SSL* ssl = g_llir_ssl.ssl_new((LLIR_SSL_CTX*)ctx_ptr);
    if (!ssl) return 0;
    g_llir_ssl.ssl_set_fd(ssl, sock);
    if (g_llir_ssl.ssl_accept(ssl) <= 0) {
        g_llir_ssl.ssl_free(ssl);
        return 0;
    }
    g_llir_tls_sock = sock;
    g_llir_tls_srv_ssl = (void*)ssl;
    g_llir_tls_srv_read = llir_tls_srv_read_shim;
    g_llir_tls_srv_write = llir_tls_srv_write_shim;
    g_llir_tls_srv_free = llir_tls_srv_free_shim;
    return 1;
}

LLIR_FN void llir_tls_srv_ctx_free(void* ctx_ptr) {
    if (ctx_ptr && g_llir_ssl.ctx_free) g_llir_ssl.ctx_free((LLIR_SSL_CTX*)ctx_ptr);
}

LLIR_FN void* llir_ev_ssl_new_fd(void* ctx, int sock) {
    if (!ctx || sock < 0 || !g_llir_ssl.ssl_new || !g_llir_ssl.ssl_set_fd) return NULL;
    LLIR_SSL* ssl = g_llir_ssl.ssl_new((LLIR_SSL_CTX*)ctx);
    if (!ssl) return NULL;
    g_llir_ssl.ssl_set_fd(ssl, sock);
    return (void*)ssl;
}
LLIR_FN int llir_ev_ssl_accept(void* ssl) {
    return (ssl && g_llir_ssl.ssl_accept) ? g_llir_ssl.ssl_accept((LLIR_SSL*)ssl) : -1;
}
LLIR_FN int llir_ev_ssl_read(void* ssl, void* buf, int n) {
    return (ssl && g_llir_ssl.ssl_read) ? g_llir_ssl.ssl_read((LLIR_SSL*)ssl, buf, n) : -1;
}
LLIR_FN int llir_ev_ssl_write(void* ssl, const void* buf, int n) {
    return (ssl && g_llir_ssl.ssl_write) ? g_llir_ssl.ssl_write((LLIR_SSL*)ssl, buf, n) : -1;
}
LLIR_FN int llir_ev_ssl_get_error(void* ssl, int rc) {
    return (ssl && g_llir_ssl.ssl_get_error) ? g_llir_ssl.ssl_get_error((LLIR_SSL*)ssl, rc) : 0;
}
LLIR_FN void llir_ev_ssl_free(void* ssl) {
    if (ssl && g_llir_ssl.ssl_free) g_llir_ssl.ssl_free((LLIR_SSL*)ssl);
}

#define LLIR_MAX_WS 128
typedef struct LlirWsConn {
    int open;
    int closing;
    int busy;
    int sock;
    LLIR_SSL* ssl;
    unsigned int rng;
    void* io_lock;
    int eof;
} LlirWsConn;

LLIR_FN void* llir_ws_lock_new(void) {
#ifdef _WIN32
    CRITICAL_SECTION* cs = (CRITICAL_SECTION*)malloc(sizeof(CRITICAL_SECTION));
    if (cs) InitializeCriticalSection(cs);
    return cs;
#else
    pthread_mutex_t* m = (pthread_mutex_t*)malloc(sizeof(pthread_mutex_t));
    if (m) pthread_mutex_init(m, NULL);
    return m;
#endif
}

LLIR_FN void llir_ws_lock_free(void* lk) {
    if (!lk) return;
#ifdef _WIN32
    DeleteCriticalSection((CRITICAL_SECTION*)lk);
#else
    pthread_mutex_destroy((pthread_mutex_t*)lk);
#endif
    free(lk);
}

LLIR_FN void llir_ws_io_lock(void* lk) {
    if (!lk) return;
#ifdef _WIN32
    EnterCriticalSection((CRITICAL_SECTION*)lk);
#else
    pthread_mutex_lock((pthread_mutex_t*)lk);
#endif
}

LLIR_FN void llir_ws_io_unlock(void* lk) {
    if (!lk) return;
#ifdef _WIN32
    LeaveCriticalSection((CRITICAL_SECTION*)lk);
#else
    pthread_mutex_unlock((pthread_mutex_t*)lk);
#endif
}

LLIR_GLOBAL LlirWsConn g_llir_ws[LLIR_MAX_WS];
LLIR_GLOBAL atomic_flag g_llir_ws_lock = ATOMIC_FLAG_INIT;

#ifdef _WIN32
typedef LONG (WINAPI *llir_bcrypt_gen_fn)(void*, unsigned char*, ULONG, ULONG);
#ifndef LOAD_LIBRARY_SEARCH_SYSTEM32
#define LOAD_LIBRARY_SEARCH_SYSTEM32 0x00000800u
#endif
static INIT_ONCE g_llir_bcrypt_once = INIT_ONCE_STATIC_INIT;
static llir_bcrypt_gen_fn g_llir_bcrypt_gen;

static BOOL CALLBACK llir_bcrypt_init_once(PINIT_ONCE once, PVOID param, PVOID* ctx) {
    (void)once;
    (void)param;
    (void)ctx;
    HMODULE bc = LoadLibraryExA("bcrypt.dll", NULL, LOAD_LIBRARY_SEARCH_SYSTEM32);
    if (!bc) return TRUE;
    llir_s3_load_sym(bc, "BCryptGenRandom", &g_llir_bcrypt_gen, sizeof(void*));
    if (!g_llir_bcrypt_gen) FreeLibrary(bc);
    /* Keep the module loaded for process lifetime: the callback pointer is
       reused by every UUID and WebSocket nonce/mask request. */
    return TRUE;
}
#endif

LLIR_FN int llir_csprng_bytes(unsigned char* out, size_t len) {
    if (len == 0) return 1;
    if (!out) return 0;
#ifdef LLIR_TEST_FAIL_CSPRNG
    memset(out, 0, len);
    llir_set_err("OS cryptographic random generator unavailable");
    return 0;
#endif
#ifdef _WIN32
    if (InitOnceExecuteOnce(&g_llir_bcrypt_once, llir_bcrypt_init_once, NULL, NULL) &&
        g_llir_bcrypt_gen && len <= (size_t)ULONG_MAX &&
        g_llir_bcrypt_gen(NULL, out, (ULONG)len, 2u /* BCRYPT_USE_SYSTEM_PREFERRED_RNG */) == 0) {
        return 1;
    }
    goto csprng_fail;
#else
    size_t total = 0;
#ifdef __linux__
    int use_urandom_fallback = 0;
    while (total < len) {
        ssize_t rd = getrandom(out + total, len - total, 0);
        if (rd > 0) {
            total += (size_t)rd;
            continue;
        }
        if (rd < 0 && errno == EINTR) continue;
        if (rd < 0 && errno == ENOSYS) {
            use_urandom_fallback = 1;
            break;
        }
        goto csprng_fail;
    }
    if (total == len) return 1;
    if (!use_urandom_fallback) goto csprng_fail;
#endif
    FILE* uf = fopen("/dev/urandom", "rb");
    if (uf) {
        while (total < len) {
            size_t rd = fread(out + total, 1, len - total, uf);
            if (rd == 0) break;
            total += rd;
        }
        fclose(uf);
        if (total == len) return 1;
    }
    goto csprng_fail;
#endif
csprng_fail:
    memset(out, 0, len);
    llir_set_err("OS cryptographic random generator unavailable");
    return 0;
}

LLIR_FN const char* llir_uuid_v4(void) {
    unsigned char b[16];
    if (!llir_csprng_bytes(b, sizeof(b))) {
        return "";
    }
    /* RFC 4122 s4.4 UUID v4: version 4 (0100) and variant 1 (10xx) */
    b[6] = (unsigned char)((b[6] & 0x0Fu) | 0x40u);
    b[8] = (unsigned char)((b[8] & 0x3Fu) | 0x80u);
    char* out = (char*)llir_scratch_alloc(37);
    if (!out) {
        memset(b, 0, sizeof(b));
        llir_set_err("UUID allocation failed");
        return "";
    }
    static const char hex[] = "0123456789abcdef";
    size_t wi = 0;
    for (size_t i = 0; i < 16; i++) {
        if (i == 4 || i == 6 || i == 8 || i == 10) {
            out[wi++] = '-';
        }
        out[wi++] = hex[(b[i] >> 4) & 0x0Fu];
        out[wi++] = hex[b[i] & 0x0Fu];
    }
    out[36] = '\0';
    memset(b, 0, sizeof(b));
    llir_set_err(NULL);
    return out;
}

LLIR_FN void llir_sha1_raw(const unsigned char* data, size_t len, unsigned char out[20]) {
    uint32_t h0 = 0x67452301u, h1 = 0xEFCDAB89u, h2 = 0x98BADCFEu, h3 = 0x10325476u, h4 = 0xC3D2E1F0u;
    size_t padded_len = ((len + 9u + 63u) / 64u) * 64u;
    unsigned char* buf = (unsigned char*)calloc(1, padded_len);
    if (!buf) { memset(out, 0, 20); return; }
    if (len > 0) memcpy(buf, data, len);
    buf[len] = 0x80u;
    uint64_t bits = (uint64_t)len * 8ULL;
    for (int i = 0; i < 8; i++) buf[padded_len - 1u - (size_t)i] = (unsigned char)((bits >> (i * 8)) & 0xFFu);
    for (size_t off = 0; off < padded_len; off += 64u) {
        uint32_t w[80];
        for (int i = 0; i < 16; i++) {
            const unsigned char* p = buf + off + (size_t)i * 4u;
            w[i] = ((uint32_t)p[0] << 24) | ((uint32_t)p[1] << 16) | ((uint32_t)p[2] << 8) | (uint32_t)p[3];
        }
        for (int i = 16; i < 80; i++) {
            uint32_t v = w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16];
            w[i] = (v << 1) | (v >> 31);
        }
        uint32_t a = h0, b = h1, c = h2, d = h3, e = h4;
        for (int i = 0; i < 80; i++) {
            uint32_t f, k;
            if (i < 20) { f = (b & c) | ((~b) & d); k = 0x5A827999u; }
            else if (i < 40) { f = b ^ c ^ d; k = 0x6ED9EBA1u; }
            else if (i < 60) { f = (b & c) | (b & d) | (c & d); k = 0x8F1BBCDCu; }
            else { f = b ^ c ^ d; k = 0xCA62C1D6u; }
            uint32_t tmp = ((a << 5) | (a >> 27)) + f + e + k + w[i];
            e = d; d = c; c = (b << 30) | (b >> 2); b = a; a = tmp;
        }
        h0 += a; h1 += b; h2 += c; h3 += d; h4 += e;
    }
    free(buf);
    uint32_t hs[5] = { h0, h1, h2, h3, h4 };
    for (int i = 0; i < 5; i++) {
        out[i * 4 + 0] = (unsigned char)((hs[i] >> 24) & 0xFFu);
        out[i * 4 + 1] = (unsigned char)((hs[i] >> 16) & 0xFFu);
        out[i * 4 + 2] = (unsigned char)((hs[i] >> 8) & 0xFFu);
        out[i * 4 + 3] = (unsigned char)(hs[i] & 0xFFu);
    }
}

LLIR_FN int llir_ws_io_write(LlirWsConn* c, const unsigned char* buf, size_t len) {
    size_t off = 0;
    while (off < len) {
        int n = c->ssl
            ? g_llir_ssl.ssl_write(c->ssl, buf + off, (int)(len - off))
            : (int)send((
#ifdef _WIN32
                SOCKET
#else
                int
#endif
            )c->sock, (const char*)(buf + off), (int)(len - off), 0);
        if (n <= 0) return -1;
        off += (size_t)n;
    }
    return 0;
}

LLIR_FN int llir_ws_io_read_exact(LlirWsConn* c, unsigned char* buf, size_t len) {
    size_t off = 0;
    while (off < len) {
        int n = c->ssl
            ? g_llir_ssl.ssl_read(c->ssl, buf + off, (int)(len - off))
            : (int)recv((
#ifdef _WIN32
                SOCKET
#else
                int
#endif
            )c->sock, (char*)(buf + off), (int)(len - off), 0);
        if (n <= 0) return -1;
        off += (size_t)n;
    }
    return 0;
}

LLIR_FN void llir_ws_destroy_conn(LlirWsConn* c) {
    if (!c) return;
    if (c->ssl && g_llir_ssl.ssl_free) g_llir_ssl.ssl_free(c->ssl);
    if (c->sock >= 0) llir_sock_close(c->sock);
    if (c->io_lock) llir_ws_lock_free(c->io_lock);
}

LLIR_FN int llir_ws_acquire(int handle, LlirWsConn* out_c) {
    if (handle < 0 || handle >= LLIR_MAX_WS || !out_c) return 0;
    while (atomic_flag_test_and_set_explicit(&g_llir_ws_lock, memory_order_acquire)) {}
    LlirWsConn* s = &g_llir_ws[handle];
    int ok = (s->open && !s->closing);
    if (ok) {
        s->busy++;
        *out_c = *s;
    }
    atomic_flag_clear_explicit(&g_llir_ws_lock, memory_order_release);
    return ok;
}

LLIR_FN void llir_ws_release(int handle, unsigned int new_rng) {
    if (handle < 0 || handle >= LLIR_MAX_WS) return;
    LlirWsConn to_free = {0};
    int should_free = 0;
    while (atomic_flag_test_and_set_explicit(&g_llir_ws_lock, memory_order_acquire)) {}
    LlirWsConn* s = &g_llir_ws[handle];
    if (s->open) {
        s->rng = new_rng;
        if (s->busy > 0) s->busy--;
        if (s->closing && s->busy == 0) {
            to_free = *s;
            memset(s, 0, sizeof(*s));
            s->sock = -1;
            should_free = 1;
        }
    }
    atomic_flag_clear_explicit(&g_llir_ws_lock, memory_order_release);
    if (should_free) llir_ws_destroy_conn(&to_free);
}

LLIR_FN void llir_ws_mark_eof(int handle, unsigned int rng) {
    if (handle < 0 || handle >= LLIR_MAX_WS) return;
    while (atomic_flag_test_and_set_explicit(&g_llir_ws_lock, memory_order_acquire)) {}
    LlirWsConn* s = &g_llir_ws[handle];
    if (s->open && s->rng == rng) s->eof = 1;
    atomic_flag_clear_explicit(&g_llir_ws_lock, memory_order_release);
}

LLIR_FN int llir_ws_eof(int handle) {
    LlirWsConn c;
    if (!llir_ws_acquire(handle, &c)) return 1;
    int eof = c.eof;
    llir_ws_release(handle, c.rng);
    return eof;
}

LLIR_FN void llir_ws_close(int handle) {
    if (handle < 0 || handle >= LLIR_MAX_WS) return;
    LlirWsConn to_free = {0};
    int should_free = 0;
    int wake_sock = -1;
    while (atomic_flag_test_and_set_explicit(&g_llir_ws_lock, memory_order_acquire)) {}
    LlirWsConn* s = &g_llir_ws[handle];
    if (s->open) {
        s->closing = 1;
        if (s->busy == 0) {
            to_free = *s;
            memset(s, 0, sizeof(*s));
            s->sock = -1;
            should_free = 1;
        } else {
            wake_sock = s->sock;
        }
    }
    atomic_flag_clear_explicit(&g_llir_ws_lock, memory_order_release);
    if (wake_sock >= 0) {
#ifdef _WIN32
        shutdown((SOCKET)wake_sock, 2);
#else
        shutdown(wake_sock, 2);
#endif
    }
    if (should_free) llir_ws_destroy_conn(&to_free);
}

LLIR_FN int llir_ws_send_frame(LlirWsConn* c, unsigned char opcode, const unsigned char* payload, size_t plen) {
    unsigned char hdr[14];
    size_t hlen = 2;
    hdr[0] = (unsigned char)(0x80u | (opcode & 0x0Fu));
    if (plen <= 125) {
        hdr[1] = (unsigned char)(0x80u | plen);
    } else if (plen <= 65535) {
        hdr[1] = (unsigned char)(0x80u | 126u);
        hdr[2] = (unsigned char)((plen >> 8) & 0xFFu);
        hdr[3] = (unsigned char)(plen & 0xFFu);
        hlen = 4;
    } else {
        hdr[1] = (unsigned char)(0x80u | 127u);
        uint64_t l64 = (uint64_t)plen;
        for (int i = 0; i < 8; i++) hdr[2 + i] = (unsigned char)((l64 >> ((7 - i) * 8)) & 0xFFu);
        hlen = 10;
    }
    unsigned char mask[4] = {0};
    if (!llir_csprng_bytes(mask, 4)) return -1;
    memcpy(hdr + hlen, mask, 4);
    hlen += 4;
    if (llir_ws_io_write(c, hdr, hlen) != 0) return -1;
    if (plen > 0 && payload) {
        unsigned char* masked = (unsigned char*)malloc(plen);
        if (!masked) return -1;
        for (size_t i = 0; i < plen; i++) masked[i] = (unsigned char)(payload[i] ^ mask[i & 3u]);
        int rc = llir_ws_io_write(c, masked, plen);
        free(masked);
        return rc;
    }
    return 0;
}

LLIR_FN int llir_ws_is_ipv4(const char* s) {
    if (!s || s[0] == '\0') return 0;
    int dots = 0, part = 0, digits = 0;
    for (const char* p = s; *p; p++) {
        if (*p >= '0' && *p <= '9') {
            part = part * 10 + (*p - '0');
            if (part > 255 || ++digits > 3) return 0;
        } else if (*p == '.') {
            if (digits == 0 || ++dots > 3) return 0;
            part = 0; digits = 0;
        } else {
            return 0;
        }
    }
    return (dots == 3 && digits > 0);
}

LLIR_FN int llir_ws_has_hdr_ci(const char* hbuf, const char* name, const char* expected) {
    if (!hbuf || !name || !expected) return 0;
    size_t nlen = strlen(name);
    size_t elen = strlen(expected);
    const char* p = hbuf;
    while (*p) {
        const char* nl = strchr(p, '\n');
        size_t llen = nl ? (size_t)(nl - p) : strlen(p);
        if (llen > 0 && p[llen - 1] == '\r') llen--;
        if (llen > nlen && p[nlen] == ':' && llir_ascii_strncasecmp(p, name, nlen) == 0) {
            size_t vs = nlen + 1;
            while (vs < llen && (p[vs] == ' ' || p[vs] == '\t')) vs++;
            size_t ve = llen;
            while (ve > vs && (p[ve - 1] == ' ' || p[ve - 1] == '\t')) ve--;
            if (ve - vs == elen && llir_ascii_strncasecmp(p + vs, expected, elen) == 0) return 1;
        }
        if (!nl) break;
        p = nl + 1;
    }
    return 0;
}

LLIR_FN int llir_ws_connect(const char* url) {
    LlirUrlParts up;
    if (!llir_parse_url(url, &up)) {
        llir_set_err("invalid WebSocket URL");
        return -1;
    }
    if (!llir_hdr_is_safe(up.host) || !llir_hdr_is_safe(up.path)) {
        llir_set_err("unsafe WebSocket URL");
        return -1;
    }
    unsigned char nonce_raw[16];
    if (!llir_csprng_bytes(nonce_raw, sizeof(nonce_raw))) return -1;
    char ws_key[64] = {0};
    llir_b64_encode(nonce_raw, sizeof(nonce_raw), ws_key, sizeof(ws_key));
    if (up.is_tls && (!llir_ssl_ensure() || !g_llir_ssl.client_verify_ok)) {
        llir_set_err("WSS requires configured certificate and peer verification");
        return -1;
    }
    llir_net_init();
    int block_priv = llir_private_net_blocked();
    struct addrinfo hints = {0}, *res = NULL;
    hints.ai_family = AF_UNSPEC;
    hints.ai_socktype = SOCK_STREAM;
    char port_s[16];
    snprintf(port_s, sizeof(port_s), "%d", up.port);
    if (getaddrinfo(up.host, port_s, &hints, &res) != 0 || !res) {
        llir_set_err("WebSocket DNS resolve failed");
        return -1;
    }
    if (block_priv) {
        if (llir_host_resolves_private_ipv4(up.host, up.port)) {
            freeaddrinfo(res);
            llir_set_err("private network target blocked");
            return -1;
        }
        for (struct addrinfo* cur = res; cur != NULL; cur = cur->ai_next) {
            if (llir_sockaddr_is_private(cur->ai_addr)) {
                freeaddrinfo(res);
                llir_set_err("private network target blocked");
                return -1;
            }
        }
    }
    int sock = -1;
    for (struct addrinfo* cur = res; cur != NULL; cur = cur->ai_next) {
        if (cur->ai_family != AF_INET && cur->ai_family != AF_INET6) continue;
        sock = (int)socket(cur->ai_family, cur->ai_socktype, cur->ai_protocol);
        if (sock < 0) continue;
        if (connect((
#ifdef _WIN32
            SOCKET
#else
            int
#endif
        )sock, cur->ai_addr, (int)cur->ai_addrlen) == 0) {
            break;
        }
        llir_sock_close(sock);
        sock = -1;
    }
    freeaddrinfo(res);
    if (sock < 0) {
        llir_set_err("WebSocket TCP connect failed");
        return -1;
    }

#ifdef _WIN32
    DWORD wto = 30000;
    setsockopt((SOCKET)sock, SOL_SOCKET, SO_RCVTIMEO, (const char*)&wto, sizeof(wto));
    setsockopt((SOCKET)sock, SOL_SOCKET, SO_SNDTIMEO, (const char*)&wto, sizeof(wto));
#else
    struct timeval wtv;
    wtv.tv_sec = 30;
    wtv.tv_usec = 0;
    setsockopt(sock, SOL_SOCKET, SO_RCVTIMEO, &wtv, sizeof(wtv));
    setsockopt(sock, SOL_SOCKET, SO_SNDTIMEO, &wtv, sizeof(wtv));
#endif

    LLIR_SSL* ssl = NULL;
    if (up.is_tls) {
        ssl = g_llir_ssl.ssl_new(g_llir_ssl.shared_ctx);
        if (!ssl) { llir_sock_close(sock); llir_set_err("SSL_new failed"); return -1; }
        int tls_setup_ok = (g_llir_ssl.ssl_set_fd(ssl, sock) == 1);
        int host_is_ip = llir_ws_is_ipv4(up.host) || strchr(up.host, ':') != NULL;
        if (tls_setup_ok && host_is_ip) {
            void* verify_param = g_llir_ssl.ssl_get0_param
                ? g_llir_ssl.ssl_get0_param(ssl)
                : NULL;
            tls_setup_ok = (verify_param != NULL && g_llir_ssl.param_set1_ip_asc != NULL &&
                            g_llir_ssl.param_set1_ip_asc(verify_param, up.host) == 1);
        } else if (tls_setup_ok) {
            tls_setup_ok = (g_llir_ssl.ssl_ctrl != NULL &&
                            g_llir_ssl.ssl_ctrl(ssl, 55 /*SNI*/, 0, up.host) == 1 &&
                            g_llir_ssl.ssl_set1_host != NULL &&
                            g_llir_ssl.ssl_set1_host(ssl, up.host) == 1);
        }
        if (!tls_setup_ok) {
            g_llir_ssl.ssl_free(ssl);
            llir_sock_close(sock);
            llir_set_err("WSS certificate hostname verification setup failed");
            return -1;
        }
        if (g_llir_ssl.ssl_connect(ssl) <= 0) {
            g_llir_ssl.ssl_free(ssl);
            llir_sock_close(sock);
            llir_set_err("TLS handshake/verification failed");
            return -1;
        }
    }

    char key_guid[128];
    snprintf(key_guid, sizeof(key_guid), "%s258EAFA5-E914-47DA-95CA-C5AB0DC85B11", ws_key);
    unsigned char accept_digest[20];
    llir_sha1_raw((const unsigned char*)key_guid, strlen(key_guid), accept_digest);
    char expected_accept[64] = {0};
    llir_b64_encode(accept_digest, sizeof(accept_digest), expected_accept, sizeof(expected_accept));

    unsigned int generation = 0;
    memcpy(&generation, nonce_raw, sizeof(generation));
    LlirWsConn conn = {1, 0, 0, sock, ssl, generation, NULL, 0};
    char req[2048];
    int rlen = snprintf(
        req, sizeof(req),
        "GET %s HTTP/1.1\r\nHost: %s:%d\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n"
        "Sec-WebSocket-Key: %s\r\nSec-WebSocket-Version: 13\r\n\r\n",
        up.path, up.host, up.port, ws_key
    );
    if (rlen <= 0 || (size_t)rlen >= sizeof(req) ||
        llir_ws_io_write(&conn, (const unsigned char*)req, (size_t)rlen) != 0) {
        if (ssl) g_llir_ssl.ssl_free(ssl);
        llir_sock_close(sock);
        llir_set_err("WebSocket handshake send failed");
        return -1;
    }

    char hbuf[4096];
    size_t hoff = 0;
    int upgraded = 0;
    while (hoff + 1 < sizeof(hbuf)) {
        unsigned char ch = 0;
        if (llir_ws_io_read_exact(&conn, &ch, 1) != 0) break;
        hbuf[hoff++] = (char)ch;
        hbuf[hoff] = '\0';
        if (hoff >= 4 && strcmp(hbuf + hoff - 4, "\r\n\r\n") == 0) {
            int status_101 = (llir_ascii_strncasecmp(hbuf, "HTTP/1.1 101", 12) == 0 ||
                              llir_ascii_strncasecmp(hbuf, "HTTP/1.0 101", 12) == 0);
            int has_upg = llir_ws_has_hdr_ci(hbuf, "Upgrade", "websocket");
            int has_accept = llir_ws_has_hdr_ci(hbuf, "Sec-WebSocket-Accept", expected_accept);
            if (status_101 && has_upg && has_accept) upgraded = 1;
            break;
        }
    }
    if (!upgraded) {
        if (ssl) g_llir_ssl.ssl_free(ssl);
        llir_sock_close(sock);
        llir_set_err("WebSocket server did not upgrade cleanly (101/accept)");
        return -1;
    }

    conn.io_lock = llir_ws_lock_new();
    int slot = -1;
    while (atomic_flag_test_and_set_explicit(&g_llir_ws_lock, memory_order_acquire)) {}
    for (int i = 0; i < LLIR_MAX_WS; i++) {
        if (!g_llir_ws[i].open) {
            g_llir_ws[i] = conn;
            slot = i;
            break;
        }
    }
    atomic_flag_clear_explicit(&g_llir_ws_lock, memory_order_release);
    if (slot < 0) {
        if (ssl) g_llir_ssl.ssl_free(ssl);
        llir_sock_close(sock);
        if (conn.io_lock) llir_ws_lock_free(conn.io_lock);
        llir_set_err("WebSocket pool full");
    }
    return slot;
}

LLIR_FN int llir_ws_poll(int handle, int timeout_ms) {
    LlirWsConn c;
    if (!llir_ws_acquire(handle, &c)) return -1;
    int rc = 0;
    if (c.ssl && g_llir_ssl.ssl_pending) {
        llir_ws_io_lock(c.io_lock);
        int pending = g_llir_ssl.ssl_pending(c.ssl);
        llir_ws_io_unlock(c.io_lock);
        if (pending > 0) {
            llir_ws_release(handle, c.rng);
            return 1;
        }
    }
    if (c.sock >= 0) {
#ifdef _WIN32
        WSAPOLLFD pfd;
        pfd.fd = (SOCKET)c.sock;
        pfd.events = POLLRDNORM;
        pfd.revents = 0;
        int pr = WSAPoll(&pfd, 1, timeout_ms < 0 ? 0 : timeout_ms);
        if (pr > 0) {
            int readable = (pfd.revents & (POLLIN | POLLRDNORM)) != 0;
            int hung_up = (pfd.revents & POLLHUP) != 0;
            if (pfd.revents & (POLLERR | POLLNVAL)) rc = -1;
            else if (readable) rc = 1;
            else if (hung_up) { llir_ws_mark_eof(handle, c.rng); rc = -1; }
        }
        else if (pr < 0) rc = -1;
#else
        struct pollfd pfd;
        pfd.fd = c.sock;
        pfd.events = POLLIN;
        pfd.revents = 0;
        int pr = poll(&pfd, 1, timeout_ms < 0 ? 0 : timeout_ms);
        if (pr > 0) {
            int readable = (pfd.revents & POLLIN) != 0;
            int hung_up = (pfd.revents & POLLHUP) != 0;
#ifdef POLLRDHUP
            hung_up = hung_up || ((pfd.revents & POLLRDHUP) != 0);
#endif
            if (pfd.revents & (POLLERR | POLLNVAL)) rc = -1;
            else if (readable) rc = 1;
            else if (hung_up) { llir_ws_mark_eof(handle, c.rng); rc = -1; }
        }
        else if (pr < 0) rc = -1;
#endif
    }
    llir_ws_release(handle, c.rng);
    return rc;
}

LLIR_FN int llir_ws_send(int handle, const char* msg) {
    LlirWsConn c;
    if (!llir_ws_acquire(handle, &c)) return -1;
    const char* s = msg ? msg : "";
    llir_ws_io_lock(c.io_lock);
    int rc = llir_ws_send_frame(&c, 0x01u, (const unsigned char*)s, strlen(s));
    llir_ws_io_unlock(c.io_lock);
    if (rc != 0) llir_ws_close(handle);
    llir_ws_release(handle, c.rng);
    return rc;
}

LLIR_FN const char* llir_ws_recv(int handle) {
    LlirWsConn c;
    if (!llir_ws_acquire(handle, &c)) return "";
    llir_ws_io_lock(c.io_lock);
    const char* result = "";
    int close_after = 0;
    for (int guard = 0; guard < 16; guard++) {
        unsigned char hdr[2];
        if (llir_ws_io_read_exact(&c, hdr, 2) != 0) {
            llir_set_err("WebSocket read closed");
            llir_ws_mark_eof(handle, c.rng);
            break;
        }
        unsigned char op = (unsigned char)(hdr[0] & 0x0Fu);
        int masked = (hdr[1] & 0x80u) != 0;
        uint64_t plen = (uint64_t)(hdr[1] & 0x7Fu);
        if (plen == 126u) {
            unsigned char ext[2];
            if (llir_ws_io_read_exact(&c, ext, 2) != 0) { llir_ws_mark_eof(handle, c.rng); break; }
            plen = ((uint64_t)ext[0] << 8) | ext[1];
        } else if (plen == 127u) {
            unsigned char ext[8];
            if (llir_ws_io_read_exact(&c, ext, 8) != 0) { llir_ws_mark_eof(handle, c.rng); break; }
            plen = 0;
            for (int i = 0; i < 8; i++) plen = (plen << 8) | ext[i];
        }
        unsigned char mask[4] = {0};
        if (masked && llir_ws_io_read_exact(&c, mask, 4) != 0) { llir_ws_mark_eof(handle, c.rng); break; }
        int is_control = (op & 0x08u) != 0;
        if (is_control && (((hdr[0] & 0x80u) == 0) || plen > 125u)) {
            llir_set_err("WebSocket control frame exceeds 125 bytes");
            close_after = 1;
            break;
        }
        if (op == 0x09u || op == 0x08u) {
            char control_buf[126];
            if (plen > 0 &&
                llir_ws_io_read_exact(&c, (unsigned char*)control_buf, (size_t)plen) != 0) {
                llir_ws_mark_eof(handle, c.rng);
                break;
            }
            if (masked) {
                for (size_t i = 0; i < (size_t)plen; i++) {
                    control_buf[i] = (char)((unsigned char)control_buf[i] ^ mask[i & 3u]);
                }
            }
            if (op == 0x09u) {
                if (llir_ws_send_frame(&c, 0x0Au, (const unsigned char*)control_buf,
                                       (size_t)plen) != 0) {
                    close_after = 1;
                    break;
                }
                continue;
            }

            llir_ws_mark_eof(handle, c.rng);
            llir_ws_io_unlock(c.io_lock);
            llir_ws_close(handle);
            llir_ws_release(handle, c.rng);
            return "";
        }
        if (plen > 16ULL * 1024ULL * 1024ULL) {
            llir_set_err("WebSocket frame too large");
            break;
        }
        char* buf = (char*)llir_scratch_alloc((size_t)plen + 1);
        if (!buf) break;
        if (plen > 0 && llir_ws_io_read_exact(&c, (unsigned char*)buf, (size_t)plen) != 0) {
            llir_ws_mark_eof(handle, c.rng);
            break;
        }
        if (masked) {
            for (size_t i = 0; i < (size_t)plen; i++) {
                buf[i] = (char)((unsigned char)buf[i] ^ mask[i & 3u]);
            }
        }
        buf[plen] = '\0';
        result = buf;
        break;
    }
    llir_ws_io_unlock(c.io_lock);
    if (close_after) llir_ws_close(handle);
    llir_ws_release(handle, c.rng);
    return result;
}


#endif
