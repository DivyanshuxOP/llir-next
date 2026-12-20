#include "rt_prelude.h"

/* =========================================================================
 * 5. Lightweight JSON Extractor (llir_json_get)
 * ========================================================================= */

LLIR_FN const char* llir_json_skip_ws(const char* p) {
    while (*p == ' ' || *p == '\t' || *p == '\n' || *p == '\r') {
        p++;
    }
    return p;
}

LLIR_FN char* llir_json_parse_string(const char** pp) {
    const char* p = *pp;
    if (*p != '"') {
        return NULL;
    }
    p++;

    const char* scan = p;
    size_t max_bytes = 0;
    while (*scan != '\0' && *scan != '"') {
        if (*scan == '\\') {
            scan++;
            if (*scan == '\0') {
                return NULL;
            }
            if (*scan == 'u') {
                for (int i = 1; i <= 4; i++) {
                    if (llir_hex_val(scan[i]) < 0) {
                        return NULL;
                    }
                }
                scan += 5;
                max_bytes += 3;
                continue;
            }
            scan++;
            max_bytes += 1;
        } else {
            if ((unsigned char)*scan < 0x20) {
                return NULL;
            }
            scan++;
            max_bytes += 1;
        }
    }
    if (*scan != '"') {
        return NULL;
    }

    char* out = (char*)llir_scratch_alloc(max_bytes + 1);
    if (!out) {
        return NULL;
    }

    size_t wi = 0;
    while (p < scan) {
        if (*p == '\\') {
            p++;
            switch (*p) {
                case '"':  out[wi++] = '"';  p++; break;
                case '\\': out[wi++] = '\\'; p++; break;
                case '/':  out[wi++] = '/';  p++; break;
                case 'b':  out[wi++] = '\b'; p++; break;
                case 'f':  out[wi++] = '\f'; p++; break;
                case 'n':  out[wi++] = '\n'; p++; break;
                case 'r':  out[wi++] = '\r'; p++; break;
                case 't':  out[wi++] = '\t'; p++; break;
                case 'u': {
                    unsigned int cp = (unsigned int)(
                        (llir_hex_val(p[1]) << 12) |
                        (llir_hex_val(p[2]) << 8)  |
                        (llir_hex_val(p[3]) << 4)  |
                        llir_hex_val(p[4])
                    );
                    p += 5;
                    if (cp <= 0x7F) {
                        out[wi++] = (char)cp;
                    } else if (cp <= 0x7FF) {
                        out[wi++] = (char)(0xC0 | (cp >> 6));
                        out[wi++] = (char)(0x80 | (cp & 0x3F));
                    } else {
                        out[wi++] = (char)(0xE0 | (cp >> 12));
                        out[wi++] = (char)(0x80 | ((cp >> 6) & 0x3F));
                        out[wi++] = (char)(0x80 | (cp & 0x3F));
                    }
                    break;
                }
                default:
                    return NULL;
            }
        } else {
            out[wi++] = *p++;
        }
    }
    out[wi] = '\0';
    *pp = scan + 1;
    return out;
}

LLIR_FN int llir_json_skip_string(const char** pp) {
    const char* p = *pp;
    if (*p != '"') {
        return 0;
    }
    p++;
    while (*p != '\0' && *p != '"') {
        if (*p == '\\') {
            p++;
            if (*p == '\0') {
                return 0;
            }
            if (*p == 'u') {
                for (int i = 1; i <= 4; i++) {
                    if (llir_hex_val(p[i]) < 0) {
                        return 0;
                    }
                }
                p += 5;
                continue;
            }
        } else if ((unsigned char)*p < 0x20) {
            return 0;
        }
        p++;
    }
    if (*p != '"') {
        return 0;
    }
    *pp = p + 1;
    return 1;
}

LLIR_FN int llir_json_is_delim(char c) {
    return c == ',' || c == '}' || c == ']' ||
           c == ' ' || c == '\t' || c == '\n' || c == '\r';
}

LLIR_FN int llir_json_skip_value(const char** pp) {
    const char* p = llir_json_skip_ws(*pp);
    if (*p == '\0') {
        return 0;
    }

    if (*p == '"') {
        if (!llir_json_skip_string(&p)) {
            return 0;
        }
        *pp = p;
        return 1;
    }

    if (*p == '{' || *p == '[') {
        char stack[LLIR_JSON_MAX_DEPTH];
        int sp = 0;
        stack[sp++] = (*p == '{') ? '}' : ']';
        p++;

        while (sp > 0) {
            if (*p == '\0') {
                return 0;
            }
            if (*p == '"') {
                if (!llir_json_skip_string(&p)) {
                    return 0;
                }
                continue;
            }
            if (*p == '{' || *p == '[') {
                if (sp >= LLIR_JSON_MAX_DEPTH) {
                    return 0;
                }
                stack[sp++] = (*p == '{') ? '}' : ']';
                p++;
                continue;
            }
            if (*p == '}' || *p == ']') {
                if (*p != stack[sp - 1]) {
                    return 0;
                }
                sp--;
                p++;
                continue;
            }
            p++;
        }
        *pp = p;
        return 1;
    }

    if (*p == '-' || (*p >= '0' && *p <= '9')) {
        if (*p == '-') {
            p++;
            if (*p < '0' || *p > '9') {
                return 0;
            }
        }
        while (*p >= '0' && *p <= '9') p++;
        if (*p == '.') {
            p++;
            if (*p < '0' || *p > '9') return 0;
            while (*p >= '0' && *p <= '9') p++;
        }
        if (*p == 'e' || *p == 'E') {
            p++;
            if (*p == '+' || *p == '-') p++;
            if (*p < '0' || *p > '9') return 0;
            while (*p >= '0' && *p <= '9') p++;
        }
        if (*p != '\0' && !llir_json_is_delim(*p)) {
            return 0;
        }
        *pp = p;
        return 1;
    }

    if (strncmp(p, "true", 4) == 0 && (p[4] == '\0' || llir_json_is_delim(p[4]))) {
        *pp = p + 4;
        return 1;
    }
    if (strncmp(p, "false", 5) == 0 && (p[5] == '\0' || llir_json_is_delim(p[5]))) {
        *pp = p + 5;
        return 1;
    }
    if (strncmp(p, "null", 4) == 0 && (p[4] == '\0' || llir_json_is_delim(p[4]))) {
        *pp = p + 4;
        return 1;
    }

    return 0;
}

LLIR_FN const char* llir_json_extract_value(const char* p) {
    p = llir_json_skip_ws(p);
    if (*p == '\0') {
        return NULL;
    }
    if (*p == '"') {
        const char* cur = p;
        return llir_json_parse_string(&cur);
    }
    const char* start = p;
    const char* end = p;
    if (!llir_json_skip_value(&end)) {
        return NULL;
    }
    if (end <= start) {
        return NULL;
    }
    return llir_scratch_strndup(start, (size_t)(end - start));
}

static int llir_json_match_key(const char** pp, const char* kpos, size_t seg_len, int* out_match) {
    const char* p = *pp;
    if (*p != '"') {
        return 0;
    }
    p++;
    const char* scan = p;
    while (*scan != '\0' && *scan != '"') {
        if (*scan == '\\') {
            char* field_name = llir_json_parse_string(pp);
            if (!field_name) {
                return 0;
            }
            *out_match = (strlen(field_name) == seg_len &&
                          memcmp(field_name, kpos, seg_len) == 0);
            return 1;
        }
        if ((unsigned char)*scan < 0x20) {
            return 0;
        }
        scan++;
    }
    if (*scan != '"') {
        return 0;
    }
    size_t flen = (size_t)(scan - p);
    *out_match = (flen == seg_len && memcmp(p, kpos, seg_len) == 0);
    *pp = scan + 1;
    return 1;
}

LLIR_FN const char* llir_json_get(const char* json, const char* key) {
    if (!json || !key || key[0] == '\0') {
        return NULL;
    }

    const char* obj = llir_json_skip_ws(json);
    const char* kpos = key;

    for (int depth = 0; depth < LLIR_JSON_MAX_DEPTH; depth++) {
        const char* dot = strchr(kpos, '.');
        size_t seg_len = dot ? (size_t)(dot - kpos) : strlen(kpos);
        if (seg_len == 0) {
            return NULL;
        }

        obj = llir_json_skip_ws(obj);
        if (*obj != '{') {
            return NULL;
        }
        obj++;
        obj = llir_json_skip_ws(obj);

        if (*obj == '}') {
            return NULL;
        }

        int found_next = 0;
        while (*obj != '\0') {
            obj = llir_json_skip_ws(obj);
            if (*obj != '"') {
                return NULL;
            }
            int key_match = 0;
            if (!llir_json_match_key(&obj, kpos, seg_len, &key_match)) {
                return NULL;
            }

            obj = llir_json_skip_ws(obj);
            if (*obj != ':') {
                return NULL;
            }
            obj++;
            obj = llir_json_skip_ws(obj);
            if (*obj == '\0') {
                return NULL;
            }

            if (key_match) {
                if (!dot) {
                    const char* val_end = obj;
                    const char* extracted = llir_json_extract_value(obj);
                    if (!extracted) {
                        return NULL;
                    }
                    if (!llir_json_skip_value(&val_end)) {
                        return NULL;
                    }
                    val_end = llir_json_skip_ws(val_end);
                    if (*val_end != ',' && *val_end != '}') {
                        return NULL;
                    }
                    return extracted;
                }
                kpos = dot + 1;
                found_next = 1;
                break;
            }

            if (!llir_json_skip_value(&obj)) {
                return NULL;
            }
            obj = llir_json_skip_ws(obj);
            if (*obj == ',') {
                obj++;
                continue;
            }
            if (*obj == '}') {
                return NULL;
            }
            return NULL;
        }

        if (!found_next) {
            return NULL;
        }
    }

    return NULL;
}


/* =========================================================================
 * 7. Safe Arithmetic, Bounds-Checked Arrays, KV/File I/O
 * ========================================================================= */

/* Map modulo-2^32 results without an out-of-range unsigned-to-signed cast. */

LLIR_FN const char* llir_json_get_safe(const char* json, const char* key) {
    const char* res = llir_json_get(json, key);
    return res ? res : "";
}


/* JSON Encoder/Decoder & Dynamic Collection/String Helpers */

LLIR_GLOBAL _Thread_local int g_llir_json_encode_failed = 0;

#ifndef LLIR_RT_EXPORT
typedef struct LlirSB {
    char* data;
    size_t len;
    size_t cap;
} LlirSB;
#endif

LLIR_FN void llir_sb_init(LlirSB* sb) {
    sb->cap = 256;
    sb->len = 0;
    sb->data = (char*)malloc(sb->cap);
    if (sb->data) sb->data[0] = '\0';
}

LLIR_FN void llir_sb_append_n(LlirSB* sb, const char* s, size_t n) {
    if (!sb->data || !s || n == 0) return;
    if (n > SIZE_MAX - sb->len - 1) return;
    size_t needed = sb->len + n + 1;
    if (needed > sb->cap) {
        size_t ncap = (needed <= SIZE_MAX / 2) ? (needed * 2) : needed;
        if (ncap < sb->cap * 2 && sb->cap <= SIZE_MAX / 2) ncap = sb->cap * 2;
        if (ncap < needed) ncap = needed;
        char* nb = (char*)realloc(sb->data, ncap);
        if (!nb) return;
        sb->data = nb;
        sb->cap = ncap;
    }
    memcpy(sb->data + sb->len, s, n);
    sb->len += n;
    sb->data[sb->len] = '\0';
}

LLIR_FN void llir_sb_append(LlirSB* sb, const char* s) {
    if (s) llir_sb_append_n(sb, s, strlen(s));
}

LLIR_FN void llir_sb_append_json_str(LlirSB* sb, const char* s) {
    llir_sb_append_n(sb, "\"", 1);
    if (s) {
        const unsigned char* run = (const unsigned char*)s;
        const unsigned char* p = run;
        while (*p) {
            unsigned char c = *p;
            if (c >= 0x20 && c != '"' && c != '\\') {
                p++;
                continue;
            }

            if (p > run) llir_sb_append_n(sb, (const char*)run, (size_t)(p - run));
            switch (c) {
                case '"':  llir_sb_append_n(sb, "\\\"", 2); break;
                case '\\': llir_sb_append_n(sb, "\\\\", 2); break;
                case '\b': llir_sb_append_n(sb, "\\b", 2); break;
                case '\f': llir_sb_append_n(sb, "\\f", 2); break;
                case '\n': llir_sb_append_n(sb, "\\n", 2); break;
                case '\r': llir_sb_append_n(sb, "\\r", 2); break;
                case '\t': llir_sb_append_n(sb, "\\t", 2); break;
                default: {
                    static const char hex[] = "0123456789abcdef";
                    char esc[6] = {'\\', 'u', '0', '0', hex[c >> 4], hex[c & 0x0f]};
                    llir_sb_append_n(sb, esc, sizeof(esc));
                    break;
                }
            }
            p++;
            run = p;
        }
        if (p > run) llir_sb_append_n(sb, (const char*)run, (size_t)(p - run));
    }
    llir_sb_append_n(sb, "\"", 1);
}

LLIR_FN void llir_sb_encode_val(LlirSB* sb, LlirVal v, int depth) {
    if (depth > LLIR_JSON_MAX_DEPTH) {
        llir_sb_append(sb, "null");
        return;
    }
    char numbuf[64];
    switch (v.tag) {
        case LLIR_VAL_INT:
            snprintf(numbuf, sizeof(numbuf), "%lld", (long long)v.i);
            llir_sb_append(sb, numbuf);
            break;
        case LLIR_VAL_FLT:
            if (!isfinite(v.f)) {
                llir_sb_append(sb, "null");
            } else {
                snprintf(numbuf, sizeof(numbuf), "%.15g", v.f);
                llir_sb_append(sb, numbuf);
            }
            break;
        case LLIR_VAL_STR:
            llir_sb_append_json_str(sb, v.s ? v.s : "");
            break;
        case LLIR_VAL_VEC:
            llir_sb_append_n(sb, "[", 1);
            if (v.v) {
                for (size_t i = 0; i < v.v->len; i++) {
                    if (i > 0) llir_sb_append_n(sb, ",", 1);
                    llir_sb_encode_val(sb, llir_dynvec_get(v.v, i), depth + 1);
                }
            }
            llir_sb_append_n(sb, "]", 1);
            break;
        case LLIR_VAL_MAP:
            if (v.m && (v.m->flags & LLIR_DYNMAP_STRUCT) != 0) {
                g_llir_json_encode_failed = 1;
                llir_set_err("typed Struct cannot be encoded as JSON");
                llir_sb_append(sb, "null");
                break;
            }
            llir_sb_append_n(sb, "{", 1);
            if (v.m && v.m->buckets) {
                int first = 1;
                for (size_t i = 0; i < v.m->cap; i++) {
                    LlirDynMapEntry* e = v.m->buckets[i];
                    while (e) {
                        if (!first) llir_sb_append_n(sb, ",", 1);
                        first = 0;
                        llir_sb_append_json_str(sb, e->key);
                        llir_sb_append_n(sb, ":", 1);
                        llir_sb_encode_val(sb, e->val, depth + 1);
                        e = e->next;
                    }
                }
            }
            llir_sb_append_n(sb, "}", 1);
            break;
        case LLIR_VAL_NIL:
        default:
            llir_sb_append(sb, "null");
            break;
    }
}

LLIR_FN const char* llir_sb_finish_scratch(LlirSB* sb) {
    if (!sb->data) return "";
    const char* res = llir_scratch_strdup(sb->data);
    free(sb->data);
    sb->data = NULL;
    return res ? res : "";
}

LLIR_FN const char* llir_json_encode_val(LlirVal v) {
    LlirSB sb;
    llir_sb_init(&sb);
    g_llir_json_encode_failed = 0;
    llir_sb_encode_val(&sb, v, 0);
    if (g_llir_json_encode_failed) {
        free(sb.data);
        sb.data = NULL;
        return "";
    }
    return llir_sb_finish_scratch(&sb);
}

LLIR_FN const char* llir_json_encode_map(const LlirMap* m) {
    LlirSB sb;
    llir_sb_init(&sb);
    llir_sb_append_n(&sb, "{", 1);
    if (m && m->buckets) {
        int first = 1;
        for (size_t i = 0; i < m->cap; i++) {
            LlirMapEntry* e = m->buckets[i];
            while (e) {
                if (!first) llir_sb_append_n(&sb, ",", 1);
                first = 0;
                llir_sb_append_json_str(&sb, e->key);
                llir_sb_append_n(&sb, ":", 1);
                llir_sb_append_json_str(&sb, e->val);
                e = e->next;
            }
        }
    }
    llir_sb_append_n(&sb, "}", 1);
    return llir_sb_finish_scratch(&sb);
}

LLIR_FN const char* llir_json_encode_vec(const LlirVec* v) {
    LlirSB sb;
    llir_sb_init(&sb);
    llir_sb_append_n(&sb, "[", 1);
    if (v) {
        char buf[32];
        for (size_t i = 0; i < v->len; i++) {
            if (i > 0) llir_sb_append_n(&sb, ",", 1);
            snprintf(buf, sizeof(buf), "%lld", (long long)v->data[i]);
            llir_sb_append(&sb, buf);
        }
    }
    llir_sb_append_n(&sb, "]", 1);
    return llir_sb_finish_scratch(&sb);
}

LLIR_FN const char* llir_val_to_str(LlirVal v) {
    switch (v.tag) {
        case LLIR_VAL_STR: return v.s ? v.s : "";
        case LLIR_VAL_INT: return llir_int_to_str((int)v.i);
        case LLIR_VAL_FLT: return llir_flt_to_str(v.f);
        case LLIR_VAL_VEC:
        case LLIR_VAL_MAP: return llir_json_encode_val(v);
        case LLIR_VAL_NIL:
        default:           return "";
    }
}

LLIR_FN int llir_val_len(LlirVal v) {
    return v.tag == LLIR_VAL_STR ? (int)llir_str_len(v.s) : llir_val_to_int(v);
}

LLIR_FN int llir_val_to_int(LlirVal v) {
    switch (v.tag) {
        case LLIR_VAL_INT: return (int)v.i;
        case LLIR_VAL_FLT: return llir_flt_to_int(v.f);
        case LLIR_VAL_STR: return llir_str_to_int(v.s);
        case LLIR_VAL_VEC: return v.v ? (int)v.v->len : 0;
        case LLIR_VAL_MAP: return v.m ? (int)v.m->len : 0;
        case LLIR_VAL_NIL:
        default:           return 0;
    }
}

LLIR_FN double llir_val_to_flt(LlirVal v) {
    switch (v.tag) {
        case LLIR_VAL_FLT: return v.f;
        case LLIR_VAL_INT: return (double)v.i;
        case LLIR_VAL_STR: return llir_str_to_flt(v.s);
        default:           return 0.0;
    }
}

/* JSON Full Recursive Decoder */

LLIR_FN LlirVal llir_json_dec_value(const char** pp, int depth, int* ok) {
    if (depth > LLIR_JSON_MAX_DEPTH) {
        *ok = 0;
        return llir_val_nil();
    }
    const char* p = llir_json_skip_ws(*pp);
    if (*p == '\0') {
        *ok = 0;
        return llir_val_nil();
    }
    if (*p == '"') {
        const char* cur = p;
        char* s = llir_json_parse_string(&cur);
        if (!s) {
            *ok = 0;
            return llir_val_nil();
        }
        *pp = cur;
        return llir_val_str(s);
    }
    if (*p == '{') {
        p++;
        LlirDynMap* dm = llir_dynmap_new();
        if (!dm) { *ok = 0; return llir_val_nil(); }
        p = llir_json_skip_ws(p);
        if (*p == '}') {
            *pp = p + 1;
            return llir_val_map(dm);
        }
        for (;;) {
            p = llir_json_skip_ws(p);
            if (*p != '"') { *ok = 0; return llir_val_nil(); }
            char* k = llir_json_parse_string(&p);
            if (!k) { *ok = 0; return llir_val_nil(); }
            p = llir_json_skip_ws(p);
            if (*p != ':') { *ok = 0; return llir_val_nil(); }
            p++;
            LlirVal v = llir_json_dec_value(&p, depth + 1, ok);
            if (!*ok) return llir_val_nil();
            llir_dynmap_set(dm, k, v);
            p = llir_json_skip_ws(p);
            if (*p == '}') { *pp = p + 1; return llir_val_map(dm); }
            if (*p != ',') { *ok = 0; return llir_val_nil(); }
            p++;
        }
    }
    if (*p == '[') {
        p++;
        LlirDynVec* dv = llir_dynvec_new();
        if (!dv) { *ok = 0; return llir_val_nil(); }
        p = llir_json_skip_ws(p);
        if (*p == ']') {
            *pp = p + 1;
            return llir_val_vec(dv);
        }
        for (;;) {
            LlirVal v = llir_json_dec_value(&p, depth + 1, ok);
            if (!*ok) return llir_val_nil();
            llir_dynvec_push(dv, v);
            p = llir_json_skip_ws(p);
            if (*p == ']') { *pp = p + 1; return llir_val_vec(dv); }
            if (*p != ',') { *ok = 0; return llir_val_nil(); }
            p++;
        }
    }
    if (strncmp(p, "true", 4) == 0 && (p[4] == '\0' || llir_json_is_delim(p[4]))) {
        *pp = p + 4;
        return llir_val_int(1);
    }
    if (strncmp(p, "false", 5) == 0 && (p[5] == '\0' || llir_json_is_delim(p[5]))) {
        *pp = p + 5;
        return llir_val_int(0);
    }
    if (strncmp(p, "null", 4) == 0 && (p[4] == '\0' || llir_json_is_delim(p[4]))) {
        *pp = p + 4;
        return llir_val_nil();
    }
    if (*p == '-' || (*p >= '0' && *p <= '9')) {
        const char* start = p;
        const char* end = p;
        if (!llir_json_skip_value(&end)) { *ok = 0; return llir_val_nil(); }
        int is_float = 0;
        for (const char* q = start; q < end; q++) {
            if (*q == '.' || *q == 'e' || *q == 'E') { is_float = 1; break; }
        }
        *pp = end;
        char buf[64];
        size_t nlen = (size_t)(end - start);
        if (nlen >= sizeof(buf)) nlen = sizeof(buf) - 1;
        memcpy(buf, start, nlen);
        buf[nlen] = '\0';
        if (is_float) return llir_val_flt(strtod(buf, NULL));
        return llir_val_int((int64_t)strtoll(buf, NULL, 10));
    }
    *ok = 0;
    return llir_val_nil();
}

LLIR_FN LlirVal llir_json_decode(const char* json) {
    if (!json || json[0] == '\0') {
        llir_set_err("empty json");
        return llir_val_nil();
    }
    const char* p = json;
    int ok = 1;
    LlirVal res = llir_json_dec_value(&p, 0, &ok);
    if (!ok) {
        llir_set_err("invalid json");
        return llir_val_nil();
    }
    p = llir_json_skip_ws(p);
    if (*p != '\0') {
        llir_set_err("trailing json bytes");
        return llir_val_nil();
    }
    return res;
}

LLIR_FN LlirVal llir_val_get_path(LlirVal cur, const char* path) {
    if (!path || path[0] == '\0') return cur;
    const char* kpos = path;
    for (int depth = 0; depth < LLIR_JSON_MAX_DEPTH; depth++) {
        const char* dot = strchr(kpos, '.');
        size_t seg_len = dot ? (size_t)(dot - kpos) : strlen(kpos);
        if (seg_len == 0) return llir_val_nil();
        char seg[128];
        if (seg_len >= sizeof(seg)) return llir_val_nil();
        memcpy(seg, kpos, seg_len);
        seg[seg_len] = '\0';
        if (cur.tag == LLIR_VAL_MAP && cur.m) {
            cur = llir_dynmap_get(cur.m, seg);
        } else if (cur.tag == LLIR_VAL_VEC && cur.v && seg[0] >= '0' && seg[0] <= '9') {
            int idx = llir_str_to_int(seg);
            cur = (idx >= 0) ? llir_dynvec_get(cur.v, (size_t)idx) : llir_val_nil();
        } else {
            return llir_val_nil();
        }
        if (!dot) return cur;
        kpos = dot + 1;
    }
    return llir_val_nil();
}

LLIR_FN LlirDynVec* llir_str_split(const char* s, const char* sep) {
    LlirDynVec* dv = llir_dynvec_new();
    if (!dv || !s) return dv;
    if (!sep || sep[0] == '\0') {
        llir_dynvec_push(dv, llir_val_str(s));
        return dv;
    }
    size_t slen = strlen(s);
    char* buf = (char*)llir_scratch_alloc(slen + 1);
    if (!buf) return dv;
    memcpy(buf, s, slen + 1);
    size_t seplen = strlen(sep);
    char* cur = buf;
    if (seplen == 1) {
        char sc = sep[0];
        char* m = NULL;
        while ((m = strchr(cur, sc)) != NULL) {
            *m = '\0';
            llir_dynvec_push(dv, llir_val_str(cur));
            cur = m + 1;
        }
    } else {
        char* m = NULL;
        while ((m = strstr(cur, sep)) != NULL) {
            *m = '\0';
            llir_dynvec_push(dv, llir_val_str(cur));
            cur = m + seplen;
        }
    }
    llir_dynvec_push(dv, llir_val_str(cur));
    return dv;
}

LLIR_FN int llir_str_word_count(const char* s) {
    if (!s) return 0;
    int count = 0;
    const char* p = s;
    while (*p) {
        while (*p == ' ' || *p == '\t' || *p == '\n' || *p == '\r') p++;
        if (!*p) break;
        count++;
        while (*p && *p != ' ' && *p != '\t' && *p != '\n' && *p != '\r') p++;
    }
    return count;
}

LLIR_FN LlirDynVec* llir_str_words(const char* s) {
    LlirDynVec* dv = llir_dynvec_new();
    if (!dv || !s) return dv;
    size_t slen = strlen(s);
    if (slen == 0) return dv;
    char* buf = (char*)llir_scratch_alloc(slen + 1);
    if (!buf) return dv;
    memcpy(buf, s, slen + 1);
    char* p = buf;
    while (*p) {
        while (*p == ' ' || *p == '\t' || *p == '\n' || *p == '\r') p++;
        if (!*p) break;
        char* st = p;
        while (*p && *p != ' ' && *p != '\t' && *p != '\n' && *p != '\r') p++;
        if (*p) {
            *p = '\0';
            p++;
        }
        llir_dynvec_push(dv, llir_val_str(st));
    }
    return dv;
}

LLIR_FN const char* llir_str_join(const LlirDynVec* dv, const char* sep) {
    if (!dv || dv->len == 0) return "";
    const char* sp = sep ? sep : "";
    size_t sp_len = strlen(sp);
    size_t total = 0;
    for (size_t i = 0; i < dv->len; i++) {
        if (i > 0) {
            if (sp_len > SIZE_MAX - total - 1) return "";
            total += sp_len;
        }
        const char* part = llir_val_to_str(llir_dynvec_get(dv, i));
        size_t plen = part ? strlen(part) : 0;
        if (plen > SIZE_MAX - total - 1) return "";
        total += plen;
    }
    char* out = (char*)llir_scratch_alloc(total + 1);
    if (!out) return "";
    size_t pos = 0;
    for (size_t i = 0; i < dv->len; i++) {
        if (i > 0 && sp_len > 0) {
            memcpy(out + pos, sp, sp_len);
            pos += sp_len;
        }
        const char* part = llir_val_to_str(llir_dynvec_get(dv, i));
        size_t plen = part ? strlen(part) : 0;
        if (plen > 0) {
            memcpy(out + pos, part, plen);
            pos += plen;
        }
    }
    out[pos] = '\0';
    return out;
}

#include <stdarg.h>

LLIR_FN LlirDynVec* llir_dynvec_of(int count, ...) {
    LlirDynVec* dv = llir_dynvec_new();
    if (!dv || count <= 0) return dv;
    va_list ap;
    va_start(ap, count);
    for (int i = 0; i < count; i++) {
        LlirVal v = va_arg(ap, LlirVal);
        llir_dynvec_push(dv, v);
    }
    va_end(ap);
    return dv;
}

LLIR_FN LlirDynMap* llir_dynmap_of(int pairs, ...) {
    LlirDynMap* dm = llir_dynmap_new();
    if (!dm || pairs <= 0) return dm;
    va_list ap;
    va_start(ap, pairs);
    for (int i = 0; i < pairs; i++) {
        const char* k = va_arg(ap, const char*);
        LlirVal v = va_arg(ap, LlirVal);
        if (k) llir_dynmap_set(dm, k, v);
    }
    va_end(ap);
    return dm;
}
