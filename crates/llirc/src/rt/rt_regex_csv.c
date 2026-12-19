#include "rt_prelude.h"

#ifdef LLIR_OS_RUNTIME
/* =========================================================================
 * Self-Contained ReDoS-Guarded Regex Engine & RFC-4180 CSV Engine
 * ========================================================================= */

typedef struct LlirRxMatchState {
    const char* text;
    size_t tlen;
    int steps;
    int cap_count;
    size_t cap_start[10];
    size_t cap_end[10];
} LlirRxMatchState;

LLIR_FN int llir_rx_class_match(unsigned char ch, const char* pat, const char* pat_end, const char** next_p) {
    int neg = 0;
    const char* p = pat;
    if (p < pat_end && *p == '^') { neg = 1; p++; }
    int matched = 0;
    int first = 1;
    while (p < pat_end && *p && (*p != ']' || first)) {
        first = 0;
        if (*p == '\\' && p + 1 < pat_end && p[1]) {
            unsigned char esc = (unsigned char)p[1];
            int hit = 0;
            if (esc == 'd') hit = isdigit(ch) != 0;
            else if (esc == 'w') hit = (isalnum(ch) || ch == '_');
            else if (esc == 's') hit = isspace(ch) != 0;
            else hit = (ch == esc);
            if (hit) matched = 1;
            p += 2;
        } else if (p + 2 < pat_end && p[1] == '-' && p[2] && p[2] != ']') {
            unsigned char lo = (unsigned char)p[0];
            unsigned char hi = (unsigned char)p[2];
            if (ch >= lo && ch <= hi) matched = 1;
            p += 3;
        } else {
            if (ch == (unsigned char)*p) matched = 1;
            p++;
        }
    }
    if (p < pat_end && *p == ']') p++;
    if (next_p) *next_p = p;
    return neg ? !matched : matched;
}

LLIR_FN int llir_rx_atom_match(unsigned char ch, const char* atom, size_t alen) {
    if (alen == 1) {
        if (atom[0] == '.') return ch != '\n';
        return ch == (unsigned char)atom[0];
    }
    if (alen >= 2 && atom[0] == '\\') {
        unsigned char e = (unsigned char)atom[1];
        if (e == 'd') return isdigit(ch) != 0;
        if (e == 'D') return isdigit(ch) == 0;
        if (e == 'w') return (isalnum(ch) || ch == '_');
        if (e == 'W') return !(isalnum(ch) || ch == '_');
        if (e == 's') return isspace(ch) != 0;
        if (e == 'S') return isspace(ch) == 0;
        if (e == 'n') return ch == '\n';
        if (e == 'r') return ch == '\r';
        if (e == 't') return ch == '\t';
        return ch == e;
    }
    if (alen >= 2 && atom[0] == '[') {
        const char* dummy = NULL;
        return llir_rx_class_match(ch, atom + 1, atom + alen, &dummy);
    }
    return 0;
}

LLIR_FN const char* llir_rx_find_close_paren(const char* p, const char* pat_end) {
    int depth = 1;
    while (p < pat_end && *p) {
        if (*p == '\\' && p + 1 < pat_end && p[1]) { p += 2; continue; }
        if (*p == '[') {
            p++;
            if (p < pat_end && *p == '^') p++;
            if (p < pat_end && *p == ']') p++;
            while (p < pat_end && *p && *p != ']') {
                if (*p == '\\' && p + 1 < pat_end && p[1]) p += 2;
                else p++;
            }
            if (p < pat_end && *p == ']') p++;
            continue;
        }
        if (*p == '(') depth++;
        else if (*p == ')') { depth--; if (depth == 0) return p; }
        p++;
    }
    return NULL;
}

LLIR_FN const char* llir_rx_next_atom(const char* p, const char* pat_end, const char** atom_end, int* is_group) {
    *is_group = 0;
    if (p >= pat_end) {
        *atom_end = p;
        return p;
    }
    if (*p == '(') {
        const char* cp = llir_rx_find_close_paren(p + 1, pat_end);
        if (cp) {
            *is_group = 1;
            *atom_end = cp + 1;
            return cp + 1;
        }
    }
    if (*p == '[') {
        const char* q = p + 1;
        if (q < pat_end && *q == '^') q++;
        if (q < pat_end && *q == ']') q++;
        while (q < pat_end && *q && *q != ']') {
            if (*q == '\\' && q + 1 < pat_end && q[1]) q += 2;
            else q++;
        }
        if (q < pat_end && *q == ']') q++;
        *atom_end = q;
        return q;
    }
    if (*p == '\\' && p + 1 < pat_end && p[1]) {
        *atom_end = p + 2;
        return p + 2;
    }
    *atom_end = p + 1;
    return p + 1;
}

LLIR_FN int llir_rx_match_branch(LlirRxMatchState* st, const char* pat, const char* pat_end, size_t ti, size_t* out_end, int depth);

LLIR_FN int llir_rx_match_seq(LlirRxMatchState* st, const char* pat, const char* pat_end, size_t ti, size_t* out_end, int depth) {
    if (depth > 96 || ++st->steps > 100000) return 0;
    if (pat >= pat_end) {
        *out_end = ti;
        return 1;
    }
    if (*pat == '$') {
        if (ti != st->tlen) return 0;
        return llir_rx_match_seq(st, pat + 1, pat_end, ti, out_end, depth + 1);
    }
    const char* atom_end = NULL;
    int is_group = 0;
    const char* after = llir_rx_next_atom(pat, pat_end, &atom_end, &is_group);
    char q = (after < pat_end && (*after == '*' || *after == '+' || *after == '?')) ? *after : 0;
    const char* rest = q ? after + 1 : after;

    if (is_group) {
        int gid = (st->cap_count < 9) ? ++st->cap_count : 0;
        const char* inner = pat + 1;
        const char* inner_end = atom_end - 1;
        if (q == '?' || q == '*') {
            size_t g_end = 0;
            if (llir_rx_match_branch(st, inner, inner_end, ti, &g_end, depth + 1)) {
                if (gid > 0) { st->cap_start[gid] = ti; st->cap_end[gid] = g_end; }
                if (q == '*' && g_end > ti) {
                    if (llir_rx_match_seq(st, pat, pat_end, g_end, out_end, depth + 1)) return 1;
                } else {
                    if (llir_rx_match_seq(st, rest, pat_end, g_end, out_end, depth + 1)) return 1;
                }
            }
            if (gid > 0) { st->cap_start[gid] = 0; st->cap_end[gid] = 0; }
            return llir_rx_match_seq(st, rest, pat_end, ti, out_end, depth + 1);
        }
        size_t g_end = 0;
        if (!llir_rx_match_branch(st, inner, inner_end, ti, &g_end, depth + 1)) return 0;
        if (gid > 0) { st->cap_start[gid] = ti; st->cap_end[gid] = g_end; }
        if (q == '+' && g_end > ti) {
            const char* star_rest = rest;
            size_t cur = g_end;
            if (llir_rx_match_seq(st, pat, pat_end, cur, out_end, depth + 1)) return 1;
            return llir_rx_match_seq(st, star_rest, pat_end, cur, out_end, depth + 1);
        }
        return llir_rx_match_seq(st, rest, pat_end, g_end, out_end, depth + 1);
    }

    size_t alen = (size_t)(atom_end - pat);
    if (!q) {
        if (ti < st->tlen && llir_rx_atom_match((unsigned char)st->text[ti], pat, alen)) {
            return llir_rx_match_seq(st, rest, pat_end, ti + 1, out_end, depth + 1);
        }
        return 0;
    }
    if (q == '?') {
        if (ti < st->tlen && llir_rx_atom_match((unsigned char)st->text[ti], pat, alen)) {
            if (llir_rx_match_seq(st, rest, pat_end, ti + 1, out_end, depth + 1)) return 1;
        }
        return llir_rx_match_seq(st, rest, pat_end, ti, out_end, depth + 1);
    }
    size_t min_rep = (q == '+') ? 1 : 0;
    size_t max_ti = ti;
    while (max_ti < st->tlen && llir_rx_atom_match((unsigned char)st->text[max_ti], pat, alen)) {
        max_ti++;
    }
    for (size_t cur = max_ti;; cur--) {
        if (cur - ti >= min_rep) {
            if (llir_rx_match_seq(st, rest, pat_end, cur, out_end, depth + 1)) return 1;
        }
        if (cur == ti) break;
    }
    return 0;
}

LLIR_FN int llir_rx_match_branch(LlirRxMatchState* st, const char* pat, const char* pat_end, size_t ti, size_t* out_end, int depth) {
    const char* bstart = pat;
    const char* p = pat;
    int paren = 0;
    while (p <= pat_end) {
        int at_top_bar = (p == pat_end) || (*p == '|' && paren == 0);
        if (at_top_bar) {
            int save_caps = st->cap_count;
            const char* sub = bstart;
            int anchored_start = 0;
            if (sub < p && *sub == '^') { anchored_start = 1; sub++; }
            if (!anchored_start || ti == 0) {
                if (llir_rx_match_seq(st, sub, p, ti, out_end, depth + 1)) return 1;
            }
            st->cap_count = save_caps;
            bstart = p + 1;
        } else if (*p == '\\' && p + 1 < pat_end) {
            p++;
        } else if (*p == '[') {
            p++;
            if (p < pat_end && *p == '^') p++;
            if (p < pat_end && *p == ']') p++;
            while (p < pat_end && *p != ']') { if (*p == '\\' && p + 1 < pat_end) p++; p++; }
        } else if (*p == '(') {
            paren++;
        } else if (*p == ')' && paren > 0) {
            paren--;
        }
        p++;
    }
    return 0;
}

LLIR_FN int llir_rx_exec(const char* pat, const char* text, size_t start_off, LlirRxMatchState* out_st) {
    if (!pat || !text || !out_st) return 0;
    size_t plen = strlen(pat);
    size_t tlen = strlen(text);
    for (size_t i = start_off; i <= tlen; i++) {
        memset(out_st, 0, sizeof(*out_st));
        out_st->text = text;
        out_st->tlen = tlen;
        size_t mend = 0;
        if (llir_rx_match_branch(out_st, pat, pat + plen, i, &mend, 0)) {
            out_st->cap_start[0] = i;
            out_st->cap_end[0] = mend;
            return 1;
        }
    }
    return 0;
}

LLIR_FN int llir_rx_match(const char* pat, const char* s) {
    LlirRxMatchState st;
    return llir_rx_exec(pat, s, 0, &st);
}

LLIR_FN LlirDynVec* llir_rx_find(const char* pat, const char* s) {
    LlirDynVec* dv = llir_dynvec_new();
    LlirRxMatchState st;
    if (!s || !pat || !llir_rx_exec(pat, s, 0, &st)) return dv;
    for (int i = 0; i <= st.cap_count && i < 10; i++) {
        size_t a = st.cap_start[i], b = st.cap_end[i];
        const char* sub = (b >= a && b <= st.tlen) ? llir_scratch_strndup(s + a, b - a) : "";
        llir_dynvec_push(dv, llir_val_str(sub));
    }
    return dv;
}

LLIR_FN const char* llir_rx_rep(const char* pat, const char* s, const char* repl) {
    if (!s) return "";
    if (!pat || pat[0] == '\0') return s;
    const char* r = repl ? repl : "";
    LlirSB sb;
    llir_sb_init(&sb);
    size_t tlen = strlen(s);
    size_t pos = 0;
    int guard = 0;
    const size_t max_rep_out = 16U * 1024U * 1024U;
    while (pos <= tlen && guard++ < 10000 && sb.len < max_rep_out) {
        LlirRxMatchState st;
        if (!llir_rx_exec(pat, s, pos, &st)) {
            if (pos < tlen) llir_sb_append_n(&sb, s + pos, tlen - pos);
            break;
        }
        size_t ms = st.cap_start[0], me = st.cap_end[0];
        if (ms > pos) llir_sb_append_n(&sb, s + pos, ms - pos);
        for (const char* rp = r; *rp && sb.len < max_rep_out; rp++) {
            if ((*rp == '$' || *rp == '\\') && rp[1] >= '0' && rp[1] <= '9') {
                int gid = rp[1] - '0';
                if (gid <= st.cap_count) {
                    size_t cs = st.cap_start[gid], ce = st.cap_end[gid];
                    if (ce >= cs && ce <= tlen) llir_sb_append_n(&sb, s + cs, ce - cs);
                }
                rp++;
            } else {
                llir_sb_append_n(&sb, rp, 1);
            }
        }
        if (me > pos) {
            pos = me;
        } else {
            if (pos < tlen) llir_sb_append_n(&sb, s + pos, 1);
            pos++;
        }
    }
    return llir_sb_finish_scratch(&sb);
}

LLIR_FN LlirDynVec* llir_csv_decode(const char* s) {
    LlirDynVec* rows = llir_dynvec_new();
    if (!s || s[0] == '\0') return rows;
    LlirDynVec* cur_row = llir_dynvec_new();
    LlirSB cell;
    llir_sb_init(&cell);
    int in_q = 0;
    int has_cell_data = 0;
    for (const char* p = s; ; p++) {
        char c = *p;
        if (in_q) {
            if (c == '"') {
                if (p[1] == '"') { llir_sb_append_n(&cell, "\"", 1); p++; }
                else in_q = 0;
            } else if (c == '\0') {
                llir_dynvec_push(cur_row, llir_val_str(llir_sb_finish_scratch(&cell)));
                llir_dynvec_push(rows, llir_val_vec(cur_row));
                break;
            } else {
                llir_sb_append_n(&cell, &c, 1);
            }
        } else {
            if (c == '"' && !has_cell_data) {
                in_q = 1;
                has_cell_data = 1;
            } else if (c == ',') {
                llir_dynvec_push(cur_row, llir_val_str(llir_sb_finish_scratch(&cell)));
                llir_sb_init(&cell);
                has_cell_data = 0;
            } else if (c == '\r' && p[1] == '\n') {
                llir_dynvec_push(cur_row, llir_val_str(llir_sb_finish_scratch(&cell)));
                llir_dynvec_push(rows, llir_val_vec(cur_row));
                cur_row = llir_dynvec_new();
                llir_sb_init(&cell);
                has_cell_data = 0;
                p++;
                if (p[1] == '\0') { llir_sb_finish_scratch(&cell); break; }
            } else if (c == '\n') {
                llir_dynvec_push(cur_row, llir_val_str(llir_sb_finish_scratch(&cell)));
                llir_dynvec_push(rows, llir_val_vec(cur_row));
                cur_row = llir_dynvec_new();
                llir_sb_init(&cell);
                has_cell_data = 0;
                if (p[1] == '\0') { llir_sb_finish_scratch(&cell); break; }
            } else if (c == '\0') {
                if (has_cell_data || cur_row->len > 0) {
                    llir_dynvec_push(cur_row, llir_val_str(llir_sb_finish_scratch(&cell)));
                    llir_dynvec_push(rows, llir_val_vec(cur_row));
                } else {
                    llir_sb_finish_scratch(&cell);
                }
                break;
            } else {
                has_cell_data = 1;
                llir_sb_append_n(&cell, &c, 1);
            }
        }
    }
    return rows;
}

LLIR_FN const char* llir_csv_encode(const LlirDynVec* rows) {
    LlirSB sb;
    llir_sb_init(&sb);
    if (!rows) return llir_sb_finish_scratch(&sb);
    for (size_t r = 0; r < rows->len; r++) {
        LlirVal rv = llir_dynvec_get(rows, r);
        if (rv.tag != LLIR_VAL_VEC || !rv.v) continue;
        if (r > 0) llir_sb_append_n(&sb, "\n", 1);
        for (size_t c = 0; c < rv.v->len; c++) {
            if (c > 0) llir_sb_append_n(&sb, ",", 1);
            const char* cell = llir_val_to_str(llir_dynvec_get(rv.v, c));
            int needs_q = 0;
            for (const char* p = cell; *p; p++) {
                if (*p == ',' || *p == '"' || *p == '\n' || *p == '\r') { needs_q = 1; break; }
            }
            if (needs_q) {
                llir_sb_append_n(&sb, "\"", 1);
                for (const char* p = cell; *p; p++) {
                    if (*p == '"') llir_sb_append_n(&sb, "\"\"", 2);
                    else llir_sb_append_n(&sb, p, 1);
                }
                llir_sb_append_n(&sb, "\"", 1);
            } else {
                llir_sb_append(&sb, cell);
            }
        }
    }
    return llir_sb_finish_scratch(&sb);
}


#endif
