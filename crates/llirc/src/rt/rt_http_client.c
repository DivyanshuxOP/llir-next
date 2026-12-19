#include "rt_prelude.h"
#include <errno.h>

#ifdef LLIR_OS_RUNTIME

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

static size_t llir_curl_header_cb(char* ptr, size_t size, size_t nmemb, void* userdata) {
    (void)userdata;
    if (size > 0 && nmemb > SIZE_MAX / size) return 0;
    size_t total = size * nmemb;
    if (ptr && total > 0) {
        llir_http_resp_headers_append(ptr, total);
    }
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
        g_llir_curl.easy_setopt(c, 10001 /*WRITEDATA*/, &sb) != 0 ||
        g_llir_curl.easy_setopt(c, 20079 /*HEADERFUNCTION*/, llir_curl_header_cb) != 0 ||
        g_llir_curl.easy_setopt(c, 10029 /*HEADERDATA*/, NULL) != 0) {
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
        DWORD raw_hdr_bytes = 0;
        g_llir_wh.query_hdrs(req, 22u /*WINHTTP_QUERY_RAW_HEADERS_CRLF*/, NULL, NULL, &raw_hdr_bytes, NULL);
        if (raw_hdr_bytes > 0 && raw_hdr_bytes <= 32768u) {
            wchar_t* wbuf = (wchar_t*)malloc(raw_hdr_bytes + sizeof(wchar_t));
            if (wbuf) {
                if (g_llir_wh.query_hdrs(req, 22u, NULL, wbuf, &raw_hdr_bytes, NULL)) {
                    int n_mb = WideCharToMultiByte(CP_UTF8, 0, wbuf, (int)(raw_hdr_bytes / sizeof(wchar_t)), NULL, 0, NULL, NULL);
                    if (n_mb > 0 && n_mb < 16384) {
                        char* mbuf = (char*)malloc((size_t)n_mb + 1);
                        if (mbuf) {
                            int w = WideCharToMultiByte(CP_UTF8, 0, wbuf, (int)(raw_hdr_bytes / sizeof(wchar_t)), mbuf, n_mb, NULL, NULL);
                            if (w > 0) llir_http_resp_headers_append(mbuf, (size_t)w);
                            free(mbuf);
                        }
                    }
                }
                free(wbuf);
            }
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
    llir_http_resp_headers_reset();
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
#endif
