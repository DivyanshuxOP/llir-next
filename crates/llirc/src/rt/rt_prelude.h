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

#ifdef LLIR_RT_EXPORT
#define LLIR_FN
#define LLIR_GLOBAL
#ifdef LLIR_RT_FLAT_INC
#include "runtime_fwd.h"
#else
#include "../runtime_fwd.h"
#endif

extern LlirVal llir_result_ok(LlirVal value);
extern LlirVal llir_result_fail(const char* error);
extern LlirVal llir_result_capture(LlirVal value);
extern int llir_result_is_valid(LlirVal result);
extern int llir_result_is_ok(LlirVal result);
extern LlirVal llir_result_value(LlirVal result);
extern const char* llir_result_error(LlirVal result);
extern LlirDynMap* llir_struct_new(uint32_t type_id, size_t field_count, const LlirVal* values, const int* field_tags);
extern LlirVal llir_struct_get(const LlirDynMap* record, uint32_t type_id, size_t field_idx);
extern int llir_struct_set(LlirDynMap* record, uint32_t type_id, size_t field_idx, LlirVal value);
extern void llir_struct_freeze(LlirDynMap* record);
extern int llir_struct_global_assign(LlirDynMap** slot, LlirDynMap* value);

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
extern int llir_str_eq_ct(const char* a, const char* b);
extern void* llir_scratch_alloc(size_t size);
extern char* llir_scratch_strndup(const char* s, size_t n);
extern char* llir_scratch_strdup(const char* s);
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
extern FILE* llir_fs_fopen_safe(const char* path, const char* mode);
extern int llir_fs_exists_safe(const char* path);
extern int llir_fs_mkdir_safe(const char* path);
extern void llir_fs_dir_list_safe(const char* path, void (*emit_cb)(void*, const char*), void* ctx);
extern void llir_http_thread_cleanup(void);
extern const char* llir_tls_get_req_id(void);
extern void llir_args_set(int argc, char** argv);
extern int llir_arg_count(void);
extern int llir_flt_to_int(double v);
extern void llir_str_take_read(const char** var, char** owned_slot, char* read);
extern char* llir_kv_get_owned(const char* key);
extern char* llir_read_file_owned(const char* path);
extern const char* llir_arg_get(int idx);
extern int llir_ws_poll(int handle, int timeout_ms);
extern int llir_ws_eof(int handle);
extern const char* llir_base64_encode(const char* text);
extern const char* llir_base64_decode(const char* encoded);
extern const char* llir_uuid_v4(void);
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
LLIR_FN FILE* llir_fs_fopen_safe(const char* path, const char* mode);
LLIR_FN int llir_fs_exists_safe(const char* path);
LLIR_FN int llir_fs_mkdir_safe(const char* path);
LLIR_FN void llir_fs_dir_list_safe(const char* path, void (*emit_cb)(void*, const char*), void* ctx);
LLIR_FN void llir_http_thread_cleanup(void);
LLIR_FN const char* llir_tls_get_req_id(void);
LLIR_FN void llir_args_set(int argc, char** argv);
LLIR_FN int llir_arg_count(void);
LLIR_FN int llir_flt_to_int(double v);
LLIR_FN void llir_str_take_read(const char** var, char** owned_slot, char* read);
LLIR_FN char* llir_kv_get_owned(const char* key);
LLIR_FN char* llir_read_file_owned(const char* path);
LLIR_FN const char* llir_arg_get(int idx);
LLIR_FN int llir_ws_poll(int handle, int timeout_ms);
LLIR_FN int llir_ws_eof(int handle);
LLIR_FN const char* llir_base64_encode(const char* text);
LLIR_FN const char* llir_base64_decode(const char* encoded);
LLIR_FN void llir_sock_resp_n(int s, int status, const char* ctype, const char* body, size_t body_len);
LLIR_FN void llir_sock_resp(int s, int status, const char* ctype, const char* body);
LLIR_FN void llir_sock_resp_file(int s, const char* path);
LLIR_FN int llir_tls_ev_active(void);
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
