#ifndef LLIR_RUNTIME_FWD_H
#define LLIR_RUNTIME_FWD_H

#include <stdlib.h>

typedef __SIZE_TYPE__ size_t;
typedef __INT64_TYPE__ int64_t;
typedef __UINT64_TYPE__ uint64_t;
typedef __UINT32_TYPE__ uint32_t;
#ifndef NULL
#define NULL ((void*)0)
#endif

typedef struct LlirArr LlirArr;
#ifndef LLIR_RT_EXPORT
typedef struct LlirVec {
    int64_t* data;
    size_t len;
    size_t cap;
} LlirVec;
#else
typedef struct LlirVec LlirVec;
#endif
typedef struct LlirMap LlirMap;
typedef struct LlirDynVec LlirDynVec;
typedef struct LlirDynMap LlirDynMap;
typedef struct LlirShared LlirShared;

typedef struct LlirHttpRequest {
    const char* method;
    const char* path;
    const char* body;
    size_t body_len;
    int valid;
} LlirHttpRequest;

typedef enum LlirValTag {
    LLIR_VAL_NIL = 0,
    LLIR_VAL_INT = 1,
    LLIR_VAL_FLT = 2,
    LLIR_VAL_STR = 3,
    LLIR_VAL_VEC = 4,
    LLIR_VAL_MAP = 5,
    LLIR_VAL_SHARED = 6,
    LLIR_VAL_WEAK = 7,
    LLIR_VAL_CHAN = 8,
    LLIR_VAL_MUTEX = 9,
    LLIR_VAL_FFI_LIB = 10,
    LLIR_VAL_FFI_FN = 11,
    LLIR_VAL_SDL_WIN = 12
} LlirValTag;

typedef struct LlirVal {
    LlirValTag tag;
    union {
        int64_t i;
        double f;
        char* s;
        LlirDynVec* v;
        LlirDynMap* m;
        LlirShared* sh;
    };
} LlirVal;
_Static_assert(sizeof(LlirVal) == 16U, "LlirVal must remain 16 bytes");

typedef struct LlirSqlBind {
    int kind;
    int64_t i;
    double f;
    const char* s;
} LlirSqlBind;

typedef void (*LlirUiCallback)(int widget_id);

#define LLIR_UI_LABEL  1
#define LLIR_UI_INPUT  2
#define LLIR_UI_TEXT   3
#define LLIR_UI_BUTTON 4
#define LLIR_UI_CHECK  5
#define LLIR_UI_LIST   6

extern void llir_scratch_reset(void);
extern void llir_scratch_thread_cleanup(void);
extern char* llir_scratch_strndup(const char* s, size_t n);
extern char* llir_scratch_strdup(const char* s);
extern void llir_req_arena_enter(void);
extern void llir_req_arena_reset(void);
extern void llir_req_arena_leave(void);
extern void llir_cleanup(void);
extern void llir_free(void* ptr);
extern void llir_str_assign(const char** var, char** owned_slot, const char* val);
extern void llir_str_take_read(const char** var, char** owned_slot, char* read);

extern size_t llir_str_len(const char* s);
extern char* llir_str_concat(const char* a, const char* b);
extern char* llir_str_concat_many(size_t count, const char* const* parts);
extern int llir_str_eq(const char* a, const char* b);
extern int llir_str_eq_ct(const char* a, const char* b);
extern int llir_str_contains(const char* haystack, const char* needle);
extern char* llir_int_to_str(int val);
extern const char* llir_flt_to_str(double v);
extern int llir_str_to_int(const char* s);
extern double llir_str_to_flt(const char* s);
extern int llir_round_int(double v);
extern int llir_flt_to_int(double v);
extern double llir_round_digits(double v, int digits);
extern const char* llir_str_sub(const char* s, int start, int len);
extern int llir_str_idx(const char* s, const char* needle);
extern int llir_str_starts(const char* s, const char* prefix);
extern int llir_byte_at(const char* s, int idx);
extern char* llir_chr(int code);
extern int llir_sb_new(void);
extern int llir_sb_push(int handle, const char* s);
extern char* llir_sb_str(int handle);
extern int llir_sb_len(int handle);
extern int llir_sb_free(int handle);
extern int llir_str_ends(const char* s, const char* suffix);
extern const char* llir_str_trim(const char* s);
extern const char* llir_str_lower(const char* s);
extern const char* llir_str_upper(const char* s);
extern const char* llir_str_replace(const char* s, const char* old_s, const char* new_s);
extern const char* llir_url_encode(const char* src);
extern const char* llir_url_decode_form(const char* src);
extern LlirDynVec* llir_str_split(const char* s, const char* sep);
extern int llir_str_word_count(const char* s);
extern LlirDynVec* llir_str_words(const char* s);
extern const char* llir_str_join(const LlirDynVec* dv, const char* sep);

extern LlirVec* llir_vec_new(void);
extern int llir_vec_push(LlirVec* v, int64_t val);
#ifndef LLIR_RT_EXPORT
static inline int64_t llir_vec_get(const LlirVec* v, size_t idx) {
    return (v && idx < v->len) ? v->data[idx] : 0;
}
static inline int llir_vec_set(LlirVec* v, size_t idx, int64_t val) {
    if (!v || idx >= v->len) return 0;
    v->data[idx] = val;
    return 1;
}
static inline size_t llir_vec_len(const LlirVec* v) {
    return v ? v->len : 0;
}
#else
extern int64_t llir_vec_get(const LlirVec* v, size_t idx);
extern int llir_vec_set(LlirVec* v, size_t idx, int64_t val);
extern size_t llir_vec_len(const LlirVec* v);
#endif

extern LlirMap* llir_map_new(void);
extern int llir_map_set(LlirMap* m, const char* key, const char* val);
extern const char* llir_map_get_safe(const LlirMap* m, const char* key);
extern int llir_map_del(LlirMap* m, const char* key);
extern int llir_map_has(const LlirMap* m, const char* key);
extern LlirDynVec* llir_map_keys(const LlirMap* m);

extern LlirVal llir_val_nil(void);
extern LlirVal llir_val_int(int64_t x);
extern LlirVal llir_val_flt(double x);
extern LlirVal llir_val_str(const char* s);
extern LlirVal llir_val_vec(LlirDynVec* dv);
extern LlirVal llir_val_map(LlirDynMap* dm);
extern const char* llir_val_to_str(LlirVal v);
extern int llir_val_to_int(LlirVal v);
extern int llir_val_len(LlirVal v);
extern double llir_val_to_flt(LlirVal v);
extern LlirVal llir_val_get_path(LlirVal cur, const char* path);

extern LlirDynVec* llir_dynvec_new(void);
extern LlirDynVec* llir_dynvec_of(int count, ...);
extern int llir_dynvec_push(LlirDynVec* dv, LlirVal val);
extern LlirVal llir_dynvec_get(const LlirDynVec* dv, size_t idx);
extern int llir_dynvec_set(LlirDynVec* dv, size_t idx, LlirVal val);
extern size_t llir_dynvec_len(const LlirDynVec* dv);

extern LlirDynMap* llir_dynmap_new(void);
extern LlirDynMap* llir_dynmap_of(int pairs, ...);
extern int llir_dynmap_set(LlirDynMap* dm, const char* key, LlirVal val);
extern LlirVal llir_dynmap_get(const LlirDynMap* dm, const char* key);
extern int llir_dynmap_has(const LlirDynMap* dm, const char* key);
extern int llir_dynmap_del(LlirDynMap* dm, const char* key);
extern LlirDynVec* llir_dynmap_keys(const LlirDynMap* dm);
extern LlirVal llir_result_ok(LlirVal value);
extern LlirVal llir_result_fail(const char* error);
extern LlirVal llir_result_capture(LlirVal value);
extern int llir_result_is_valid(LlirVal result);
extern int llir_result_is_ok(LlirVal result);
extern LlirVal llir_result_value(LlirVal result);
extern const char* llir_result_error(LlirVal result);
extern LlirVal llir_result_unwrap_or(LlirVal result, LlirVal fallback);
extern LlirVal llir_result_leave_loop_arena(LlirVal result);
extern LlirVal llir_shared_new(LlirVal value);
extern LlirVal llir_shared_clone(LlirVal handle);
extern LlirVal llir_shared_weak(LlirVal handle);
extern LlirVal llir_shared_upgrade(LlirVal weak_handle);
extern LlirVal llir_shared_get(LlirVal handle);
extern int llir_shared_drop(LlirVal handle);
extern LlirVal llir_mutex_new(void);
extern int llir_mutex_lock(LlirVal handle);
extern int llir_mutex_unlock(LlirVal handle);
extern int llir_mutex_drop(LlirVal handle);
extern LlirVal llir_chan_new(int cap);
extern LlirVal llir_chan_send(LlirVal handle, LlirVal value);
extern LlirVal llir_chan_recv(LlirVal handle);
extern int llir_chan_close(LlirVal handle);
extern int llir_chan_drop(LlirVal handle);
extern LlirVal llir_ffi_open(const char* path);
extern LlirVal llir_ffi_sym(LlirVal lib, const char* name);
extern LlirVal llir_ffi_call0(LlirVal fn_handle);
extern LlirVal llir_ffi_call1(LlirVal fn_handle, LlirVal a1);
extern LlirVal llir_ffi_call2(LlirVal fn_handle, LlirVal a1, LlirVal a2);
extern int llir_ffi_close(LlirVal lib);
extern LlirVal llir_sdl_open(const char* title, int width, int height);
extern int llir_sdl_poll_quit(LlirVal handle);
extern int llir_sdl_clear(LlirVal handle, int r, int g, int b);
extern int llir_sdl_rect(LlirVal handle, int x, int y, int w, int h, int r, int g, int b);
extern int llir_sdl_present(LlirVal handle);
extern int llir_sdl_close(LlirVal handle);
extern int llir_sdl_text(LlirVal handle, const char* text, int x, int y, int r, int g, int b);
extern int llir_sdl_set_vsync(LlirVal handle, int mode);
extern int llir_sdl_mouse_x(LlirVal handle);
extern int llir_sdl_mouse_y(LlirVal handle);
extern int llir_sdl_wheel(LlirVal handle);
extern const char* llir_sdl_edit(LlirVal handle, const char* value, int limit);
extern int llir_sdl_mouse_down(LlirVal handle);
extern int llir_sdl_key_down(LlirVal handle, int scancode);
extern LlirDynMap* llir_struct_new(uint32_t type_id, size_t field_count, const LlirVal* values, const int* field_tags);
extern LlirVal llir_struct_get(const LlirDynMap* record, uint32_t type_id, size_t field_idx);
extern int llir_struct_set(LlirDynMap* record, uint32_t type_id, size_t field_idx, LlirVal value);
extern void llir_struct_freeze(LlirDynMap* record);
extern int llir_struct_global_assign(LlirDynMap** slot, LlirDynMap* value);

extern const char* llir_json_get_safe(const char* json, const char* key);
extern LlirVal llir_json_decode(const char* json);
extern const char* llir_json_encode_val(LlirVal v);
extern const char* llir_json_encode_map(const LlirMap* m);
extern const char* llir_json_encode_vec(const LlirVec* v);

#ifndef LLIR_RT_EXPORT
static inline int llir_i32_from_u32_inline(uint32_t value) {
    return value <= 0x7fffffffU
        ? (int)value
        : ((-0x7fffffff - 1) + (int)(value - 0x80000000U));
}
static inline int llir_add(int a, int b) {
    return llir_i32_from_u32_inline((uint32_t)a + (uint32_t)b);
}
static inline int llir_sub(int a, int b) {
    return llir_i32_from_u32_inline((uint32_t)a - (uint32_t)b);
}
static inline int llir_mul(int a, int b) {
    return llir_i32_from_u32_inline((uint32_t)a * (uint32_t)b);
}
static inline int llir_div(int a, int b) {
    if (b == 0 || (a == (-0x7fffffff - 1) && b == -1)) {
        abort();
    }
    return a / b;
}
static inline double llir_fdiv(double a, double b) {
    return b != 0.0 ? a / b : 0.0;
}
static inline int llir_mod(int a, int b) {
    if (b == 0 || (a == (-0x7fffffff - 1) && b == -1)) {
        abort();
    }
    return a % b;
}
#else
extern int llir_add(int a, int b);
extern int llir_sub(int a, int b);
extern int llir_mul(int a, int b);
extern int llir_div(int a, int b);
extern double llir_fdiv(double a, double b);
extern int llir_mod(int a, int b);
#endif

extern LlirArr* llir_arr_new(int size);
extern void llir_arr_put(LlirArr* arr, int idx, int val);
extern int llir_arr_get(const LlirArr* arr, int idx);

extern void llir_kv_set(const char* key, const char* val);
extern const char* llir_kv_get(const char* key);
extern const char* llir_read_file_str(const char* path);
extern char* llir_kv_get_owned(const char* key);
extern char* llir_read_file_owned(const char* path);
extern void llir_write_file_str(const char* path, const char* content);
extern void llir_append_file_str(const char* path, const char* content);
extern int llir_file_exists(const char* path);
extern LlirVal llir_file_sum_ints(const char* path);
extern int llir_mkdir(const char* path);
extern LlirDynVec* llir_dir_list(const char* path);

extern const char* llir_sha256_hex(const char* data);
extern const char* llir_hmac_sha256_hex(const char* key, const char* data);
extern const char* llir_base64_encode(const char* text);
extern const char* llir_base64_decode(const char* encoded);
extern const char* llir_uuid_v4(void);

extern void llir_print_str(const char* s);
extern void llir_print_int(int v);
extern void llir_print_flt(double v);

extern int llir_time_epoch(void);
extern int llir_time_parse(const char* s, const char* fmt);
extern const char* llir_time_fmt(int epoch, const char* fmt, const char* tz);
extern const char* llir_err_get(void);
extern void llir_err_clr(void);

extern void llir_tls_set_req(LlirHttpRequest* req, int client_sock);
extern void llir_tls_set_keep_alive(int ka);
extern void llir_sec_log(const char* tag, const char* detail);
extern LlirHttpRequest* llir_tls_get_req(void);
extern int llir_tls_get_sock(void);
extern void llir_resp_headers_reset(void);
extern const char* llir_req_method_safe(LlirHttpRequest* r);
extern const char* llir_req_path_safe(LlirHttpRequest* r);
extern const char* llir_req_body_safe(LlirHttpRequest* r);
extern int llir_hex_val(char c);
extern const char* llir_req_query(LlirHttpRequest* r, const char* key);
extern const char* llir_req_header(LlirHttpRequest* r, const char* name);
extern const char* llir_tls_get_req_id(void);
extern void llir_args_set(int argc, char** argv);
extern int llir_arg_count(void);
extern const char* llir_arg_get(int idx);
extern int llir_route_match(LlirHttpRequest* r, const char* method, const char* pattern);
extern const char* llir_route_param(const char* name);

extern void llir_net_init(void);
extern void llir_sleep(int ms);
extern void llir_sock_close(int s);
extern int llir_sock_create(void);
extern void llir_sock_bind(int sock, const char* ip, int port);
extern int llir_sock_serve_bind(const char* ip, int port);
typedef void (*LlirServeWorker)(int client_sock);
typedef int (*LlirServeFastHandler)(int);
extern void llir_sock_serve_set_fast_handler(LlirServeFastHandler fast_handler);
extern void llir_sock_serve_run(int listen_sock, LlirServeWorker worker);
extern void* llir_tls_srv_bind(const char* cert_path, const char* key_path);
extern int llir_tls_srv_accept(void* ctx, int sock);
extern void llir_tls_srv_ctx_free(void* ctx);
extern void llir_sock_listen(int sock);
extern int llir_sock_accept(int sock);
extern void llir_sock_write(int s, const char* data);
typedef struct LlirConnBuf {
    char leftover[16384];
    size_t leftover_len;
    int keep_alive;
} LlirConnBuf;
extern void llir_sock_resp(int s, int status, const char* ctype, const char* body);
extern void llir_sock_resp_n(int s, int status, const char* ctype, const char* body, size_t body_len);
extern int llir_sock_resp_header(const char* name, const char* value);
extern void llir_sock_resp_file(int s, const char* path);
extern void llir_sock_resp_file_type(int s, const char* path, const char* ctype);
extern const char* llir_http_resp_header(const char* name);
extern LlirHttpRequest* llir_sock_read_req(int s);
extern LlirHttpRequest* llir_sock_read_req_ka(int s, LlirConnBuf* cbuf);

extern const char* llir_env_get(const char* name, const char* fallback);
extern const char* llir_sh_exec_line(const char* cmd);
extern const char* llir_sh_exec_argv(int argc, const char* const* argv);
extern const char* llir_http_exec(const char* method, const char* url, const char* body);
extern const char* llir_http_exec_ex(const char* method, const char* url, const char* body, const LlirMap* hmap, const LlirDynMap* dhmap, const char* raw_hdr);
extern int llir_http_status(void);

extern int llir_ws_connect(const char* url);
extern int llir_ws_send(int handle, const char* msg);
extern const char* llir_ws_recv(int handle);
extern void llir_ws_close(int handle);
extern int llir_ws_eof(int handle);
extern int llir_ws_close_code(int handle);

extern int llir_rx_match(const char* pat, const char* s);
extern LlirDynVec* llir_rx_find(const char* pat, const char* s);
extern const char* llir_rx_rep(const char* pat, const char* s, const char* repl);
extern LlirDynVec* llir_csv_decode(const char* s);
extern const char* llir_csv_encode(const LlirDynVec* rows);

extern int llir_gpu_available(void);
extern const char* llir_gpu_info(void);
extern LlirDynVec* llir_gpu_vec_op(const LlirDynVec* a, const LlirDynVec* b, int op);
extern double llir_gpu_dot(const LlirDynVec* a, const LlirDynVec* b);
extern LlirDynVec* llir_gpu_matmul(const LlirDynVec* a, const LlirDynVec* b, int m, int k, int n);
extern LlirDynVec* llir_gpu_kernel(const char* cl_src, const char* fn_name, const LlirDynVec* a, const LlirDynVec* b);

extern LlirSqlBind llir_sql_bind_str(const char* s);
extern LlirSqlBind llir_sql_bind_int(int64_t i);
extern LlirSqlBind llir_sql_bind_flt(double f);
extern LlirSqlBind llir_sql_bind_val(LlirVal v);
extern const char* llir_sql_exec(const char* db_path, const char* query);
extern const char* llir_sql_exec_params(const char* db_path, const char* query, int nparams, const LlirSqlBind* params);
extern int llir_sql_stmt_params(const char* db_path, const char* query, int nparams, const LlirSqlBind* params);
extern int llir_sql_last_id(void);
extern int llir_sql_tx_begin(const char* db_path);
extern int llir_sql_tx_exec_params(int tx_id, const char* query, int nparams, const LlirSqlBind* params);
extern const char* llir_sql_tx_query_params(int tx_id, const char* query, int nparams, const LlirSqlBind* params);
extern int llir_sql_tx_commit(int tx_id);
extern int llir_sql_tx_rollback(int tx_id);

extern void llir_win_msg(const char* title, const char* body);
extern void llir_win_create(const char* title, int width, int height);
extern int llir_ui_win_open(const char* title, int width, int height);
extern int llir_ui_ctrl(int kind, const char* text, int x, int y, int w, int h, LlirUiCallback cb);
extern void llir_ui_run(void);
extern const char* llir_ui_get_text(int idx);
extern void llir_ui_set_text(int idx, const char* s);
extern void llir_ui_list_add(int idx, const char* s);
extern void llir_fs_set_root(const char* root);
extern int llir_ws_poll(int handle, int timeout_ms);
extern int llir_tls_ev_active(void);
extern LlirHttpRequest* llir_tls_ev_get_req(void);
extern int llir_tls_ev_get_keep_alive(void);
extern void llir_sock_serve_run_legacy(int listen_sock, void (*worker)(int));
extern void llir_sock_serve_run_tls(int listen_sock, void (*worker)(int), void* tls_ctx);
extern void llir_ui_clear(int idx);
extern void llir_ui_enable(int idx, int enabled);
extern int llir_ui_checked(int idx);

extern void llir_thread_spawn(void (*fn)(void));
extern void llir_wait_threads(void);
extern void llir_exit_cleanup(int last_sock, int client_sock);

#if defined(__GNUC__) || defined(__clang__)
static inline __attribute__((unused)) size_t llir_clamp_idx(int i) { return i >= 0 ? (size_t)i : 0; }
#else
static inline size_t llir_clamp_idx(int i) { return i >= 0 ? (size_t)i : 0; }
#endif

#endif /* LLIR_RUNTIME_FWD_H */
