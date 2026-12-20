#include "rt_prelude.h"

static char g_llir_fs_root[1024] = "";
static int g_llir_fs_root_invalid = 0;

LLIR_FN void llir_fs_set_root(const char* root) {
    if (!root || root[0] == '\0') {
        g_llir_fs_root[0] = '\0';
        g_llir_fs_root_invalid = 0;
        return;
    }
    size_t root_len = strlen(root);
    if (root_len >= sizeof(g_llir_fs_root)) {
        g_llir_fs_root[0] = '\0';
        g_llir_fs_root_invalid = 1;
        return;
    }
    memcpy(g_llir_fs_root, root, root_len + 1);
    g_llir_fs_root_invalid = 0;
}

LLIR_FN int llir_fs_resolve_safe(const char* path, char* out, size_t out_cap) {
    if (g_llir_fs_root_invalid || !path || !out || out_cap < 4 || path[0] == '\0') return 0;
    const char* root = NULL;
    if (g_llir_fs_root[0] != '\0') {
        root = g_llir_fs_root;
    } else {
#ifdef LLIR_FS_ROOT
        root = LLIR_FS_ROOT;
#else
        root = getenv("LLIR_FS_ROOT");
#endif
    }
    if (!root || root[0] == '\0') {
        size_t plen = strlen(path);
        if (plen >= out_cap) return 0;
        memcpy(out, path, plen + 1);
        return 1;
    }
    /* Reject absolute paths, UNC/device paths, drive letters, ADS colons, and .. segments */
    if (path[0] == '/' || path[0] == '\\' || strchr(path, ':') != NULL) {
        return 0;
    }
    const char* p = path;
    while (*p) {
        if (p[0] == '.' && p[1] == '.' &&
            (p == path || p[-1] == '/' || p[-1] == '\\') &&
            (p[2] == '\0' || p[2] == '/' || p[2] == '\\')) {
            return 0;
        }
        p++;
    }
#ifdef _WIN32
    char canon_root[1024];
    if (!_fullpath(canon_root, root, sizeof(canon_root))) return 0;
    DWORD rattr = GetFileAttributesA(canon_root);
    if (rattr != INVALID_FILE_ATTRIBUTES && (rattr & FILE_ATTRIBUTE_REPARSE_POINT) != 0) return 0;
    size_t rlen = strlen(canon_root);
    while (rlen > 3 && (canon_root[rlen - 1] == '\\' || canon_root[rlen - 1] == '/')) {
        canon_root[--rlen] = '\0';
    }
    char joined[1024];
    if (snprintf(joined, sizeof(joined), "%s\\%s", canon_root, path) >= (int)sizeof(joined)) return 0;
    if (!_fullpath(out, joined, out_cap)) return 0;
    if (strncmp(out, canon_root, rlen) != 0) return 0;
    int root_has_sep = canon_root[rlen - 1] == '\\' || canon_root[rlen - 1] == '/';
    if (!root_has_sep && out[rlen] != '\0' && out[rlen] != '\\' && out[rlen] != '/') return 0;
    /* Reject reparse points on any existing component under canon_root */
    char probe[1024];
    snprintf(probe, sizeof(probe), "%s", out);
    for (size_t i = rlen + 1; probe[i] != '\0'; i++) {
        if (probe[i] == '\\' || probe[i] == '/') {
            char saved = probe[i];
            probe[i] = '\0';
            DWORD pattr = GetFileAttributesA(probe);
            probe[i] = saved;
            if (pattr != INVALID_FILE_ATTRIBUTES && (pattr & FILE_ATTRIBUTE_REPARSE_POINT) != 0) return 0;
        }
    }
    DWORD tattr = GetFileAttributesA(out);
    if (tattr != INVALID_FILE_ATTRIBUTES && (tattr & FILE_ATTRIBUTE_REPARSE_POINT) != 0) return 0;
#else
    char* canon_root = realpath(root, NULL);
    if (!canon_root) return 0;
    size_t rlen = strlen(canon_root);
    while (rlen > 1 && canon_root[rlen - 1] == '/') {
        canon_root[--rlen] = '\0';
    }
    if (snprintf(out, out_cap, "%s/%s", canon_root, path) >= (int)out_cap) {
        free(canon_root);
        return 0;
    }
    char* canon_target = realpath(out, NULL);
    if (canon_target) {
        int ok = (strncmp(canon_target, canon_root, rlen) == 0 &&
                  (canon_target[rlen] == '\0' || canon_target[rlen] == '/') &&
                  strlen(canon_target) < out_cap);
        if (ok) {
            strcpy(out, canon_target);
        }
        free(canon_target);
        free(canon_root);
        return ok;
    } else {
        /* Target may not exist yet (FW/Mkdir): verify parent directory realpath if it exists */
        char parent_buf[1024];
        snprintf(parent_buf, sizeof(parent_buf), "%s", out);
        char* slash = strrchr(parent_buf, '/');
        if (slash && slash > parent_buf) {
            *slash = '\0';
            char* canon_parent = realpath(parent_buf, NULL);
            if (canon_parent) {
                int ok = (strncmp(canon_parent, canon_root, rlen) == 0 &&
                          (canon_parent[rlen] == '\0' || canon_parent[rlen] == '/'));
                free(canon_parent);
                if (!ok) {
                    free(canon_root);
                    return 0;
                }
            }
        }
    }
    free(canon_root);
#endif
    return 1;
}

static const char* llir_fs_get_configured_root(int* out_invalid) {
    if (g_llir_fs_root_invalid) {
        if (out_invalid) *out_invalid = 1;
        return NULL;
    }
    if (out_invalid) *out_invalid = 0;
    if (g_llir_fs_root[0] != '\0') return g_llir_fs_root;
#ifdef LLIR_FS_ROOT
    return LLIR_FS_ROOT;
#else
    return getenv("LLIR_FS_ROOT");
#endif
}

static int llir_fs_validate_rel_path(const char* path) {
    if (!path || path[0] == '\0') return 0;
    if (path[0] == '/' || path[0] == '\\' || strchr(path, ':') != NULL) {
        return 0;
    }
    const char* p = path;
    while (*p) {
        if (p[0] == '.' && p[1] == '.' &&
            (p == path || p[-1] == '/' || p[-1] == '\\') &&
            (p[2] == '\0' || p[2] == '/' || p[2] == '\\')) {
            return 0;
        }
        p++;
    }
    return 1;
}

#ifdef LLIR_FS_TEST_HOOK
extern void llir_fs_test_before_leaf_open(void);
#endif

#if defined(_WIN32) && defined(LLIR_OS_RUNTIME)
#include <fcntl.h>
#include <io.h>

/* NtCreateFile is used only for the final component of a sandboxed open. Unlike
 * CreateFileW(path), its RootDirectory handle makes name lookup relative to the
 * directory handle we already verified, so a concurrent rename/junction swap
 * cannot redirect creation outside LLIR_FS_ROOT. Keep local ABI declarations
 * to avoid depending on SDK-specific winternl.h declarations. */
typedef struct LlirNtUnicodeString {
    USHORT Length;
    USHORT MaximumLength;
    PWSTR Buffer;
} LlirNtUnicodeString;

typedef struct LlirNtObjectAttributes {
    ULONG Length;
    HANDLE RootDirectory;
    LlirNtUnicodeString* ObjectName;
    ULONG Attributes;
    PVOID SecurityDescriptor;
    PVOID SecurityQualityOfService;
} LlirNtObjectAttributes;

typedef struct LlirNtIoStatusBlock {
    union {
        LONG Status;
        PVOID Pointer;
    } Result;
    ULONG_PTR Information;
} LlirNtIoStatusBlock;

typedef LONG (NTAPI *LlirNtCreateFileFn)(
    PHANDLE, ACCESS_MASK, LlirNtObjectAttributes*, LlirNtIoStatusBlock*,
    PLARGE_INTEGER, ULONG, ULONG, ULONG, ULONG, PVOID, ULONG
);

static INIT_ONCE g_llir_nt_create_file_once = INIT_ONCE_STATIC_INIT;
static LlirNtCreateFileFn g_llir_nt_create_file;

static BOOL CALLBACK llir_win_init_nt_create_file(PINIT_ONCE once, PVOID param, PVOID* context) {
    (void)once;
    (void)param;
    (void)context;
    HMODULE ntdll = GetModuleHandleW(L"ntdll.dll");
    if (ntdll) {
        g_llir_nt_create_file = (LlirNtCreateFileFn)(uintptr_t)GetProcAddress(ntdll, "NtCreateFile");
    }
    return TRUE;
}

static HANDLE llir_win_open_relative(
    HANDLE parent, const WCHAR* leaf, ACCESS_MASK access, ULONG share,
    ULONG disposition, ULONG options
) {
    if (!InitOnceExecuteOnce(&g_llir_nt_create_file_once, llir_win_init_nt_create_file, NULL, NULL) ||
        !g_llir_nt_create_file || !parent || !leaf || !leaf[0]) return INVALID_HANDLE_VALUE;

    size_t leaf_chars = wcslen(leaf);
    if (leaf_chars > (USHRT_MAX / sizeof(WCHAR))) return INVALID_HANDLE_VALUE;
    LlirNtUnicodeString name;
    name.Length = (USHORT)(leaf_chars * sizeof(WCHAR));
    name.MaximumLength = name.Length;
    name.Buffer = (PWSTR)leaf;

    LlirNtObjectAttributes attrs;
    memset(&attrs, 0, sizeof(attrs));
    attrs.Length = sizeof(attrs);
    attrs.RootDirectory = parent;
    attrs.ObjectName = &name;
    attrs.Attributes = 0x40u; /* OBJ_CASE_INSENSITIVE */

    LlirNtIoStatusBlock iosb;
    memset(&iosb, 0, sizeof(iosb));
    HANDLE result = INVALID_HANDLE_VALUE;
    LONG status = g_llir_nt_create_file(
        &result, access, &attrs, &iosb, NULL, FILE_ATTRIBUTE_NORMAL,
        share, disposition, options, NULL, 0
    );
    return status >= 0 ? result : INVALID_HANDLE_VALUE;
}

static int llir_win_verify_handle_under_root(
    HANDLE h, const WCHAR* root_final, size_t root_len,
    int expect_dir, WCHAR* out_final, size_t out_cap
) {
    if (h == INVALID_HANDLE_VALUE || !root_final || root_len == 0) return 0;
    FILE_ATTRIBUTE_TAG_INFO tag_info;
    memset(&tag_info, 0, sizeof(tag_info));
    if (!GetFileInformationByHandleEx(h, FileAttributeTagInfo, &tag_info, sizeof(tag_info))) {
        return 0;
    }
    if ((tag_info.FileAttributes & FILE_ATTRIBUTE_REPARSE_POINT) != 0) {
        return 0;
    }
    if (expect_dir > 0 && (tag_info.FileAttributes & FILE_ATTRIBUTE_DIRECTORY) == 0) {
        return 0;
    }
    if (expect_dir == 0 && (tag_info.FileAttributes & FILE_ATTRIBUTE_DIRECTORY) != 0) {
        return 0;
    }
    WCHAR tmp_final[1024];
    WCHAR* dst = out_final ? out_final : tmp_final;
    DWORD cap = out_final ? (DWORD)out_cap : (DWORD)(sizeof(tmp_final) / sizeof(tmp_final[0]));
    DWORD flen = GetFinalPathNameByHandleW(h, dst, cap, FILE_NAME_NORMALIZED | VOLUME_NAME_DOS);
    if (flen == 0 || flen >= cap) return 0;
    if (_wcsnicmp(dst, root_final, root_len) != 0) return 0;
    int root_has_sep = root_final[root_len - 1] == L'\\';
    if (!root_has_sep && dst[root_len] != L'\0' && dst[root_len] != L'\\') return 0;
    return 1;
}

static void llir_win_close_dir_handles(HANDLE* handles, size_t count) {
    while (count > 0) {
        CloseHandle(handles[--count]);
    }
}

static int llir_win_join_path(WCHAR* out, size_t out_cap, const WCHAR* base, const WCHAR* leaf) {
    size_t base_len = wcslen(base);
    const WCHAR* sep = (base_len > 0 && base[base_len - 1] == L'\\') ? L"" : L"\\";
    int n = _snwprintf(out, out_cap, L"%ls%ls%ls", base, sep, leaf);
    return n > 0 && (size_t)n < out_cap;
}

typedef struct LlirWinWalkState {
    HANDLE dir_handles[512];
    size_t dir_count;
    WCHAR root_final[1024];
    DWORD root_len;
    WCHAR cur_dir[1024];
    WCHAR leaf_name[1024];
} LlirWinWalkState;

static int llir_win_walk_parent_beneath(
    const char* root, const char* rel_path, int allow_dot, LlirWinWalkState* st
) {
    if (!root || !rel_path || !st || !llir_fs_validate_rel_path(rel_path)) return 0;
    WCHAR w_root[1024];
    WCHAR w_rel[1024];
    if (MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, root, -1, w_root, 1024) <= 0) return 0;
    if (MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, rel_path, -1, w_rel, 1024) <= 0) return 0;

    st->dir_count = 0;
    HANDLE hRoot = CreateFileW(
        w_root,
        FILE_LIST_DIRECTORY | FILE_READ_ATTRIBUTES,
        FILE_SHARE_READ | FILE_SHARE_WRITE,
        NULL,
        OPEN_EXISTING,
        FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
        NULL
    );
    if (hRoot == INVALID_HANDLE_VALUE) return 0;

    FILE_ATTRIBUTE_TAG_INFO root_tag;
    memset(&root_tag, 0, sizeof(root_tag));
    if (!GetFileInformationByHandleEx(hRoot, FileAttributeTagInfo, &root_tag, sizeof(root_tag)) ||
        (root_tag.FileAttributes & FILE_ATTRIBUTE_REPARSE_POINT) != 0 ||
        (root_tag.FileAttributes & FILE_ATTRIBUTE_DIRECTORY) == 0) {
        CloseHandle(hRoot);
        return 0;
    }

    DWORD rlen = GetFinalPathNameByHandleW(hRoot, st->root_final, 1024, FILE_NAME_NORMALIZED | VOLUME_NAME_DOS);
    if (rlen == 0 || rlen >= 1024) {
        CloseHandle(hRoot);
        return 0;
    }
    while (rlen > 7 && st->root_final[rlen - 1] == L'\\') {
        st->root_final[--rlen] = L'\0';
    }
    st->root_len = rlen;
    st->dir_handles[st->dir_count++] = hRoot;

    for (size_t i = 0; w_rel[i] != L'\0'; i++) {
        if (w_rel[i] == L'/') w_rel[i] = L'\\';
    }
    if (allow_dot) {
        size_t wlen = wcslen(w_rel);
        while (wlen > 0 && w_rel[wlen - 1] == L'\\') {
            w_rel[--wlen] = L'\0';
        }
        if (wlen == 0) {
            llir_win_close_dir_handles(st->dir_handles, st->dir_count);
            st->dir_count = 0;
            return 0;
        }
    }

    wcsncpy(st->cur_dir, st->root_final, 1023);
    st->cur_dir[1023] = L'\0';

    WCHAR* comp = w_rel;
    for (;;) {
        WCHAR* sep = wcschr(comp, L'\\');
        if (sep) *sep = L'\0';
        if (wcscmp(comp, L"..") == 0 || wcschr(comp, L':') != NULL) {
            llir_win_close_dir_handles(st->dir_handles, st->dir_count);
            st->dir_count = 0;
            return 0;
        }
        if (comp[0] == L'\0' || wcscmp(comp, L".") == 0) {
            if (sep) {
                comp = sep + 1;
                continue;
            }
            if (!allow_dot) {
                llir_win_close_dir_handles(st->dir_handles, st->dir_count);
                st->dir_count = 0;
                return 0;
            }
            st->leaf_name[0] = L'\0';
            return 1;
        }
        if (sep) {
            WCHAR next_dir[1024];
            if (!llir_win_join_path(next_dir, 1024, st->cur_dir, comp)) {
                llir_win_close_dir_handles(st->dir_handles, st->dir_count);
                st->dir_count = 0;
                return 0;
            }
            HANDLE hDir = CreateFileW(
                next_dir,
                FILE_LIST_DIRECTORY | FILE_READ_ATTRIBUTES,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                NULL,
                OPEN_EXISTING,
                FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
                NULL
            );
            if (hDir == INVALID_HANDLE_VALUE) {
                llir_win_close_dir_handles(st->dir_handles, st->dir_count);
                st->dir_count = 0;
                return 0;
            }
            WCHAR verified_dir[1024];
            int ok = llir_win_verify_handle_under_root(
                hDir, st->root_final, (size_t)st->root_len, 1, verified_dir, 1024
            );
            if (!ok || st->dir_count >= sizeof(st->dir_handles) / sizeof(st->dir_handles[0])) {
                CloseHandle(hDir);
                llir_win_close_dir_handles(st->dir_handles, st->dir_count);
                st->dir_count = 0;
                return 0;
            }
            st->dir_handles[st->dir_count++] = hDir;
            wcsncpy(st->cur_dir, verified_dir, 1023);
            st->cur_dir[1023] = L'\0';
            comp = sep + 1;
            continue;
        }
        break;
    }

    size_t leaf_len = wcslen(comp);
    if (leaf_len == 0 || leaf_len >= 1024) {
        llir_win_close_dir_handles(st->dir_handles, st->dir_count);
        st->dir_count = 0;
        return 0;
    }
    memcpy(st->leaf_name, comp, (leaf_len + 1) * sizeof(WCHAR));
    return 1;
}

static FILE* llir_win_fopen_beneath(const char* root, const char* rel_path, const char* mode) {
    if (!root || !rel_path || !mode) return NULL;
    size_t mode_len = strlen(mode);
    if (mode_len == 0) return NULL;
    int plus = 0;
    int is_binary = 0;
    int is_text = 0;
    int exclusive = 0;
    for (size_t i = 1; i < mode_len; i++) {
        switch (mode[i]) {
            case '+':
                if (plus) return NULL;
                plus = 1;
                break;
            case 'b':
                if (is_binary || is_text) return NULL;
                is_binary = 1;
                break;
            case 't':
                if (is_binary || is_text) return NULL;
                is_text = 1;
                break;
            case 'x':
                if (exclusive) return NULL;
                exclusive = 1;
                break;
            default:
                return NULL;
        }
    }
    int is_read = mode[0] == 'r';
    int is_write = mode[0] == 'w';
    int is_append = mode[0] == 'a';
    if (!is_read && !is_write && !is_append) return NULL;
    if (exclusive && !is_write) return NULL;

    LlirWinWalkState st;
    if (!llir_win_walk_parent_beneath(root, rel_path, 0, &st)) return NULL;

    DWORD access = FILE_READ_ATTRIBUTES;
    if (is_read || plus) access |= GENERIC_READ;
    if (is_write || is_append || plus) access |= GENERIC_WRITE;
    access |= SYNCHRONIZE;
    ULONG disp = is_write ? (exclusive ? 2u : 3u) : /* FILE_CREATE / FILE_OPEN_IF */
        (is_append ? 3u : 1u); /* FILE_OPEN_IF / FILE_OPEN */
#ifdef LLIR_FS_TEST_HOOK
    llir_fs_test_before_leaf_open();
#endif
    HANDLE hFile = llir_win_open_relative(
        st.dir_handles[st.dir_count - 1], st.leaf_name,
        access,
        FILE_SHARE_READ | FILE_SHARE_WRITE,
        disp,
        FILE_NON_DIRECTORY_FILE | FILE_OPEN_REPARSE_POINT | FILE_SYNCHRONOUS_IO_NONALERT
    );
    if (hFile == INVALID_HANDLE_VALUE) {
        llir_win_close_dir_handles(st.dir_handles, st.dir_count);
        return NULL;
    }

    if (!llir_win_verify_handle_under_root(hFile, st.root_final, (size_t)st.root_len, 0, NULL, 0)) {
        CloseHandle(hFile);
        llir_win_close_dir_handles(st.dir_handles, st.dir_count);
        return NULL;
    }

    if (is_write) {
        if (!SetEndOfFile(hFile)) {
            CloseHandle(hFile);
            llir_win_close_dir_handles(st.dir_handles, st.dir_count);
            return NULL;
        }
    } else if (is_append) {
        LARGE_INTEGER zero;
        zero.QuadPart = 0;
        if (!SetFilePointerEx(hFile, zero, NULL, plus ? FILE_BEGIN : FILE_END)) {
            CloseHandle(hFile);
            llir_win_close_dir_handles(st.dir_handles, st.dir_count);
            return NULL;
        }
    }

    int crt_flags = (is_binary ? _O_BINARY : _O_TEXT) |
        ((plus ? _O_RDWR : ((is_write || is_append) ? _O_WRONLY : _O_RDONLY))) |
        (is_append ? _O_APPEND : 0);
    int crt_fd = _open_osfhandle((intptr_t)hFile, crt_flags);
    if (crt_fd < 0) {
        CloseHandle(hFile);
        llir_win_close_dir_handles(st.dir_handles, st.dir_count);
        return NULL;
    }
    FILE* f = _fdopen(crt_fd, mode);
    if (!f) {
        _close(crt_fd);
        llir_win_close_dir_handles(st.dir_handles, st.dir_count);
        return NULL;
    }
    llir_win_close_dir_handles(st.dir_handles, st.dir_count);
    return f;
}

static int llir_win_exists_beneath(const char* root, const char* rel_path) {
    LlirWinWalkState st;
    if (!llir_win_walk_parent_beneath(root, rel_path, 1, &st)) return 0;
    if (st.leaf_name[0] == L'\0') {
#ifdef LLIR_FS_TEST_HOOK
        llir_fs_test_before_leaf_open();
#endif
        int ok = llir_win_verify_handle_under_root(
            st.dir_handles[st.dir_count - 1], st.root_final, (size_t)st.root_len, 1, NULL, 0
        );
        llir_win_close_dir_handles(st.dir_handles, st.dir_count);
        return ok ? 1 : 0;
    }
    WCHAR leaf_path[1024];
    if (!llir_win_join_path(leaf_path, 1024, st.cur_dir, st.leaf_name)) {
        llir_win_close_dir_handles(st.dir_handles, st.dir_count);
        return 0;
    }
#ifdef LLIR_FS_TEST_HOOK
    llir_fs_test_before_leaf_open();
#endif
    HANDLE hLeaf = CreateFileW(
        leaf_path,
        FILE_READ_ATTRIBUTES,
        FILE_SHARE_READ | FILE_SHARE_WRITE,
        NULL,
        OPEN_EXISTING,
        FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
        NULL
    );
    if (hLeaf == INVALID_HANDLE_VALUE) {
        llir_win_close_dir_handles(st.dir_handles, st.dir_count);
        return 0;
    }
    int ok = llir_win_verify_handle_under_root(hLeaf, st.root_final, (size_t)st.root_len, -1, NULL, 0);
    CloseHandle(hLeaf);
    llir_win_close_dir_handles(st.dir_handles, st.dir_count);
    return ok ? 1 : 0;
}

static int llir_win_mkdir_beneath(const char* root, const char* rel_path) {
    LlirWinWalkState st;
    if (!llir_win_walk_parent_beneath(root, rel_path, 1, &st)) return -1;
    if (st.leaf_name[0] == L'\0') {
#ifdef LLIR_FS_TEST_HOOK
        llir_fs_test_before_leaf_open();
#endif
        int ok = llir_win_verify_handle_under_root(
            st.dir_handles[st.dir_count - 1], st.root_final, (size_t)st.root_len, 1, NULL, 0
        );
        llir_win_close_dir_handles(st.dir_handles, st.dir_count);
        return ok ? 0 : -1;
    }
    WCHAR leaf_path[1024];
    if (!llir_win_join_path(leaf_path, 1024, st.cur_dir, st.leaf_name)) {
        llir_win_close_dir_handles(st.dir_handles, st.dir_count);
        return -1;
    }
#ifdef LLIR_FS_TEST_HOOK
    llir_fs_test_before_leaf_open();
#endif
    BOOL created = CreateDirectoryW(leaf_path, NULL);
    DWORD err = created ? ERROR_SUCCESS : GetLastError();
    if (!created && err != ERROR_ALREADY_EXISTS) {
        llir_win_close_dir_handles(st.dir_handles, st.dir_count);
        return -1;
    }
    HANDLE hLeaf = CreateFileW(
        leaf_path,
        FILE_READ_ATTRIBUTES,
        FILE_SHARE_READ | FILE_SHARE_WRITE,
        NULL,
        OPEN_EXISTING,
        FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
        NULL
    );
    if (hLeaf == INVALID_HANDLE_VALUE) {
        llir_win_close_dir_handles(st.dir_handles, st.dir_count);
        return -1;
    }
    int ok = llir_win_verify_handle_under_root(hLeaf, st.root_final, (size_t)st.root_len, 1, NULL, 0);
    CloseHandle(hLeaf);
    llir_win_close_dir_handles(st.dir_handles, st.dir_count);
    return ok ? 0 : -1;
}

static void llir_win_dir_list_beneath(
    const char* root, const char* rel_path, void (*emit_cb)(void*, const char*), void* ctx
) {
    if (!emit_cb) return;
    LlirWinWalkState st;
    if (!llir_win_walk_parent_beneath(root, rel_path, 1, &st)) return;

    HANDLE hDir = INVALID_HANDLE_VALUE;
    int close_hdir = 0;
    if (st.leaf_name[0] == L'\0') {
#ifdef LLIR_FS_TEST_HOOK
        llir_fs_test_before_leaf_open();
#endif
        hDir = st.dir_handles[st.dir_count - 1];
        if (!llir_win_verify_handle_under_root(hDir, st.root_final, (size_t)st.root_len, 1, NULL, 0)) {
            llir_win_close_dir_handles(st.dir_handles, st.dir_count);
            return;
        }
    } else {
        WCHAR leaf_path[1024];
        if (!llir_win_join_path(leaf_path, 1024, st.cur_dir, st.leaf_name)) {
            llir_win_close_dir_handles(st.dir_handles, st.dir_count);
            return;
        }
#ifdef LLIR_FS_TEST_HOOK
        llir_fs_test_before_leaf_open();
#endif
        hDir = CreateFileW(
            leaf_path,
            FILE_LIST_DIRECTORY | FILE_READ_ATTRIBUTES,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            NULL,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
            NULL
        );
        if (hDir == INVALID_HANDLE_VALUE ||
            !llir_win_verify_handle_under_root(hDir, st.root_final, (size_t)st.root_len, 1, NULL, 0)) {
            if (hDir != INVALID_HANDLE_VALUE) CloseHandle(hDir);
            llir_win_close_dir_handles(st.dir_handles, st.dir_count);
            return;
        }
        close_hdir = 1;
    }

    union {
        FILE_ID_BOTH_DIR_INFO align_dummy;
        unsigned char raw[16384];
    } dir_buf;
    const size_t dir_buf_size = sizeof(dir_buf.raw);
    const size_t dir_header_size = offsetof(FILE_ID_BOTH_DIR_INFO, FileName);

    for (;;) {
        if (!GetFileInformationByHandleEx(hDir, FileIdBothDirectoryInfo, dir_buf.raw, (DWORD)dir_buf_size)) {
            break;
        }
        size_t offset = 0;
        int malformed = 0;
        for (;;) {
            if (offset > dir_buf_size || dir_header_size > dir_buf_size - offset) {
                malformed = 1;
                break;
            }
            const FILE_ID_BOTH_DIR_INFO* info =
                (const FILE_ID_BOTH_DIR_INFO*)(dir_buf.raw + offset);
            size_t name_bytes = (size_t)info->FileNameLength;
            if ((name_bytes % sizeof(WCHAR)) != 0 ||
                name_bytes > dir_buf_size - offset - dir_header_size) {
                malformed = 1;
                break;
            }
            DWORD wchars = info->FileNameLength / (DWORD)sizeof(WCHAR);
            int is_dot = (wchars == 1 && info->FileName[0] == L'.');
            int is_dotdot = (wchars == 2 && info->FileName[0] == L'.' && info->FileName[1] == L'.');
            if (!is_dot && !is_dotdot && wchars > 0) {
                int utf8_len = WideCharToMultiByte(CP_UTF8, 0, info->FileName, (int)wchars, NULL, 0, NULL, NULL);
                if (utf8_len > 0) {
                    char* name = (char*)llir_alloc((size_t)utf8_len + 1);
                    if (name) {
                        int written = WideCharToMultiByte(
                            CP_UTF8, 0, info->FileName, (int)wchars, name, utf8_len, NULL, NULL
                        );
                        if (written == utf8_len) {
                            name[utf8_len] = '\0';
                            emit_cb(ctx, name);
                        }
                        llir_free(name);
                    }
                }
            }
            if (info->NextEntryOffset == 0) break;
            size_t next = (size_t)info->NextEntryOffset;
            if (next < dir_header_size + name_bytes || next > dir_buf_size - offset || (next & 7u) != 0u) {
                malformed = 1;
                break;
            }
            offset += next;
        }
        if (malformed) break;
    }

    if (close_hdir) CloseHandle(hDir);
    llir_win_close_dir_handles(st.dir_handles, st.dir_count);
}
#endif

#if !defined(_WIN32) && defined(LLIR_OS_RUNTIME)
#include <errno.h>
#include <fcntl.h>
#ifdef __linux__
#include <sys/syscall.h>
extern long syscall(long number, ...);
#endif

static int llir_fs_openat_beneath_fallback(int root_fd, const char* path, int flags, mode_t mode) {
    char rel[1024];
    size_t len = strlen(path);
    if (len == 0 || len >= sizeof(rel)) return -1;
    memcpy(rel, path, len + 1);
    while (len > 0 && rel[len - 1] == '/') rel[--len] = '\0';
    if (len == 0) return -1;

    int dir_fd = fcntl(root_fd, F_DUPFD_CLOEXEC, 0);
    if (dir_fd < 0) return -1;
    char* component = rel;
    for (;;) {
        char* slash = strchr(component, '/');
        if (slash) *slash = '\0';
        if (strcmp(component, "..") == 0) {
            close(dir_fd);
            return -1;
        }
        if (component[0] == '\0' || strcmp(component, ".") == 0) {
            if (slash) {
                component = slash + 1;
                continue;
            }
            int result = openat(dir_fd, ".", flags | O_NOFOLLOW, mode);
            close(dir_fd);
            return result;
        }
        if (slash) {
            int next_fd = openat(dir_fd, component, O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC);
            close(dir_fd);
            if (next_fd < 0) return -1;
            dir_fd = next_fd;
            component = slash + 1;
            continue;
        }
        int result = openat(dir_fd, component, flags | O_NOFOLLOW, mode);
        close(dir_fd);
        return result;
    }
}

static int llir_posix_openat_rel(int base_fd, const char* rel_path, int flags, mode_t mode) {
    if (base_fd < 0 || !rel_path || rel_path[0] == '\0') return -1;
#if defined(__linux__) && defined(SYS_openat2) && !defined(LLIR_FORCE_OPENAT_FALLBACK)
    struct {
        uint64_t flags;
        uint64_t mode;
        uint64_t resolve;
    } how = {
        (uint64_t)flags,
        (uint64_t)mode,
        0x08ULL | 0x04ULL | 0x02ULL /* RESOLVE_BENEATH | RESOLVE_NO_SYMLINKS | RESOLVE_NO_MAGICLINKS */
    };
    int fd = (int)syscall(SYS_openat2, base_fd, rel_path, &how, sizeof(how));
    if (fd >= 0 || errno != ENOSYS) return fd;
#endif
    return llir_fs_openat_beneath_fallback(base_fd, rel_path, flags, mode);
}

static int llir_posix_open_parent_beneath(
    const char* root, const char* path, int* out_parent_fd, char* out_leaf, size_t leaf_cap
) {
    if (!root || !out_parent_fd || !out_leaf || leaf_cap < 4 || !llir_fs_validate_rel_path(path)) {
        return 0;
    }
    char rel[1024];
    size_t len = strlen(path);
    if (len == 0 || len >= sizeof(rel)) return 0;
    memcpy(rel, path, len + 1);
    while (len > 0 && rel[len - 1] == '/') rel[--len] = '\0';
    if (len == 0) return 0;

    int root_fd = open(root, O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC);
    if (root_fd < 0) return 0;

    char* slash = strrchr(rel, '/');
    const char* parent_rel = ".";
    const char* leaf_ptr = rel;
    if (slash) {
        *slash = '\0';
        size_t plen = strlen(rel);
        while (plen > 0 && rel[plen - 1] == '/') rel[--plen] = '\0';
        if (plen > 0) parent_rel = rel;
        leaf_ptr = slash + 1;
    }
    if (leaf_ptr[0] == '\0' || strcmp(leaf_ptr, "..") == 0) {
        close(root_fd);
        return 0;
    }
    size_t leaf_len = strlen(leaf_ptr);
    if (leaf_len >= leaf_cap) {
        close(root_fd);
        return 0;
    }
    memcpy(out_leaf, leaf_ptr, leaf_len + 1);

    int parent_fd = -1;
    if (strcmp(parent_rel, ".") == 0) {
        parent_fd = root_fd;
    } else {
        parent_fd = llir_posix_openat_rel(
            root_fd, parent_rel, O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC, 0
        );
        close(root_fd);
    }
    if (parent_fd < 0) return 0;
    *out_parent_fd = parent_fd;
    return 1;
}

static int llir_posix_exists_beneath(const char* root, const char* path) {
    int parent_fd = -1;
    char leaf[1024];
    if (!llir_posix_open_parent_beneath(root, path, &parent_fd, leaf, sizeof(leaf))) {
        return 0;
    }
#ifdef LLIR_FS_TEST_HOOK
    llir_fs_test_before_leaf_open();
#endif
    int exists = 0;
    struct stat st;
    if (strcmp(leaf, ".") == 0) {
        if (fstat(parent_fd, &st) == 0) exists = 1;
    } else if (fstatat(parent_fd, leaf, &st, AT_SYMLINK_NOFOLLOW) == 0 && !S_ISLNK(st.st_mode)) {
        exists = 1;
    }
    close(parent_fd);
    return exists;
}

static int llir_posix_mkdir_beneath(const char* root, const char* path) {
    int parent_fd = -1;
    char leaf[1024];
    if (!llir_posix_open_parent_beneath(root, path, &parent_fd, leaf, sizeof(leaf))) {
        return -1;
    }
#ifdef LLIR_FS_TEST_HOOK
    llir_fs_test_before_leaf_open();
#endif
    int res = -1;
    if (strcmp(leaf, ".") == 0) {
        res = 0;
    } else if (mkdirat(parent_fd, leaf, 0755) == 0) {
        res = 0;
    } else if (errno == EEXIST) {
        struct stat st;
        if (fstatat(parent_fd, leaf, &st, AT_SYMLINK_NOFOLLOW) == 0 && S_ISDIR(st.st_mode)) {
            res = 0;
        }
    }
    close(parent_fd);
    return res;
}

static void llir_posix_dir_list_beneath(
    const char* root, const char* path, void (*emit_cb)(void*, const char*), void* ctx
) {
    if (!emit_cb) return;
    int parent_fd = -1;
    char leaf[1024];
    if (!llir_posix_open_parent_beneath(root, path, &parent_fd, leaf, sizeof(leaf))) {
        return;
    }
#ifdef LLIR_FS_TEST_HOOK
    llir_fs_test_before_leaf_open();
#endif
    int target_fd = -1;
    if (strcmp(leaf, ".") == 0) {
        target_fd = parent_fd;
        parent_fd = -1;
    } else {
        target_fd = llir_posix_openat_rel(
            parent_fd, leaf, O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC, 0
        );
        close(parent_fd);
        parent_fd = -1;
    }
    if (target_fd < 0) return;

    DIR* d = fdopendir(target_fd);
    if (!d) {
        close(target_fd);
        return;
    }
    struct dirent* ent;
    while ((ent = readdir(d)) != NULL) {
        if (strcmp(ent->d_name, ".") != 0 && strcmp(ent->d_name, "..") != 0) {
            emit_cb(ctx, ent->d_name);
        }
    }
    closedir(d);
}
#endif

LLIR_FN FILE* llir_fs_fopen_safe(const char* path, const char* mode) {
    int invalid_root = 0;
    const char* root = llir_fs_get_configured_root(&invalid_root);
    if (invalid_root || !path || path[0] == '\0') {
        return NULL;
    }
    if (root && root[0] != '\0') {
        if (!llir_fs_validate_rel_path(path)) return NULL;
#if defined(_WIN32) && defined(LLIR_OS_RUNTIME)
        return llir_win_fopen_beneath(root, path, mode);
#elif !defined(_WIN32) && defined(LLIR_OS_RUNTIME)
        int has_plus = (mode && strchr(mode, '+') != NULL);
        int oflags = (has_plus ? O_RDWR : O_RDONLY) | O_CLOEXEC;
        if (mode && mode[0] == 'w') {
            oflags = (has_plus ? O_RDWR : O_WRONLY) | O_CREAT | O_TRUNC | O_CLOEXEC;
        } else if (mode && mode[0] == 'a') {
            oflags = (has_plus ? O_RDWR : O_WRONLY) | O_CREAT | O_APPEND | O_CLOEXEC;
        }
        int root_fd = open(root, O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC);
        if (root_fd < 0) return NULL;
        int fd = llir_posix_openat_rel(root_fd, path, oflags, (oflags & O_CREAT) ? 0644 : 0);
        close(root_fd);
        if (fd < 0) return NULL;
        FILE* f = fdopen(fd, mode);
        if (!f) {
            close(fd);
            return NULL;
        }
        return f;
#else
        (void)mode;
        return NULL;
#endif
    }
    return fopen(path, mode);
}

LLIR_FN int llir_fs_exists_safe(const char* path) {
    int invalid_root = 0;
    const char* root = llir_fs_get_configured_root(&invalid_root);
    if (invalid_root || !path || path[0] == '\0') return 0;
    if (root && root[0] != '\0') {
#if defined(_WIN32) && defined(LLIR_OS_RUNTIME)
        return llir_win_exists_beneath(root, path);
#elif !defined(_WIN32) && defined(LLIR_OS_RUNTIME)
        return llir_posix_exists_beneath(root, path);
#else
        return 0;
#endif
    }
#if defined(_WIN32) && defined(LLIR_OS_RUNTIME)
    DWORD attr = GetFileAttributesA(path);
    return (attr != INVALID_FILE_ATTRIBUTES) ? 1 : 0;
#elif !defined(_WIN32) && defined(LLIR_OS_RUNTIME)
    struct stat st;
    return (stat(path, &st) == 0) ? 1 : 0;
#else
    return 0;
#endif
}

LLIR_FN int llir_fs_mkdir_safe(const char* path) {
    int invalid_root = 0;
    const char* root = llir_fs_get_configured_root(&invalid_root);
    if (invalid_root || !path || path[0] == '\0') return -1;
    if (root && root[0] != '\0') {
#if defined(_WIN32) && defined(LLIR_OS_RUNTIME)
        return llir_win_mkdir_beneath(root, path);
#elif !defined(_WIN32) && defined(LLIR_OS_RUNTIME)
        return llir_posix_mkdir_beneath(root, path);
#else
        return -1;
#endif
    }
#if defined(_WIN32) && defined(LLIR_OS_RUNTIME)
    if (_mkdir(path) == 0) return 0;
    return llir_fs_exists_safe(path) ? 0 : -1;
#elif !defined(_WIN32) && defined(LLIR_OS_RUNTIME)
    if (mkdir(path, 0755) == 0) return 0;
    return llir_fs_exists_safe(path) ? 0 : -1;
#else
    return -1;
#endif
}

LLIR_FN void llir_fs_dir_list_safe(
    const char* path, void (*emit_cb)(void*, const char*), void* ctx
) {
    if (!emit_cb) return;
    int invalid_root = 0;
    const char* root = llir_fs_get_configured_root(&invalid_root);
    if (invalid_root || !path || path[0] == '\0') return;
    if (root && root[0] != '\0') {
#if defined(_WIN32) && defined(LLIR_OS_RUNTIME)
        llir_win_dir_list_beneath(root, path, emit_cb, ctx);
#elif !defined(_WIN32) && defined(LLIR_OS_RUNTIME)
        llir_posix_dir_list_beneath(root, path, emit_cb, ctx);
#endif
        return;
    }
#if defined(_WIN32) && defined(LLIR_OS_RUNTIME)
    char pat[1024];
    size_t plen = strlen(path);
    if (plen + 4 >= sizeof(pat)) return;
    if (path[plen - 1] == '/' || path[plen - 1] == '\\') {
        snprintf(pat, sizeof(pat), "%s*", path);
    } else {
        snprintf(pat, sizeof(pat), "%s\\*", path);
    }
    WIN32_FIND_DATAA fd;
    HANDLE h = FindFirstFileA(pat, &fd);
    if (h != INVALID_HANDLE_VALUE) {
        do {
            if (strcmp(fd.cFileName, ".") != 0 && strcmp(fd.cFileName, "..") != 0) {
                emit_cb(ctx, fd.cFileName);
            }
        } while (FindNextFileA(h, &fd));
        FindClose(h);
    }
#elif !defined(_WIN32) && defined(LLIR_OS_RUNTIME)
    DIR* d = opendir(path);
    if (d) {
        struct dirent* ent;
        while ((ent = readdir(d)) != NULL) {
            if (strcmp(ent->d_name, ".") != 0 && strcmp(ent->d_name, "..") != 0) {
                emit_cb(ctx, ent->d_name);
            }
        }
        closedir(d);
    }
#endif
}

LLIR_FN char* llir_read_file_owned(const char* path) {
    FILE* f = llir_fs_fopen_safe(path, "rb");
    if (!f) {
        return NULL;
    }
    size_t cap = 4096;
    size_t len = 0;
    char* buf = (char*)llir_alloc(cap);
    if (!buf) {
        fclose(f);
        return NULL;
    }
    for (;;) {
        if (len + 1 >= cap) {
            if (cap > SIZE_MAX / 2) {
                goto read_failed;
            }
            size_t new_cap = cap * 2;
            char* nb = (char*)llir_realloc(buf, new_cap);
            if (!nb) {
                goto read_failed;
            }
            buf = nb;
            cap = new_cap;
        }
        size_t n = fread(buf + len, 1, cap - len - 1, f);
        len += n;
        if (n == 0) {
            break;
        }
    }
    if (ferror(f)) {
        goto read_failed;
    }
    buf[len] = '\0';
    fclose(f);
    return buf;

read_failed:
    llir_free(buf);
    fclose(f);
    return NULL;
}

LLIR_FN const char* llir_read_file_str(const char* path) {
    char* contents = llir_read_file_owned(path);
    return contents ? contents : "";
}

LLIR_FN void llir_write_file_str(const char* path, const char* content) {
    if (!path || path[0] == '\0' || !content) return;
    char safe_path[2048];
    if (!llir_fs_resolve_safe(path, safe_path, sizeof(safe_path))) {
        llir_set_err("file path outside fs-root");
        return;
    }
    size_t len = strlen(content);
    char tmp_rel[2048];
    char tmp_abs[2200];
#ifdef _WIN32
    unsigned long pid = (unsigned long)GetCurrentProcessId();
#else
    unsigned long pid = (unsigned long)getpid();
#endif
    int n_rel = snprintf(tmp_rel, sizeof(tmp_rel), "%s.llir.%lu.tmp", path, pid);
    int n_abs = snprintf(tmp_abs, sizeof(tmp_abs), "%s.llir.%lu.tmp", safe_path, pid);
    if (n_rel <= 0 || (size_t)n_rel >= sizeof(tmp_rel) || n_abs <= 0 || (size_t)n_abs >= sizeof(tmp_abs)) {
        llir_set_err("file temp path too long");
        return;
    }
#ifdef LLIR_STORAGE_FAULT_INJECTION
    const char* fault = getenv("LLIR_FS_TEST_FAULT");
    if (fault && strcmp(fault, "enospc") == 0) {
        llir_set_err("simulated full disk (ENOSPC)");
        return;
    }
#endif
    FILE* f = llir_fs_fopen_safe(tmp_rel, "wb");
    if (!f) {
        llir_set_err("file temp open failed");
        return;
    }
    int ok = 1;
#ifdef LLIR_STORAGE_FAULT_INJECTION
    if (fault && strcmp(fault, "short_write") == 0) {
        size_t half = len > 0 ? len / 2 : 0;
        if (half > 0) (void)fwrite(content, 1, half, f);
        ok = 0;
        llir_set_err("simulated short write");
    } else
#endif
    if (len > 0) {
        size_t written = fwrite(content, 1, len, f);
        if (written != len || ferror(f)) {
            ok = 0;
            llir_set_err("file write failed");
        }
    }
    if (ok) {
#ifdef LLIR_STORAGE_FAULT_INJECTION
        if (fault && strcmp(fault, "flush_fail") == 0) {
            ok = 0;
            llir_set_err("simulated flush failure");
        } else
#endif
        if (fflush(f) != 0) {
            ok = 0;
            llir_set_err("file flush failed");
        }
    }
#ifdef _WIN32
    if (ok && _commit(_fileno(f)) != 0) {
        ok = 0;
        llir_set_err("file sync failed");
    }
#else
    if (ok && fsync(fileno(f)) != 0) {
        ok = 0;
        llir_set_err("file sync failed");
    }
#endif
    if (fclose(f) != 0 && ok) {
        ok = 0;
        llir_set_err("file close failed");
    }
    if (!ok) {
        (void)remove(tmp_abs);
        return;
    }
#ifdef LLIR_STORAGE_FAULT_INJECTION
    if (fault && strcmp(fault, "rename_fail") == 0) {
        (void)remove(tmp_abs);
        llir_set_err("simulated interrupted rename");
        return;
    }
#endif
#ifdef _WIN32
    if (!MoveFileExA(tmp_abs, safe_path, MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH)) {
        (void)remove(tmp_abs);
        llir_set_err("file atomic rename failed");
    }
#else
    if (rename(tmp_abs, safe_path) != 0) {
        (void)remove(tmp_abs);
        llir_set_err("file atomic rename failed");
    }
#endif
}

LLIR_FN void llir_append_file_str(const char* path, const char* content) {
    if (!content) return;
    FILE* f = llir_fs_fopen_safe(path, "ab");
    if (!f) {
        return;
    }
    size_t len = strlen(content);
    if (len > 0) {
        fwrite(content, 1, len, f);
    }
    fclose(f);
}

LLIR_FN int llir_file_exists(const char* path) {
    return llir_fs_exists_safe(path);
}

static int llir_fsum_add_checked(int64_t* sum, uint64_t acc, int neg) {
    int64_t v = 0;
    if (neg) {
        if (acc > (uint64_t)INT64_MAX + 1U) return 0;
        if (acc == (uint64_t)INT64_MAX + 1U) {
            v = INT64_MIN;
        } else {
            v = -(int64_t)acc;
        }
    } else {
        if (acc > (uint64_t)INT64_MAX) return 0;
        v = (int64_t)acc;
    }
    if (v > 0 && *sum > INT64_MAX - v) return 0;
    if (v < 0 && *sum < INT64_MIN - v) return 0;
    *sum += v;
    return 1;
}

LLIR_FN LlirVal llir_file_sum_ints(const char* path) {
    if (!path || path[0] == '\0') {
        return llir_result_fail("invalid path");
    }
    FILE* f = llir_fs_fopen_safe(path, "rb");
    if (!f) {
        return llir_result_fail("cannot open file");
    }
    unsigned char buf[65536];
    int64_t sum = 0;
    int in_num = 0;
    int neg = 0;
    int saw_digit = 0;
    uint64_t acc = 0U;
    size_t n;
    while ((n = fread(buf, 1U, sizeof(buf), f)) > 0U) {
        for (size_t i = 0U; i < n; i++) {
            unsigned char c = buf[i];
            if (c == ' ' || c == '\t' || c == '\r' || c == '\n' || c == ',') {
                if (in_num) {
                    if (!saw_digit) {
                        fclose(f);
                        return llir_result_fail("malformed integer");
                    }
                    if (!llir_fsum_add_checked(&sum, acc, neg)) {
                        fclose(f);
                        return llir_result_fail("integer overflow");
                    }
                    in_num = 0;
                    neg = 0;
                    saw_digit = 0;
                    acc = 0U;
                }
            } else if (c == '-' && !in_num) {
                in_num = 1;
                neg = 1;
                saw_digit = 0;
                acc = 0U;
            } else if (c >= '0' && c <= '9') {
                if (!in_num) {
                    in_num = 1;
                    neg = 0;
                    acc = 0U;
                }
                uint64_t d = (uint64_t)(c - '0');
                if (acc > (UINT64_MAX - d) / 10U) {
                    fclose(f);
                    return llir_result_fail("integer overflow");
                }
                acc = acc * 10U + d;
                saw_digit = 1;
            } else {
                fclose(f);
                return llir_result_fail("malformed integer");
            }
        }
    }
    if (ferror(f)) {
        fclose(f);
        return llir_result_fail("read error");
    }
    if (in_num) {
        if (!saw_digit) {
            fclose(f);
            return llir_result_fail("malformed integer");
        }
        if (!llir_fsum_add_checked(&sum, acc, neg)) {
            fclose(f);
            return llir_result_fail("integer overflow");
        }
    }
    fclose(f);
    return llir_result_ok(llir_val_int((long long)sum));
}

LLIR_FN int llir_mkdir(const char* path) {
    return llir_fs_mkdir_safe(path);
}

static void llir_dir_list_emit(void* ctx, const char* name) {
    llir_dynvec_push((LlirDynVec*)ctx, llir_val_str(name));
}

LLIR_FN LlirDynVec* llir_dir_list(const char* path) {
    LlirDynVec* dv = llir_dynvec_new();
    if (dv) {
        llir_fs_dir_list_safe(path, llir_dir_list_emit, dv);
    }
    return dv;
}

