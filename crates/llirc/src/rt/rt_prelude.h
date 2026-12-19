#ifndef LLIR_RT_PRELUDE_H
#define LLIR_RT_PRELUDE_H

#ifndef _POSIX_C_SOURCE
#define _POSIX_C_SOURCE 200809L
#endif
#if defined(__linux__) && !defined(_DEFAULT_SOURCE)
#define _DEFAULT_SOURCE 1
#endif
/* Declare realpath even when compiling standalone output with strict C11. */
#if !defined(_WIN32) && !defined(_XOPEN_SOURCE)
#define _XOPEN_SOURCE 700
#endif
#ifndef _WIN32_WINNT
#define _WIN32_WINNT 0x0601
#endif

#include <ctype.h>
#include <errno.h>
#include <limits.h>
#include <math.h>
#include <stdatomic.h>
#include <stdarg.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

#ifdef LLIR_OS_RUNTIME
#ifdef _WIN32
#include <winsock2.h>
#include <ws2tcpip.h>
#include <windows.h>
#include <direct.h>
#include <signal.h>
typedef HMODULE llir_s3_lib_t;
#else
#include <sys/socket.h>
#include <sys/wait.h>
#ifdef __linux__
#include <sys/random.h>
#endif
#include <netinet/in.h>
#include <netinet/tcp.h>
#include <arpa/inet.h>
#include <dirent.h>
#include <dlfcn.h>
#include <netdb.h>
#include <poll.h>
#include <signal.h>
#include <sys/stat.h>
#include <sys/time.h>
#include <unistd.h>
#include <pthread.h>
typedef void* llir_s3_lib_t;
#endif

/* Platform once primitives block contending workers without a userspace spin. */
#ifdef _WIN32
#define LLIR_ONCE_DEFINE(name, init_fn) \
    static INIT_ONCE name = INIT_ONCE_STATIC_INIT; \
    static BOOL CALLBACK name##_callback(PINIT_ONCE once, PVOID param, PVOID* context) { \
        (void)once; (void)param; (void)context; init_fn(); return TRUE; \
    } \
    static int name##_run(void) { \
        return InitOnceExecuteOnce(&(name), name##_callback, NULL, NULL) ? 1 : 0; \
    }
#else
#define LLIR_ONCE_DEFINE(name, init_fn) \
    static pthread_once_t name = PTHREAD_ONCE_INIT; \
    static int name##_run(void) { \
        return pthread_once(&(name), (init_fn)) == 0 ? 1 : 0; \
    }
#endif
#endif

#if defined(LLIR_RT_LIBRARY)
#if defined(_WIN32)
#define LLIR_FN
#define LLIR_GLOBAL
#else
#define LLIR_FN __attribute__((visibility("hidden")))
#define LLIR_GLOBAL __attribute__((visibility("hidden")))
#endif
#elif defined(LLIR_RT_EXPORT)
#define LLIR_FN
#define LLIR_GLOBAL
#else
#define LLIR_FN static inline
#define LLIR_GLOBAL static
#endif

#if defined(LLIR_RT_EXPORT) || defined(LLIR_RT_LIBRARY)
#ifdef LLIR_RT_FLAT_INC
#include "runtime_fwd.h"
#else
#include "../runtime_fwd.h"
#endif

struct LlirVec {
    int64_t* data;
    size_t len;
    size_t cap;
};

typedef struct LlirMapEntry {
    char* key;
    char* val;
    uint64_t hash;
    struct LlirMapEntry* next;
} LlirMapEntry;

struct LlirMap {
    LlirMapEntry** buckets;
    size_t cap;
    size_t len;
};

struct LlirArr {
    size_t len;
    int* data;
};

enum { LLIR_VEC_TAGGED, LLIR_VEC_I32, LLIR_VEC_I64, LLIR_VEC_F32 };

struct LlirDynVec {
    union {
        LlirVal* items;
        void* packed;
    };
    size_t len;
    size_t cap;
    int storage;
};

typedef struct LlirDynMapEntry {
    char* key;
    LlirVal val;
    uint64_t hash;
    struct LlirDynMapEntry* next;
} LlirDynMapEntry;

struct LlirDynMap {
    LlirDynMapEntry** buckets;
    size_t cap;
    size_t len;
    uint32_t flags;
    uint32_t struct_id;
    size_t struct_field_count;
    int* struct_field_tags;
    unsigned char* struct_field_owned;
};

#define LLIR_DYNMAP_RESULT 0x00000001u
#define LLIR_DYNMAP_STRUCT 0x00000002u
#define LLIR_DYNMAP_STRUCT_FROZEN 0x00000004u

typedef struct LlirHttpRequestExt {
    LlirHttpRequest base;
    uint32_t magic;
    const char* query;
    const char* headers_raw;
    size_t headers_len;
} LlirHttpRequestExt;

#define LLIR_HTTP_EXT_MAGIC 0x4C485251U

typedef struct LlirSB {
    char* data;
    size_t len;
    size_t cap;
} LlirSB;

typedef struct LlirUrlParts {
    int is_tls;
    int port;
    char host[256];
    char path[1024];
} LlirUrlParts;

/* Cross-module internal symbols shared across rt_*.c units */
extern _Thread_local int g_llir_tls_sock;
extern _Thread_local int g_llir_tls_keep_alive;
extern _Thread_local int g_llir_tls_http_status;
extern _Thread_local int g_llir_tls_sql_last_id;
extern _Thread_local int g_llir_tls_sql_changes;
extern _Thread_local void* g_llir_tls_srv_ssl;
extern _Thread_local int (*g_llir_tls_srv_read)(void*, void*, int);
extern _Thread_local int (*g_llir_tls_srv_write)(void*, const void*, int);
extern _Thread_local void (*g_llir_tls_srv_free)(void*);

extern void llir_b64_encode(const unsigned char* in, size_t len, char* out, size_t cap);
extern void* llir_alloc(size_t size);
extern void* llir_realloc(void* ptr, size_t new_size);
extern void* llir_scratch_alloc(size_t size);
extern void llir_set_err(const char* msg);
extern int llir_ascii_strncasecmp(const char* a, const char* b, size_t n);
extern void llir_sb_init(LlirSB* sb);
extern void llir_sb_append_n(LlirSB* sb, const char* s, size_t n);
extern void llir_sb_append(LlirSB* sb, const char* s);
extern void llir_sb_append_json_str(LlirSB* sb, const char* s);
extern const char* llir_sb_finish_scratch(LlirSB* sb);
#define LLIR_JSON_MAX_DEPTH 128
extern const char* llir_json_skip_ws(const char* p);
extern char* llir_json_parse_string(const char** pp);
extern int llir_json_is_delim(char c);
extern int llir_json_skip_value(const char** pp);
extern const char* llir_json_get(const char* json, const char* key);
extern void llir_s3_load_sym(llir_s3_lib_t lib, const char* name, void* dst, size_t sz);
extern LlirHttpRequest* llir_http_make_invalid(void);
extern LlirHttpRequest* llir_http_parse(const char* buf, size_t len);
extern int llir_fs_resolve_safe(const char* path, char* out, size_t out_cap);
extern FILE* llir_fs_fopen_safe(const char* path, const char* mode);
extern int llir_fs_exists_safe(const char* path);
extern int llir_fs_mkdir_safe(const char* path);
extern void llir_fs_dir_list_safe(const char* path, void (*emit_cb)(void*, const char*), void* ctx);
extern void llir_http_thread_cleanup(void);
extern int llir_hdr_is_safe(const char* s);
extern void llir_http_resp_headers_reset(void);
extern void llir_http_resp_headers_append(const char* data, size_t len);
extern void llir_sql_close_worker_read_db(void);
extern const char* llir_exec_argv_status(const char* const* argv, int* out_code);
extern int llir_parse_url(const char* url, LlirUrlParts* out);
extern int llir_private_net_blocked(void);
extern int llir_resolve_validate_host(const char* host, int port, int is_http, char* out_ip, size_t out_ip_cap);
struct sockaddr;
extern int llir_sockaddr_is_private(const struct sockaddr* sa);
extern int llir_host_resolves_private_ipv4(const char* host, int port);
extern int llir_sb_reserve_append(LlirSB* sb, size_t extra);
extern uint64_t llir_monotonic_ms(void);
#else
typedef struct LlirHttpRequest {
    const char* method;
    const char* path;
    const char* body;
    size_t body_len;
    int valid;
} LlirHttpRequest;
typedef struct LlirHttpRequestExt {
    LlirHttpRequest base;
    uint32_t magic;
    const char* query;
    const char* headers_raw;
    size_t headers_len;
} LlirHttpRequestExt;
#define LLIR_HTTP_EXT_MAGIC 0x4C485251U
LLIR_FN int llir_ascii_strncasecmp(const char* a, const char* b, size_t n);
LLIR_FN void llir_sock_close(int s);
LLIR_FN int llir_fs_resolve_safe(const char* path, char* out, size_t out_cap);
LLIR_FN void llir_fs_set_root(const char* root);
LLIR_FN FILE* llir_fs_fopen_safe(const char* path, const char* mode);
LLIR_FN int llir_fs_exists_safe(const char* path);
LLIR_FN int llir_fs_mkdir_safe(const char* path);
LLIR_FN void llir_fs_dir_list_safe(const char* path, void (*emit_cb)(void*, const char*), void* ctx);
LLIR_FN void llir_http_thread_cleanup(void);
LLIR_FN const char* llir_tls_get_req_id(void);
LLIR_FN void llir_args_set(int argc, char** argv);
LLIR_FN int llir_arg_count(void);
LLIR_FN int llir_flt_to_int(double v);
LLIR_FN double llir_fdiv(double a, double b);
LLIR_FN void llir_str_take_read(const char** var, char** owned_slot, char* read);
LLIR_FN int llir_str_word_count(const char* s);
LLIR_FN char* llir_kv_get_owned(const char* key);
LLIR_FN char* llir_read_file_owned(const char* path);
LLIR_FN const char* llir_arg_get(int idx);
LLIR_FN int llir_ws_poll(int handle, int timeout_ms);
LLIR_FN int llir_ws_eof(int handle);
LLIR_FN int llir_ws_close_code(int handle);
LLIR_FN const char* llir_base64_encode(const char* text);
LLIR_FN const char* llir_base64_decode(const char* encoded);
LLIR_FN void llir_sock_resp_n(int s, int status, const char* ctype, const char* body, size_t body_len);
LLIR_FN void llir_sock_resp(int s, int status, const char* ctype, const char* body);
LLIR_FN void llir_resp_headers_reset(void);
LLIR_FN int llir_sock_resp_header(const char* name, const char* value);
LLIR_FN void llir_sock_resp_file(int s, const char* path);
LLIR_FN void llir_sock_resp_file_type(int s, const char* path, const char* ctype);
LLIR_FN void llir_http_resp_headers_reset(void);
LLIR_FN void llir_http_resp_headers_append(const char* data, size_t len);
LLIR_FN const char* llir_http_resp_header(const char* name);
LLIR_FN const char* llir_url_decode_form(const char* src);
LLIR_FN int llir_tls_ev_active(void);
LLIR_FN void llir_sql_close_worker_read_db(void);
LLIR_FN LlirHttpRequest* llir_tls_ev_get_req(void);
LLIR_FN int llir_tls_ev_get_keep_alive(void);
LLIR_FN void llir_sock_serve_set_fast_handler(int (*fast_handler)(int));
LLIR_FN void llir_sock_serve_run_legacy(int listen_sock, void (*worker)(int));
LLIR_FN void llir_sock_serve_run_tls(int listen_sock, void (*worker)(int), void* tls_ctx);
LLIR_FN int llir_ui_win_open(const char* title, int width, int height);
LLIR_FN void llir_ui_run(void);
LLIR_FN const char* llir_uuid_v4(void);
#endif

#endif /* LLIR_RT_PRELUDE_H */
