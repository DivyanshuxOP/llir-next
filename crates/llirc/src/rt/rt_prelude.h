#ifndef LLIR_RT_PRELUDE_H
#define LLIR_RT_PRELUDE_H

#ifndef _POSIX_C_SOURCE
#define _POSIX_C_SOURCE 200809L
#endif
#ifndef _WIN32_WINNT
#define _WIN32_WINNT 0x0601
#endif

#include <ctype.h>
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
#include <netinet/in.h>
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
#endif

#ifdef LLIR_RT_EXPORT
#define LLIR_FN
#define LLIR_GLOBAL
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
    int64_t len;
    int* data;
};

struct LlirDynVec {
    LlirVal* items;
    size_t len;
    size_t cap;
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
};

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

extern void* llir_alloc(size_t size);
extern void* llir_realloc(void* ptr, size_t new_size);
extern void llir_free(void* ptr);
extern void* llir_scratch_alloc(size_t size);
extern char* llir_scratch_strndup(const char* s, size_t n);
extern void llir_scratch_thread_cleanup(void);
extern void llir_set_err(const char* msg);
extern int llir_ascii_strncasecmp(const char* a, const char* b, size_t n);
extern void llir_sb_init(LlirSB* sb);
extern void llir_sb_append_n(LlirSB* sb, const char* s, size_t n);
extern void llir_sb_append(LlirSB* sb, const char* s);
extern void llir_sb_append_json_str(LlirSB* sb, const char* s);
extern const char* llir_sb_finish_scratch(LlirSB* sb);
extern const char* llir_json_get(const char* json, const char* key);
extern void llir_s3_load_sym(llir_s3_lib_t lib, const char* name, void* dst, size_t sz);
extern LlirHttpRequest* llir_http_make_invalid(void);
extern LlirHttpRequest* llir_http_parse(const char* buf, size_t len);
extern LlirVal llir_val_str(const char* s);
extern LlirVal llir_val_flt(double x);
extern LlirVal llir_val_vec(LlirDynVec* dv);
extern int llir_fs_resolve_safe(const char* path, char* out, size_t out_cap);
extern void llir_fs_set_root(const char* root);
#else
#define LLIR_FN static inline
#define LLIR_GLOBAL static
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
LLIR_FN int llir_tls_ev_active(void);
LLIR_FN LlirHttpRequest* llir_tls_ev_get_req(void);
LLIR_FN int llir_tls_ev_get_keep_alive(void);
LLIR_FN void llir_sock_serve_run_legacy(int listen_sock, void (*worker)(int));
LLIR_FN void llir_sock_serve_run_tls(int listen_sock, void (*worker)(int), void* tls_ctx);
#endif

#endif /* LLIR_RT_PRELUDE_H */
