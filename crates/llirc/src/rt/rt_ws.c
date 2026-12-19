#include "rt_prelude.h"
#ifdef LLIR_OS_RUNTIME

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
typedef long (*llir_ssl_ctx_ctrl_fn)(LLIR_SSL_CTX*, int, long, void*);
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
    llir_ssl_ctx_ctrl_fn ctx_ctrl;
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
    llir_s3_lib_t lib = LoadLibraryExA(
        "libssl-3-x64.dll", NULL,
        LOAD_LIBRARY_SEARCH_APPLICATION_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32
    );
    if (!lib) lib = LoadLibraryExA(
        "libssl-1_1-x64.dll", NULL,
        LOAD_LIBRARY_SEARCH_APPLICATION_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32
    );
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
    llir_s3_load_sym(lib, "SSL_CTX_ctrl", &g_llir_ssl.ctx_ctrl, sizeof(void*));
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
    if (g_llir_ssl.client_method && g_llir_ssl.ctx_new && g_llir_ssl.ctx_ctrl && g_llir_ssl.ssl_new &&
        g_llir_ssl.ssl_set_fd && g_llir_ssl.ssl_connect && g_llir_ssl.ssl_read && g_llir_ssl.ssl_write) {
        g_llir_ssl.shared_ctx = g_llir_ssl.ctx_new(g_llir_ssl.client_method());
        if (g_llir_ssl.shared_ctx) {
            int min_tls_ok = g_llir_ssl.ctx_ctrl(
                g_llir_ssl.shared_ctx,
                123 /*SSL_CTRL_SET_MIN_PROTO_VERSION*/,
                0x0303 /*TLS1_2_VERSION*/,
                NULL
            ) > 0;
            if (g_llir_ssl.ctx_defverify && g_llir_ssl.ctx_set_verify &&
                min_tls_ok && g_llir_ssl.ctx_defverify(g_llir_ssl.shared_ctx) > 0) {
                g_llir_ssl.ctx_set_verify(g_llir_ssl.shared_ctx, 1 /*SSL_VERIFY_PEER*/, NULL);
                g_llir_ssl.client_verify_ok = 1;
            }
            if (min_tls_ok) {
                g_llir_ssl.ok = 1;
            } else {
                if (g_llir_ssl.ctx_free) g_llir_ssl.ctx_free(g_llir_ssl.shared_ctx);
                g_llir_ssl.shared_ctx = NULL;
            }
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
        !g_llir_ssl.server_method || !g_llir_ssl.ctx_ctrl || !g_llir_ssl.ctx_use_chain ||
        !g_llir_ssl.ctx_use_key || !g_llir_ssl.ssl_accept) {
        llir_set_err("libssl server support unavailable");
        return NULL;
    }
    LLIR_SSL_CTX* ctx = g_llir_ssl.ctx_new(g_llir_ssl.server_method());
    if (!ctx) { llir_set_err("SSL_CTX_new failed"); return NULL; }
    if (g_llir_ssl.ctx_ctrl(
            ctx,
            123 /*SSL_CTRL_SET_MIN_PROTO_VERSION*/,
            0x0303 /*TLS1_2_VERSION*/,
            NULL
        ) <= 0) {
        llir_set_err("failed to enforce TLS 1.2 minimum");
        if (g_llir_ssl.ctx_free) g_llir_ssl.ctx_free(ctx);
        return NULL;
    }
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
    int close_code;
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

LLIR_FN void llir_ws_mark_close(int handle, unsigned int rng, int close_code) {
    if (handle < 0 || handle >= LLIR_MAX_WS) return;
    while (atomic_flag_test_and_set_explicit(&g_llir_ws_lock, memory_order_acquire)) {}
    LlirWsConn* s = &g_llir_ws[handle];
    if (s->open && s->rng == rng) {
        s->eof = 1;
        s->close_code = close_code;
    }
    atomic_flag_clear_explicit(&g_llir_ws_lock, memory_order_release);
}

LLIR_FN int llir_ws_eof(int handle) {
    LlirWsConn c;
    if (!llir_ws_acquire(handle, &c)) return 1;
    int eof = c.eof;
    llir_ws_release(handle, c.rng);
    return eof;
}

LLIR_FN int llir_ws_close_code(int handle) {
    LlirWsConn c;
    if (!llir_ws_acquire(handle, &c)) return -1;
    int close_code = c.close_code;
    llir_ws_release(handle, c.rng);
    return close_code;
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
    LlirWsConn conn = {1, 0, 0, sock, ssl, generation, NULL, 0, -1};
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
            if (pfd.revents & (POLLERR | POLLNVAL)) { llir_ws_mark_eof(handle, c.rng); rc = -1; }
            else if (readable) rc = 1;
            else if (hung_up) { llir_ws_mark_eof(handle, c.rng); rc = -1; }
        }
        else if (pr < 0) { llir_ws_mark_eof(handle, c.rng); rc = -1; }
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
            if (pfd.revents & (POLLERR | POLLNVAL)) { llir_ws_mark_eof(handle, c.rng); rc = -1; }
            else if (readable) rc = 1;
            else if (hung_up) { llir_ws_mark_eof(handle, c.rng); rc = -1; }
        }
        else if (pr < 0) { llir_ws_mark_eof(handle, c.rng); rc = -1; }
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
    if (c.eof) {
        llir_ws_release(handle, c.rng);
        return "";
    }
    llir_ws_io_lock(c.io_lock);
    const char* result = "";
    int close_after = 0;
    int in_frag = 0;
    LlirSB frag_sb;
    frag_sb.data = NULL;
    frag_sb.len = 0;
    frag_sb.cap = 0;
    for (int guard = 0; guard < 1024; guard++) {
        unsigned char hdr[2];
        if (llir_ws_io_read_exact(&c, hdr, 2) != 0) {
            llir_set_err("WebSocket read closed");
            llir_ws_mark_eof(handle, c.rng);
            break;
        }
        int fin = (hdr[0] & 0x80u) != 0;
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
        if (is_control && (!fin || plen > 125u)) {
            llir_set_err("WebSocket control frame exceeds 125 bytes");
            close_after = 1;
            break;
        }
        if (op == 0x09u || op == 0x0Au || op == 0x08u) {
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
            if (op == 0x0Au) {
                continue;
            }

            if (frag_sb.data) { free(frag_sb.data); frag_sb.data = NULL; }
            int close_code = plen >= 2
                ? (((unsigned char)control_buf[0] << 8) | (unsigned char)control_buf[1])
                : (plen == 0 ? 1005 : -1);
            if (plen == 1) llir_set_err("WebSocket close frame has invalid one-byte payload");
            llir_ws_mark_close(handle, c.rng, close_code);
            llir_ws_io_unlock(c.io_lock);
            llir_ws_release(handle, c.rng);
            return "";
        }
        if (op == 0x00u && !in_frag) {
            llir_set_err("WebSocket unexpected continuation frame");
            close_after = 1;
            break;
        }
        if ((op == 0x01u || op == 0x02u) && in_frag) {
            llir_set_err("WebSocket interleaved data frame");
            close_after = 1;
            break;
        }
        const uint64_t ws_max = 16ULL * 1024ULL * 1024ULL;
        if (plen > ws_max || (in_frag && (uint64_t)frag_sb.len > ws_max - plen)) {
            llir_set_err("WebSocket frame too large");
            close_after = 1;
            break;
        }
        if (!in_frag && fin) {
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
        if (!in_frag) {
            llir_sb_init(&frag_sb);
            if (!frag_sb.data) break;
            in_frag = 1;
        }
        if (plen > 0) {
            if (!llir_sb_reserve_append(&frag_sb, (size_t)plen)) {
                close_after = 1;
                break;
            }
            if (llir_ws_io_read_exact(&c, (unsigned char*)(frag_sb.data + frag_sb.len), (size_t)plen) != 0) {
                llir_ws_mark_eof(handle, c.rng);
                break;
            }
            if (masked) {
                for (size_t i = 0; i < (size_t)plen; i++) {
                    frag_sb.data[frag_sb.len + i] =
                        (char)((unsigned char)frag_sb.data[frag_sb.len + i] ^ mask[i & 3u]);
                }
            }
            frag_sb.len += (size_t)plen;
            frag_sb.data[frag_sb.len] = '\0';
        }
        if (fin) {
            result = llir_sb_finish_scratch(&frag_sb);
            frag_sb.data = NULL;
            break;
        }
    }
    if (frag_sb.data) {
        free(frag_sb.data);
        frag_sb.data = NULL;
    }
    llir_ws_io_unlock(c.io_lock);
    if (close_after) llir_ws_close(handle);
    llir_ws_release(handle, c.rng);
    return result;
}


#endif
