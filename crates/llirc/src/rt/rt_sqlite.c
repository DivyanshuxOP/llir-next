#include "rt_prelude.h"
#ifdef LLIR_OS_RUNTIME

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
    if (!lib) lib = LoadLibraryExA(
        "sqlite3.dll", NULL,
        LOAD_LIBRARY_SEARCH_APPLICATION_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32
    );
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
static _Thread_local sqlite3* llir_sql_worker_write_db;
static _Thread_local char* llir_sql_worker_write_path;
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

#define LLIR_SQL_TX_CAP 16

typedef struct LlirSqlTxSlot {
    sqlite3* db;
    int active;
} LlirSqlTxSlot;

static _Thread_local LlirSqlTxSlot llir_sql_tx_slots[LLIR_SQL_TX_CAP];

static void llir_sql_close_all_txs(void) {
    if (!g_llir_s3.close) return;
    for (int i = 0; i < LLIR_SQL_TX_CAP; i++) {
        if (llir_sql_tx_slots[i].active && llir_sql_tx_slots[i].db) {
            sqlite3* db = llir_sql_tx_slots[i].db;
            if (g_llir_s3.prepare_v2 && g_llir_s3.step && g_llir_s3.finalize) {
                sqlite3_stmt* rb = NULL;
                if (g_llir_s3.prepare_v2(db, "ROLLBACK", -1, &rb, NULL) == 0 && rb) {
                    g_llir_s3.step(rb);
                    g_llir_s3.finalize(rb);
                }
            }
            g_llir_s3.close(db);
        }
        llir_sql_tx_slots[i].db = NULL;
        llir_sql_tx_slots[i].active = 0;
    }
}

static void llir_sql_close_worker_write_db(void) {
    if (llir_sql_worker_write_db && g_llir_s3.close) g_llir_s3.close(llir_sql_worker_write_db);
    free(llir_sql_worker_write_path);
    llir_sql_worker_write_db = NULL;
    llir_sql_worker_write_path = NULL;
}

LLIR_FN void llir_sql_close_worker_read_db(void) {
    llir_sql_close_all_txs();
    llir_sql_clear_worker_stmts();
    llir_sql_close_worker_write_db();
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

LLIR_FN int llir_sql_busy_timeout_ms(void) {
    const char* s = getenv("LLIR_SQLITE_BUSY_TIMEOUT_MS");
    if (!s || s[0] == '\0') s = getenv("WEB_BUSY_TIMEOUT_MS");
    if (s && s[0] >= '0' && s[0] <= '9') {
        long v = strtol(s, NULL, 10);
        if (v >= 100 && v <= 60000) return (int)v;
    }
    return 3000;
}

LLIR_FN void llir_sql_apply_conn_pragmas(sqlite3* db, int read_only) {
    if (!db) return;
    if (g_llir_s3.busy_timeout) {
        g_llir_s3.busy_timeout(db, llir_sql_busy_timeout_ms());
    }
    if (!read_only && g_llir_s3.prepare_v2 && g_llir_s3.step && g_llir_s3.finalize) {
        const char* wal = getenv("WEB_ENABLE_WAL");
        if (wal && strcmp(wal, "1") == 0) {
            sqlite3_stmt* ps = NULL;
            if (g_llir_s3.prepare_v2(db, "PRAGMA synchronous = NORMAL", -1, &ps, NULL) == 0 && ps) {
                g_llir_s3.step(ps);
                g_llir_s3.finalize(ps);
            }
        }
    }
}

LLIR_FN int llir_sql_resolve_db_path(const char* db_path, char* out, size_t out_cap) {
    if (!db_path || db_path[0] == '\0' || !out || out_cap < 16) return 0;
    if (strcmp(db_path, ":memory:") == 0) {
        memcpy(out, ":memory:", 9);
        return 1;
    }
    if (!llir_fs_resolve_safe(db_path, out, out_cap)) {
        llir_set_err("sqlite path outside fs-root");
        return 0;
    }
    return 1;
}

/* Opt in for a stable absolute filesystem path. SQL that needs anything
 * beyond reading main goes through the original fresh-connection path. */
static sqlite3* llir_sql_prepare_worker_read_ex(
    const char* path, const char* query, sqlite3_stmt** stmt, int* out_from_cache, int* out_cacheable
) {
    if (out_from_cache) *out_from_cache = 0;
    if (out_cacheable) *out_cacheable = 0;
    if (!llir_tls_ev_active() || !g_llir_s3.open_v2 || !g_llir_s3.set_authorizer) return NULL;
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
        if (g_llir_s3.busy_timeout) g_llir_s3.busy_timeout(llir_sql_worker_read_db, llir_sql_busy_timeout_ms());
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
    char safe_db[2048];
    if (!llir_sql_resolve_db_path(db_path, safe_db, sizeof(safe_db))) {
        return "[]";
    }
    if (llir_s3_ensure()) {
        sqlite3_stmt* stmt = NULL;
        int from_cache = 0;
        int cacheable = 0;
        sqlite3* db = llir_sql_prepare_worker_read_ex(safe_db, query, &stmt, &from_cache, &cacheable);
        int reused = db != NULL;
        if (!reused) {
            if (g_llir_s3.open(safe_db, &db) != 0) {
                llir_set_err(db && g_llir_s3.errmsg ? g_llir_s3.errmsg(db) : "sqlite open failed");
                if (db) g_llir_s3.close(db);
                return "[]";
            }
            llir_sql_apply_conn_pragmas(db, 0);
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
    const char* argv[] = { tool, "-json", safe_db, eff_q, NULL };
    int code = 0;
    const char* res = llir_exec_argv_status(argv, &code);
    if (code != 0) llir_set_err("sqlite command failed");
    return (res && res[0] != '\0') ? res : "[]";
}

/* Opt-in per-worker reusable write connection for a stable absolute path.
 * Preserves default synchronous=FULL durability unless WEB_ENABLE_WAL=1 is
 * explicitly set, and closes cleanly on worker exit or non-query errors. */
static sqlite3* llir_sql_get_worker_write_db(const char* path) {
    if (!llir_tls_ev_active() || !g_llir_s3.open) return NULL;
    const char* setting = getenv("LLIR_SQL_REUSE_WRITE_DB");
    if (!setting || strcmp(setting, path) != 0) return NULL;
#ifdef _WIN32
    if (!isalpha((unsigned char)path[0]) || path[1] != ':' ||
        (path[2] != '/' && path[2] != 92)) return NULL;
#else
    if (path[0] != '/') return NULL;
#endif
    if (llir_sql_worker_write_path && strcmp(llir_sql_worker_write_path, path) != 0) {
        llir_sql_close_worker_write_db();
    }
    if (!llir_sql_worker_write_db) {
        if (g_llir_s3.open(path, &llir_sql_worker_write_db) != 0 || !llir_sql_worker_write_db) {
            llir_sql_close_worker_write_db();
            return NULL;
        }
        size_t size = strlen(path) + 1;
        llir_sql_worker_write_path = (char*)malloc(size);
        if (!llir_sql_worker_write_path) {
            llir_sql_close_worker_write_db();
            return NULL;
        }
        memcpy(llir_sql_worker_write_path, path, size);
        llir_sql_apply_conn_pragmas(llir_sql_worker_write_db, 0);
    }
    return llir_sql_worker_write_db;
}

LLIR_FN int llir_sql_stmt_params(const char* db_path, const char* query, int nparams, const LlirSqlBind* params) {
    if (!db_path || !query) return 0;
    char safe_db[2048];
    if (!llir_sql_resolve_db_path(db_path, safe_db, sizeof(safe_db))) {
        return -1;
    }
    if (llir_s3_ensure()) {
        sqlite3* db = llir_sql_get_worker_write_db(safe_db);
        int reused = db != NULL;
        if (!reused) {
            if (g_llir_s3.open(safe_db, &db) != 0) {
                llir_set_err(db && g_llir_s3.errmsg ? g_llir_s3.errmsg(db) : "sqlite open failed");
                if (db) g_llir_s3.close(db);
                return -1;
            }
            llir_sql_apply_conn_pragmas(db, 0);
        }
        sqlite3_stmt* stmt = NULL;
        if (g_llir_s3.prepare_v2(db, query, -1, &stmt, NULL) != 0) {
            llir_set_err(g_llir_s3.errmsg ? g_llir_s3.errmsg(db) : "sqlite prepare failed");
            if (!reused) g_llir_s3.close(db);
            return -1;
        }
        if (!llir_s3_bind_params(db, stmt, nparams, params)) {
            g_llir_s3.finalize(stmt);
            if (!reused) g_llir_s3.close(db);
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
        if (reused) {
            /* Close reused connection on unexpected I/O, busy, readonly, or corrupt errors
             * (keep open on benign SQL syntax/constraint codes 1 and 19). */
            if (rc != 101 && rc != 1 && rc != 19) {
                llir_sql_close_worker_write_db();
            }
        } else {
            g_llir_s3.close(db);
        }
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

static sqlite3* llir_sql_tx_get(int tx_id) {
    if (tx_id < 1 || tx_id > LLIR_SQL_TX_CAP) return NULL;
    LlirSqlTxSlot* slot = &llir_sql_tx_slots[tx_id - 1];
    return (slot->active && slot->db) ? slot->db : NULL;
}

static int llir_sql_run_simple(sqlite3* db, const char* sql) {
    if (!db || !sql || !g_llir_s3.prepare_v2 || !g_llir_s3.step || !g_llir_s3.finalize) {
        return -1;
    }
    sqlite3_stmt* stmt = NULL;
    if (g_llir_s3.prepare_v2(db, sql, -1, &stmt, NULL) != 0 || !stmt) {
        return -1;
    }
    int rc = g_llir_s3.step(stmt);
    while (rc == 100) {
        rc = g_llir_s3.step(stmt);
    }
    g_llir_s3.finalize(stmt);
    return (rc == 101) ? 0 : -1;
}

LLIR_FN int llir_sql_tx_begin(const char* db_path) {
    if (!db_path) {
        llir_set_err("sqlite tx begin: null path");
        return 0;
    }
    char safe_db[2048];
    if (!llir_sql_resolve_db_path(db_path, safe_db, sizeof(safe_db))) {
        return 0;
    }
    if (!llir_s3_ensure()) {
        llir_set_err("sqlite library unavailable for transactions");
        return 0;
    }
    int slot_idx = -1;
    for (int i = 0; i < LLIR_SQL_TX_CAP; i++) {
        if (!llir_sql_tx_slots[i].active) {
            slot_idx = i;
            break;
        }
    }
    if (slot_idx < 0) {
        llir_set_err("too many open sqlite transactions");
        return 0;
    }
    sqlite3* db = NULL;
    if (g_llir_s3.open(safe_db, &db) != 0 || !db) {
        llir_set_err(db && g_llir_s3.errmsg ? g_llir_s3.errmsg(db) : "sqlite open failed");
        if (db) g_llir_s3.close(db);
        return 0;
    }
    llir_sql_apply_conn_pragmas(db, 0);
    if (llir_sql_run_simple(db, "BEGIN IMMEDIATE") != 0) {
        llir_set_err(g_llir_s3.errmsg ? g_llir_s3.errmsg(db) : "sqlite BEGIN IMMEDIATE failed");
        g_llir_s3.close(db);
        return 0;
    }
    llir_sql_tx_slots[slot_idx].db = db;
    llir_sql_tx_slots[slot_idx].active = 1;
    return slot_idx + 1;
}

LLIR_FN int llir_sql_tx_exec_params(int tx_id, const char* query, int nparams, const LlirSqlBind* params) {
    sqlite3* db = llir_sql_tx_get(tx_id);
    if (!db || !query) {
        llir_set_err("invalid sqlite transaction handle");
        return -1;
    }
    sqlite3_stmt* stmt = NULL;
    if (g_llir_s3.prepare_v2(db, query, -1, &stmt, NULL) != 0 || !stmt) {
        llir_set_err(g_llir_s3.errmsg ? g_llir_s3.errmsg(db) : "sqlite tx prepare failed");
        return -1;
    }
    if (!llir_s3_bind_params(db, stmt, nparams, params)) {
        g_llir_s3.finalize(stmt);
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
        llir_set_err(g_llir_s3.errmsg ? g_llir_s3.errmsg(db) : "sqlite tx exec failed");
        chg = -1;
    }
    g_llir_s3.finalize(stmt);
    return chg;
}

LLIR_FN const char* llir_sql_tx_query_params(int tx_id, const char* query, int nparams, const LlirSqlBind* params) {
    sqlite3* db = llir_sql_tx_get(tx_id);
    if (!db || !query) {
        llir_set_err("invalid sqlite transaction handle");
        return "[]";
    }
    sqlite3_stmt* stmt = NULL;
    if (g_llir_s3.prepare_v2(db, query, -1, &stmt, NULL) != 0 || !stmt) {
        llir_set_err(g_llir_s3.errmsg ? g_llir_s3.errmsg(db) : "sqlite tx prepare failed");
        return "[]";
    }
    if (!llir_s3_bind_params(db, stmt, nparams, params)) {
        g_llir_s3.finalize(stmt);
        return "[]";
    }
    LlirSB sb;
    llir_sb_init(&sb);
    llir_sb_append_n(&sb, "[", 1);
    int ncols = g_llir_s3.column_count(stmt);
    int first_row = 1;
    int rc;
    while ((rc = g_llir_s3.step(stmt)) == 100) {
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
            if (ctype == 1) {
                snprintf(nbuf, sizeof(nbuf), "%lld", (long long)g_llir_s3.column_int64(stmt, c));
                llir_sb_append(&sb, nbuf);
            } else if (ctype == 2) {
                double fv = g_llir_s3.column_double(stmt, c);
                if (!isfinite(fv)) {
                    llir_sb_append(&sb, "null");
                } else {
                    snprintf(nbuf, sizeof(nbuf), "%.15g", fv);
                    llir_sb_append(&sb, nbuf);
                }
            } else if (ctype == 5) {
                llir_sb_append(&sb, "null");
            } else {
                const unsigned char* txt = g_llir_s3.column_text(stmt, c);
                llir_sb_append_json_str(&sb, txt ? (const char*)txt : "");
            }
        }
        llir_sb_append_n(&sb, "}", 1);
    }
    llir_sb_append_n(&sb, "]", 1);
    if (rc != 101 && rc != 100) {
        llir_set_err(g_llir_s3.errmsg ? g_llir_s3.errmsg(db) : "sqlite tx step error");
    }
    g_llir_tls_sql_changes = g_llir_s3.changes ? g_llir_s3.changes(db) : 0;
    g_llir_tls_sql_last_id = g_llir_s3.last_insert_rowid ? (int)g_llir_s3.last_insert_rowid(db) : 0;
    g_llir_s3.finalize(stmt);
    return llir_sb_finish_scratch(&sb);
}

static int llir_sql_tx_finish(int tx_id, int is_commit) {
    if (tx_id < 1 || tx_id > LLIR_SQL_TX_CAP) {
        llir_set_err("invalid sqlite transaction handle");
        return 0;
    }
    LlirSqlTxSlot* slot = &llir_sql_tx_slots[tx_id - 1];
    if (!slot->active || !slot->db) {
        llir_set_err("invalid sqlite transaction handle");
        return 0;
    }
    sqlite3* db = slot->db;
    int ok = 1;
    if (is_commit) {
        if (llir_sql_run_simple(db, "COMMIT") != 0) {
            llir_set_err(g_llir_s3.errmsg ? g_llir_s3.errmsg(db) : "sqlite COMMIT failed");
            (void)llir_sql_run_simple(db, "ROLLBACK");
            ok = 0;
        }
    } else {
        if (llir_sql_run_simple(db, "ROLLBACK") != 0) {
            llir_set_err(g_llir_s3.errmsg ? g_llir_s3.errmsg(db) : "sqlite ROLLBACK failed");
            ok = 0;
        }
    }
    g_llir_s3.close(db);
    slot->db = NULL;
    slot->active = 0;
    return ok;
}

LLIR_FN int llir_sql_tx_commit(int tx_id) {
    return llir_sql_tx_finish(tx_id, 1);
}

LLIR_FN int llir_sql_tx_rollback(int tx_id) {
    return llir_sql_tx_finish(tx_id, 0);
}
#endif

