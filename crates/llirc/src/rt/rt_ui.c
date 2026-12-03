#include "rt_prelude.h"

#ifdef LLIR_OS_RUNTIME
/* Native Desktop UI Widget Engine (Win32 controls on Windows, lightweight stub on POSIX) */

typedef void (*LlirUiCallback)(int widget_id);

#define LLIR_UI_LABEL  1
#define LLIR_UI_INPUT  2
#define LLIR_UI_TEXT   3
#define LLIR_UI_BUTTON 4
#define LLIR_UI_CHECK  5
#define LLIR_UI_LIST   6

#ifdef _WIN32
LLIR_GLOBAL HWND g_llir_ui_main = NULL;
LLIR_GLOBAL HFONT g_llir_ui_font = NULL;
LLIR_GLOBAL HWND g_llir_ui_hwnds[256];
LLIR_GLOBAL int g_llir_ui_kinds[256];
LLIR_GLOBAL LlirUiCallback g_llir_ui_cbs[256];
LLIR_GLOBAL int g_llir_ui_count = 0;

static LRESULT CALLBACK llir_ui_wndproc(HWND hwnd, UINT msg, WPARAM wParam, LPARAM lParam) {
    switch (msg) {
        case WM_CTLCOLORSTATIC: {
            HDC hdc = (HDC)wParam;
            SetBkMode(hdc, TRANSPARENT);
            return (LRESULT)GetSysColorBrush(COLOR_BTNFACE);
        }
        case WM_COMMAND: {
            int cid = (int)LOWORD(wParam);
            int code = (int)HIWORD(wParam);
            int idx = cid - 1000;
            if (idx >= 0 && idx < g_llir_ui_count && g_llir_ui_cbs[idx]) {
                int kind = g_llir_ui_kinds[idx];
                if ((kind == LLIR_UI_BUTTON && code == BN_CLICKED) ||
                    (kind == LLIR_UI_CHECK && code == BN_CLICKED) ||
                    (kind == LLIR_UI_LIST && code == LBN_SELCHANGE)) {
                    g_llir_ui_cbs[idx](idx);
                    llir_scratch_reset();
                }
            }
            return 0;
        }
        case WM_CLOSE:
            DestroyWindow(hwnd);
            return 0;
        case WM_DESTROY:
            if (g_llir_ui_font) {
                DeleteObject(g_llir_ui_font);
                g_llir_ui_font = NULL;
            }
            g_llir_ui_main = NULL;
            PostQuitMessage(0);
            return 0;
        default:
            return DefWindowProcA(hwnd, msg, wParam, lParam);
    }
}

LLIR_FN int llir_ui_win_open(const char* title, int width, int height) {
    g_llir_ui_count = 0;
    WNDCLASSA wc = {0};
    wc.lpfnWndProc = llir_ui_wndproc;
    wc.hInstance = GetModuleHandle(NULL);
    wc.lpszClassName = "LLIR_DesktopWin";
    wc.hCursor = LoadCursor(NULL, IDC_ARROW);
    wc.hbrBackground = (HBRUSH)(COLOR_BTNFACE + 1);
    ATOM class_atom = RegisterClassA(&wc);
    if (!class_atom) {
        WNDCLASSA existing = {0};
        if (GetLastError() != ERROR_CLASS_ALREADY_EXISTS ||
            !GetClassInfoA(wc.hInstance, wc.lpszClassName, &existing) ||
            existing.lpfnWndProc != llir_ui_wndproc) {
            return -1;
        }
    }
    RECT r = { 0, 0, width > 0 ? width : 400, height > 0 ? height : 300 };
    AdjustWindowRect(&r, WS_OVERLAPPEDWINDOW, FALSE);
    g_llir_ui_main = CreateWindowExA(
        0, "LLIR_DesktopWin", title ? title : "LLIR",
        WS_OVERLAPPEDWINDOW,
        CW_USEDEFAULT, CW_USEDEFAULT, r.right - r.left, r.bottom - r.top,
        NULL, NULL, wc.hInstance, NULL
    );
    if (!g_llir_ui_main) {
        if (class_atom) UnregisterClassA(wc.lpszClassName, wc.hInstance);
        return -1;
    }
    g_llir_ui_font = (HFONT)GetStockObject(DEFAULT_GUI_FONT);
    return 0;
}

LLIR_FN int llir_ui_ctrl(int kind, const char* text, int x, int y, int w, int h, LlirUiCallback cb) {
    if (!g_llir_ui_main || g_llir_ui_count >= 256) return -1;
    int idx = g_llir_ui_count++;
    DWORD ex_style = 0;
    DWORD style = WS_CHILD | WS_VISIBLE;
    const char* cls = "STATIC";
    if (kind == LLIR_UI_INPUT) {
        cls = "EDIT";
        ex_style = WS_EX_CLIENTEDGE;
        style |= WS_TABSTOP | ES_AUTOHSCROLL;
    } else if (kind == LLIR_UI_TEXT) {
        cls = "EDIT";
        ex_style = WS_EX_CLIENTEDGE;
        style |= WS_TABSTOP | ES_MULTILINE | ES_AUTOVSCROLL | WS_VSCROLL | ES_WANTRETURN;
    } else if (kind == LLIR_UI_BUTTON) {
        cls = "BUTTON";
        style |= WS_TABSTOP | BS_PUSHBUTTON;
    } else if (kind == LLIR_UI_CHECK) {
        cls = "BUTTON";
        style |= WS_TABSTOP | BS_AUTOCHECKBOX;
    } else if (kind == LLIR_UI_LIST) {
        cls = "LISTBOX";
        ex_style = WS_EX_CLIENTEDGE;
        style |= WS_TABSTOP | WS_VSCROLL | LBS_NOTIFY | LBS_NOINTEGRALHEIGHT;
    }
    HWND hw = CreateWindowExA(
        ex_style, cls, text ? text : "", style,
        x, y, w, h,
        g_llir_ui_main, (HMENU)(INT_PTR)(1000 + idx), GetModuleHandle(NULL), NULL
    );
    if (hw && g_llir_ui_font) {
        SendMessageA(hw, WM_SETFONT, (WPARAM)g_llir_ui_font, TRUE);
    }
    g_llir_ui_hwnds[idx] = hw;
    g_llir_ui_kinds[idx] = kind;
    g_llir_ui_cbs[idx] = cb;
    return idx;
}

LLIR_FN void llir_ui_run(void) {
    if (!g_llir_ui_main) return;
    ShowWindow(g_llir_ui_main, SW_SHOW);
    UpdateWindow(g_llir_ui_main);
    MSG msg;
    while (GetMessageA(&msg, NULL, 0, 0) > 0) {
        if (!IsDialogMessageA(g_llir_ui_main, &msg)) {
            TranslateMessage(&msg);
            DispatchMessageA(&msg);
        }
    }
}

LLIR_FN const char* llir_ui_get_text(int idx) {
    if (idx < 0 || idx >= g_llir_ui_count || !g_llir_ui_hwnds[idx]) return "";
    HWND hw = g_llir_ui_hwnds[idx];
    if (g_llir_ui_kinds[idx] == LLIR_UI_CHECK) {
        return SendMessageA(hw, BM_GETCHECK, 0, 0) == BST_CHECKED ? "1" : "0";
    }
    if (g_llir_ui_kinds[idx] == LLIR_UI_LIST) {
        LRESULT sel = SendMessageA(hw, LB_GETCURSEL, 0, 0);
        if (sel == LB_ERR) return "";
        LRESULT tlen = SendMessageA(hw, LB_GETTEXTLEN, (WPARAM)sel, 0);
        if (tlen <= 0) return "";
        char* buf = (char*)llir_scratch_alloc((size_t)tlen + 1);
        if (!buf) return "";
        SendMessageA(hw, LB_GETTEXT, (WPARAM)sel, (LPARAM)buf);
        buf[tlen] = '\0';
        return buf;
    }
    int len = GetWindowTextLengthA(hw);
    if (len <= 0) return "";
    char* buf = (char*)llir_scratch_alloc((size_t)len + 1);
    if (!buf) return "";
    GetWindowTextA(hw, buf, len + 1);
    return buf;
}

LLIR_FN void llir_ui_set_text(int idx, const char* s) {
    if (idx < 0 || idx >= g_llir_ui_count || !g_llir_ui_hwnds[idx]) return;
    HWND hw = g_llir_ui_hwnds[idx];
    if (g_llir_ui_kinds[idx] == LLIR_UI_CHECK) {
        int on = (s && (s[0] == '1' || s[0] == 't' || s[0] == 'T'));
        SendMessageA(hw, BM_SETCHECK, on ? BST_CHECKED : BST_UNCHECKED, 0);
        return;
    }
    SetWindowTextA(hw, s ? s : "");
}

LLIR_FN void llir_ui_list_add(int idx, const char* s) {
    if (idx < 0 || idx >= g_llir_ui_count || !g_llir_ui_hwnds[idx] || !s) return;
    HWND hw = g_llir_ui_hwnds[idx];
    if (g_llir_ui_kinds[idx] == LLIR_UI_LIST) {
        SendMessageA(hw, LB_ADDSTRING, 0, (LPARAM)s);
    } else if (g_llir_ui_kinds[idx] == LLIR_UI_TEXT) {
        int cur_len = GetWindowTextLengthA(hw);
        SendMessageA(hw, EM_SETSEL, (WPARAM)cur_len, (LPARAM)cur_len);
        const char* line = (cur_len > 0) ? llir_str_concat("\r\n", s) : s;
        SendMessageA(hw, EM_REPLACESEL, FALSE, (LPARAM)line);
    }
}

LLIR_FN void llir_ui_clear(int idx) {
    if (idx < 0 || idx >= g_llir_ui_count || !g_llir_ui_hwnds[idx]) return;
    HWND hw = g_llir_ui_hwnds[idx];
    if (g_llir_ui_kinds[idx] == LLIR_UI_LIST) {
        SendMessageA(hw, LB_RESETCONTENT, 0, 0);
    } else {
        SetWindowTextA(hw, "");
    }
}

LLIR_FN void llir_ui_enable(int idx, int enabled) {
    if (idx < 0 || idx >= g_llir_ui_count || !g_llir_ui_hwnds[idx]) return;
    EnableWindow(g_llir_ui_hwnds[idx], enabled ? TRUE : FALSE);
}

LLIR_FN int llir_ui_checked(int idx) {
    if (idx < 0 || idx >= g_llir_ui_count || !g_llir_ui_hwnds[idx]) return 0;
    if (g_llir_ui_kinds[idx] != LLIR_UI_CHECK) return 0;
    return SendMessageA(g_llir_ui_hwnds[idx], BM_GETCHECK, 0, 0) == BST_CHECKED ? 1 : 0;
}
#elif defined(__linux__)
typedef void* (*llir_nc_initscr_fn)(void);
typedef int (*llir_nc_endwin_fn)(void);
typedef int (*llir_nc_void_int_fn)(void);
typedef int (*llir_nc_keypad_fn)(void*, int);
typedef int (*llir_nc_cursset_fn)(int);
typedef int (*llir_nc_win_fn)(void*);
typedef int (*llir_nc_box_fn)(void*, unsigned long, unsigned long);
typedef int (*llir_nc_attr_fn)(void*, int);
typedef int (*llir_nc_mvaddnstr_fn)(int, int, const char*, int);

typedef struct LlirNcursesApi {
    int loaded;
    int ok;
    llir_nc_initscr_fn initscr;
    llir_nc_endwin_fn endwin;
    llir_nc_void_int_fn cbreak;
    llir_nc_void_int_fn noecho;
    llir_nc_keypad_fn keypad;
    llir_nc_cursset_fn curs_set;
    llir_nc_win_fn werase;
    llir_nc_win_fn wrefresh;
    llir_nc_win_fn wgetch;
    llir_nc_win_fn getmaxx;
    llir_nc_win_fn getmaxy;
    llir_nc_box_fn box;
    llir_nc_attr_fn wattron;
    llir_nc_attr_fn wattroff;
    llir_nc_mvaddnstr_fn mvaddnstr;
} LlirNcursesApi;

LLIR_GLOBAL LlirNcursesApi g_llir_nc = {0};
LLIR_GLOBAL char g_llir_ui_title[256];
LLIR_GLOBAL int g_llir_ui_win_w = 400;
LLIR_GLOBAL int g_llir_ui_win_h = 300;
LLIR_GLOBAL int g_llir_ui_kinds[256];
LLIR_GLOBAL int g_llir_ui_x[256];
LLIR_GLOBAL int g_llir_ui_y[256];
LLIR_GLOBAL int g_llir_ui_w[256];
LLIR_GLOBAL int g_llir_ui_h[256];
LLIR_GLOBAL int g_llir_ui_enabled[256];
LLIR_GLOBAL int g_llir_ui_sel[256];
LLIR_GLOBAL char g_llir_ui_texts[256][1024];
LLIR_GLOBAL LlirUiCallback g_llir_ui_cbs[256];
LLIR_GLOBAL int g_llir_ui_count = 0;

LLIR_FN int llir_nc_ensure(void) {
    if (g_llir_nc.loaded) return g_llir_nc.ok;
    g_llir_nc.loaded = 1;
    void* lib = dlopen("libncursesw.so.6", RTLD_LAZY);
    if (!lib) lib = dlopen("libncurses.so.6", RTLD_LAZY);
    if (!lib) lib = dlopen("libncurses.so.5", RTLD_LAZY);
    if (!lib) return 0;
    llir_s3_load_sym(lib, "initscr", &g_llir_nc.initscr, sizeof(void*));
    llir_s3_load_sym(lib, "endwin", &g_llir_nc.endwin, sizeof(void*));
    llir_s3_load_sym(lib, "cbreak", &g_llir_nc.cbreak, sizeof(void*));
    llir_s3_load_sym(lib, "noecho", &g_llir_nc.noecho, sizeof(void*));
    llir_s3_load_sym(lib, "keypad", &g_llir_nc.keypad, sizeof(void*));
    llir_s3_load_sym(lib, "curs_set", &g_llir_nc.curs_set, sizeof(void*));
    llir_s3_load_sym(lib, "werase", &g_llir_nc.werase, sizeof(void*));
    llir_s3_load_sym(lib, "wrefresh", &g_llir_nc.wrefresh, sizeof(void*));
    llir_s3_load_sym(lib, "wgetch", &g_llir_nc.wgetch, sizeof(void*));
    llir_s3_load_sym(lib, "getmaxx", &g_llir_nc.getmaxx, sizeof(void*));
    llir_s3_load_sym(lib, "getmaxy", &g_llir_nc.getmaxy, sizeof(void*));
    llir_s3_load_sym(lib, "box", &g_llir_nc.box, sizeof(void*));
    llir_s3_load_sym(lib, "wattron", &g_llir_nc.wattron, sizeof(void*));
    llir_s3_load_sym(lib, "wattroff", &g_llir_nc.wattroff, sizeof(void*));
    llir_s3_load_sym(lib, "mvaddnstr", &g_llir_nc.mvaddnstr, sizeof(void*));
    g_llir_nc.ok = (g_llir_nc.initscr && g_llir_nc.endwin && g_llir_nc.werase &&
                    g_llir_nc.wrefresh && g_llir_nc.wgetch && g_llir_nc.mvaddnstr) ? 1 : 0;
    return g_llir_nc.ok;
}

LLIR_FN int llir_tui_focusable(int idx) {
    if (idx < 0 || idx >= g_llir_ui_count || !g_llir_ui_enabled[idx]) return 0;
    int k = g_llir_ui_kinds[idx];
    return (k == LLIR_UI_INPUT || k == LLIR_UI_BUTTON || k == LLIR_UI_CHECK || k == LLIR_UI_LIST);
}

LLIR_FN int llir_tui_list_count(const char* buf) {
    if (!buf || !buf[0]) return 0;
    int n = 1;
    for (const char* p = buf; *p; p++) {
        if (*p == '\n') n++;
    }
    return n;
}

LLIR_FN const char* llir_tui_list_item(const char* buf, int target) {
    if (!buf || !buf[0] || target < 0) return "";
    int cur = 0;
    const char* start = buf;
    for (const char* p = buf; ; p++) {
        if (*p == '\n' || *p == '\0') {
            if (cur == target) {
                size_t len = (size_t)(p - start);
                char* out = (char*)llir_scratch_alloc(len + 1);
                if (!out) return "";
                memcpy(out, start, len);
                out[len] = '\0';
                return out;
            }
            if (*p == '\0') break;
            cur++;
            start = p + 1;
        }
    }
    return "";
}

LLIR_FN int llir_ui_win_open(const char* title, int width, int height) {
    g_llir_ui_count = 0;
    g_llir_ui_win_w = width > 0 ? width : 400;
    g_llir_ui_win_h = height > 0 ? height : 300;
    snprintf(g_llir_ui_title, sizeof(g_llir_ui_title), "%s", title ? title : "LLIR");
    return 0;
}

LLIR_FN int llir_ui_ctrl(int kind, const char* text, int x, int y, int w, int h, LlirUiCallback cb) {
    if (g_llir_ui_count >= 256) return -1;
    int idx = g_llir_ui_count++;
    g_llir_ui_kinds[idx] = kind;
    g_llir_ui_x[idx] = x;
    g_llir_ui_y[idx] = y;
    g_llir_ui_w[idx] = w;
    g_llir_ui_h[idx] = h;
    g_llir_ui_enabled[idx] = 1;
    g_llir_ui_sel[idx] = 0;
    g_llir_ui_cbs[idx] = cb;
    snprintf(g_llir_ui_texts[idx], sizeof(g_llir_ui_texts[idx]), "%s", text ? text : "");
    return idx;
}

LLIR_FN void llir_ui_run(void) {
    if (!isatty(0) || !isatty(1) || !llir_nc_ensure()) {
        printf("[TUI: %s (%d widgets)]\n", g_llir_ui_title, g_llir_ui_count);
        for (int i = 0; i < g_llir_ui_count; i++) {
            printf("  #%d kind=%d text=\"%s\"\n", i, g_llir_ui_kinds[i], g_llir_ui_texts[i]);
        }
        return;
    }
    void* win = g_llir_nc.initscr();
    if (!win) return;
    if (g_llir_nc.cbreak) g_llir_nc.cbreak();
    if (g_llir_nc.noecho) g_llir_nc.noecho();
    if (g_llir_nc.keypad) g_llir_nc.keypad(win, 1);
    if (g_llir_nc.curs_set) g_llir_nc.curs_set(0);

    int focus = -1;
    for (int i = 0; i < g_llir_ui_count; i++) {
        if (llir_tui_focusable(i)) { focus = i; break; }
    }

    const int attr_rev = 0x40000;
    const int attr_dim = 0x100000;
    for (;;) {
        int rows = g_llir_nc.getmaxy ? g_llir_nc.getmaxy(win) : 24;
        int cols = g_llir_nc.getmaxx ? g_llir_nc.getmaxx(win) : 80;
        if (rows < 8) rows = 8;
        if (cols < 20) cols = 20;

        g_llir_nc.werase(win);
        if (g_llir_nc.box) g_llir_nc.box(win, 0, 0);
        if (g_llir_ui_title[0]) {
            char hdr[320];
            snprintf(hdr, sizeof(hdr), " %s [Tab:Next  Enter:Act  Ctrl-Q/Esc:Quit] ", g_llir_ui_title);
            g_llir_nc.mvaddnstr(0, 2, hdr, cols - 4);
        }

        for (int i = 0; i < g_llir_ui_count; i++) {
            int r = 1 + (g_llir_ui_y[i] * (rows - 3)) / g_llir_ui_win_h;
            int c = 2 + (g_llir_ui_x[i] * (cols - 4)) / g_llir_ui_win_w;
            int cw = (g_llir_ui_w[i] * (cols - 4)) / g_llir_ui_win_w;
            if (r < 1) r = 1;
            if (r >= rows - 1) r = rows - 2;
            if (c < 2) c = 2;
            if (c >= cols - 2) c = cols - 3;
            if (cw < 8) cw = 8;
            if (c + cw > cols - 2) cw = cols - 2 - c;

            int k = g_llir_ui_kinds[i];
            int focused = (i == focus);
            int disabled = !g_llir_ui_enabled[i];
            if (focused && g_llir_nc.wattron) g_llir_nc.wattron(win, attr_rev);
            else if (disabled && g_llir_nc.wattron) g_llir_nc.wattron(win, attr_dim);

            char line[1056];
            if (k == LLIR_UI_BUTTON) {
                snprintf(line, sizeof(line), "[ %.1050s ]", g_llir_ui_texts[i]);
                g_llir_nc.mvaddnstr(r, c, line, cw);
            } else if (k == LLIR_UI_INPUT) {
                snprintf(line, sizeof(line), "> %-*.*s", cw > 4 ? cw - 3 : 4, cw > 4 ? cw - 3 : 4, g_llir_ui_texts[i]);
                g_llir_nc.mvaddnstr(r, c, line, cw);
            } else if (k == LLIR_UI_CHECK) {
                int on = (g_llir_ui_texts[i][0] == '1' || g_llir_ui_texts[i][0] == 't' || g_llir_ui_texts[i][0] == 'T');
                snprintf(line, sizeof(line), "[%c] %.1050s", on ? 'X' : ' ', g_llir_ui_texts[i]);
                g_llir_nc.mvaddnstr(r, c, line, cw);
            } else if (k == LLIR_UI_LIST) {
                int total = llir_tui_list_count(g_llir_ui_texts[i]);
                int max_rows = (g_llir_ui_h[i] * (rows - 3)) / g_llir_ui_win_h;
                if (max_rows < 2) max_rows = 2;
                int start = 0;
                if (g_llir_ui_sel[i] >= max_rows) start = g_llir_ui_sel[i] - max_rows + 1;
                if (total == 0) {
                    g_llir_nc.mvaddnstr(r, c, "(empty list)", cw);
                } else {
                    for (int li = 0; li < max_rows && (start + li) < total && (r + li) < rows - 1; li++) {
                        int item_idx = start + li;
                        const char* item = llir_tui_list_item(g_llir_ui_texts[i], item_idx);
                        snprintf(line, sizeof(line), "%c %s", item_idx == g_llir_ui_sel[i] ? '*' : ' ', item);
                        g_llir_nc.mvaddnstr(r + li, c, line, cw);
                    }
                }
            } else if (k == LLIR_UI_TEXT) {
                int total = llir_tui_list_count(g_llir_ui_texts[i]);
                int max_rows = (g_llir_ui_h[i] * (rows - 3)) / g_llir_ui_win_h;
                if (max_rows < 1) max_rows = 1;
                for (int li = 0; li < max_rows && li < total && (r + li) < rows - 1; li++) {
                    g_llir_nc.mvaddnstr(r + li, c, llir_tui_list_item(g_llir_ui_texts[i], li), cw);
                }
            } else {
                g_llir_nc.mvaddnstr(r, c, g_llir_ui_texts[i], cw);
            }

            if (focused && g_llir_nc.wattroff) g_llir_nc.wattroff(win, attr_rev);
            else if (disabled && g_llir_nc.wattroff) g_llir_nc.wattroff(win, attr_dim);
        }

        llir_scratch_reset();
        g_llir_nc.wrefresh(win);

        int ch = g_llir_nc.wgetch(win);
        if (ch == 27 || ch == 17 || ch == -1) break; /* Esc, Ctrl-Q, EOF */
        if (ch == '\t' || ch == 353) {
            int step = (ch == 353) ? -1 : 1;
            for (int tries = 0; tries < g_llir_ui_count; tries++) {
                focus = (focus + step + g_llir_ui_count) % g_llir_ui_count;
                if (llir_tui_focusable(focus)) break;
            }
            continue;
        }
        if (focus < 0 || !llir_tui_focusable(focus)) continue;
        int fk = g_llir_ui_kinds[focus];
        if (fk == LLIR_UI_BUTTON && (ch == '\n' || ch == '\r' || ch == ' ')) {
            if (g_llir_ui_cbs[focus]) {
                g_llir_ui_cbs[focus](focus);
                llir_scratch_reset();
            }
        } else if (fk == LLIR_UI_CHECK && (ch == '\n' || ch == '\r' || ch == ' ')) {
            int on = (g_llir_ui_texts[focus][0] == '1');
            snprintf(g_llir_ui_texts[focus], sizeof(g_llir_ui_texts[focus]), "%s", on ? "0" : "1");
            if (g_llir_ui_cbs[focus]) {
                g_llir_ui_cbs[focus](focus);
                llir_scratch_reset();
            }
        } else if (fk == LLIR_UI_LIST) {
            int total = llir_tui_list_count(g_llir_ui_texts[focus]);
            if (ch == 258 && total > 0 && g_llir_ui_sel[focus] + 1 < total) { /* KEY_DOWN */
                g_llir_ui_sel[focus]++;
                if (g_llir_ui_cbs[focus]) { g_llir_ui_cbs[focus](focus); llir_scratch_reset(); }
            } else if (ch == 259 && g_llir_ui_sel[focus] > 0) { /* KEY_UP */
                g_llir_ui_sel[focus]--;
                if (g_llir_ui_cbs[focus]) { g_llir_ui_cbs[focus](focus); llir_scratch_reset(); }
            }
        } else if (fk == LLIR_UI_INPUT) {
            size_t len = strlen(g_llir_ui_texts[focus]);
            if (ch == 127 || ch == 8 || ch == 263) {
                if (len > 0) g_llir_ui_texts[focus][len - 1] = '\0';
            } else if (ch >= 32 && ch < 127 && len + 2 < sizeof(g_llir_ui_texts[focus])) {
                g_llir_ui_texts[focus][len] = (char)ch;
                g_llir_ui_texts[focus][len + 1] = '\0';
            } else if (ch == '\n' || ch == '\r') {
                for (int tries = 0; tries < g_llir_ui_count; tries++) {
                    focus = (focus + 1) % g_llir_ui_count;
                    if (llir_tui_focusable(focus)) break;
                }
            }
        }
    }
    g_llir_nc.endwin();
}

LLIR_FN const char* llir_ui_get_text(int idx) {
    if (idx < 0 || idx >= g_llir_ui_count) return "";
    if (g_llir_ui_kinds[idx] == LLIR_UI_LIST) {
        return llir_tui_list_item(g_llir_ui_texts[idx], g_llir_ui_sel[idx]);
    }
    return g_llir_ui_texts[idx];
}

LLIR_FN void llir_ui_set_text(int idx, const char* s) {
    if (idx < 0 || idx >= g_llir_ui_count) return;
    snprintf(g_llir_ui_texts[idx], sizeof(g_llir_ui_texts[idx]), "%s", s ? s : "");
}

LLIR_FN void llir_ui_list_add(int idx, const char* s) {
    if (idx < 0 || idx >= g_llir_ui_count || !s) return;
    size_t cur = strlen(g_llir_ui_texts[idx]);
    size_t add = strlen(s);
    if (cur == 0) {
        snprintf(g_llir_ui_texts[idx], sizeof(g_llir_ui_texts[idx]), "%s", s);
    } else if (cur + 1 + add + 1 < sizeof(g_llir_ui_texts[idx])) {
        g_llir_ui_texts[idx][cur] = '\n';
        memcpy(g_llir_ui_texts[idx] + cur + 1, s, add + 1);
    }
}

LLIR_FN void llir_ui_clear(int idx) {
    if (idx < 0 || idx >= g_llir_ui_count) return;
    g_llir_ui_texts[idx][0] = '\0';
    g_llir_ui_sel[idx] = 0;
}

LLIR_FN void llir_ui_enable(int idx, int enabled) {
    if (idx < 0 || idx >= g_llir_ui_count) return;
    g_llir_ui_enabled[idx] = enabled ? 1 : 0;
}

LLIR_FN int llir_ui_checked(int idx) {
    if (idx < 0 || idx >= g_llir_ui_count) return 0;
    return g_llir_ui_texts[idx][0] == '1' ? 1 : 0;
}
#else
LLIR_GLOBAL int g_llir_ui_kinds[256];
LLIR_GLOBAL char g_llir_ui_texts[256][512];
LLIR_GLOBAL LlirUiCallback g_llir_ui_cbs[256];
LLIR_GLOBAL int g_llir_ui_count = 0;

LLIR_FN int llir_ui_win_open(const char* title, int width, int height) {
    g_llir_ui_count = 0;
    printf("[DesktopWin: %s (%dx%d)]\n", title ? title : "", width, height);
    return 0;
}

LLIR_FN int llir_ui_ctrl(int kind, const char* text, int x, int y, int w, int h, LlirUiCallback cb) {
    (void)x; (void)y; (void)w; (void)h;
    if (g_llir_ui_count >= 256) return -1;
    int idx = g_llir_ui_count++;
    g_llir_ui_kinds[idx] = kind;
    g_llir_ui_cbs[idx] = cb;
    snprintf(g_llir_ui_texts[idx], sizeof(g_llir_ui_texts[idx]), "%s", text ? text : "");
    return idx;
}

LLIR_FN void llir_ui_run(void) {}

LLIR_FN const char* llir_ui_get_text(int idx) {
    if (idx < 0 || idx >= g_llir_ui_count) return "";
    return g_llir_ui_texts[idx];
}

LLIR_FN void llir_ui_set_text(int idx, const char* s) {
    if (idx < 0 || idx >= g_llir_ui_count) return;
    snprintf(g_llir_ui_texts[idx], sizeof(g_llir_ui_texts[idx]), "%s", s ? s : "");
}

LLIR_FN void llir_ui_list_add(int idx, const char* s) {
    if (idx < 0 || idx >= g_llir_ui_count || !s) return;
    snprintf(g_llir_ui_texts[idx], sizeof(g_llir_ui_texts[idx]), "%s", s);
}

LLIR_FN void llir_ui_clear(int idx) {
    if (idx < 0 || idx >= g_llir_ui_count) return;
    g_llir_ui_texts[idx][0] = '\0';
}

LLIR_FN void llir_ui_enable(int idx, int enabled) {
    (void)idx; (void)enabled;
}

LLIR_FN int llir_ui_checked(int idx) {
    if (idx < 0 || idx >= g_llir_ui_count) return 0;
    return g_llir_ui_texts[idx][0] == '1' ? 1 : 0;
}
#endif

#endif
