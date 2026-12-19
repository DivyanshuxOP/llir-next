#include "rt_prelude.h"

#ifdef LLIR_OS_RUNTIME

LLIR_FN void llir_win_msg(const char* title, const char* body) {
#ifdef _WIN32
    MessageBoxA(NULL, body ? body : "", title ? title : "", MB_OK | MB_ICONINFORMATION);
#else
    printf("[%s] %s\n", title ? title : "", body ? body : "");
#endif
}

LLIR_FN void llir_win_create(const char* title, int width, int height) {
#ifdef _WIN32
    if (llir_ui_win_open(title, width, height) == 0) llir_ui_run();
#else
    printf("[Native Window: %s (%dx%d)]\n", title ? title : "", width, height);
#endif
}

#ifdef _WIN32
LLIR_FN void llir_win32_append_arg(char** buf, size_t* len, size_t* cap, const char* arg) {
    size_t alen = strlen(arg);
    size_t needed = *len + alen * 2 + 5;
    if (needed > *cap) {
        size_t ncap = needed * 2;
        char* nb = (char*)llir_realloc(*buf, ncap);
        if (!nb) return;
        *buf = nb;
        *cap = ncap;
    }
    if (*len > 0) {
        (*buf)[(*len)++] = ' ';
    }
    (*buf)[(*len)++] = '"';
    for (size_t i = 0; i < alen; i++) {
        size_t bs = 0;
        while (i < alen && arg[i] == '\\') {
            bs++;
            i++;
        }
        if (i == alen) {
            for (size_t k = 0; k < bs * 2; k++) (*buf)[(*len)++] = '\\';
            break;
        } else if (arg[i] == '"') {
            for (size_t k = 0; k < bs * 2 + 1; k++) (*buf)[(*len)++] = '\\';
            (*buf)[(*len)++] = '"';
        } else {
            for (size_t k = 0; k < bs; k++) (*buf)[(*len)++] = '\\';
            (*buf)[(*len)++] = arg[i];
        }
    }
    (*buf)[(*len)++] = '"';
    (*buf)[*len] = '\0';
}
#endif

LLIR_FN const char* llir_exec_argv_status(const char* const* argv, int* out_code) {
    if (out_code) *out_code = -1;
    if (!argv || !argv[0]) return "";
#ifdef _WIN32
    size_t cap = 512;
    size_t len = 0;
    char* cmdline = (char*)llir_alloc(cap);
    if (!cmdline) return "";
    for (size_t i = 0; argv[i] != NULL; i++) {
        llir_win32_append_arg(&cmdline, &len, &cap, argv[i]);
    }
    SECURITY_ATTRIBUTES sa;
    sa.nLength = sizeof(sa);
    sa.lpSecurityDescriptor = NULL;
    sa.bInheritHandle = TRUE;
    HANDLE hRead = NULL, hWrite = NULL;
    if (!CreatePipe(&hRead, &hWrite, &sa, 0)) {
        llir_free(cmdline);
        return "";
    }
    SetHandleInformation(hRead, HANDLE_FLAG_INHERIT, 0);
    STARTUPINFOA si;
    ZeroMemory(&si, sizeof(si));
    si.cb = sizeof(si);
    si.hStdOutput = hWrite;
    si.hStdError = hWrite;
    si.dwFlags |= STARTF_USESTDHANDLES;
    PROCESS_INFORMATION pi;
    ZeroMemory(&pi, sizeof(pi));
    BOOL ok = CreateProcessA(NULL, cmdline, NULL, NULL, TRUE, CREATE_NO_WINDOW, NULL, NULL, &si, &pi);
    CloseHandle(hWrite);
    llir_free(cmdline);
    if (!ok) {
        CloseHandle(hRead);
        return "";
    }
    size_t out_cap = 4096;
    size_t out_len = 0;
    const size_t max_out = 16U * 1024U * 1024U;
    char* out_buf = (char*)llir_alloc(out_cap);
    if (out_buf) {
        for (;;) {
            if (out_len + 1 >= out_cap) {
                if (out_cap >= max_out) break;
                size_t ncap = (out_cap <= max_out / 2) ? (out_cap * 2) : (max_out + 1);
                char* nb = (char*)llir_realloc(out_buf, ncap);
                if (!nb) break;
                out_buf = nb;
                out_cap = ncap;
            }
            DWORD bytes_read = 0;
            if (!ReadFile(hRead, out_buf + out_len, (DWORD)(out_cap - out_len - 1), &bytes_read, NULL) || bytes_read == 0) {
                break;
            }
            out_len += (size_t)bytes_read;
        }
        out_buf[out_len] = '\0';
    }
    CloseHandle(hRead);
    WaitForSingleObject(pi.hProcess, INFINITE);
    DWORD exit_code = 0;
    if (GetExitCodeProcess(pi.hProcess, &exit_code) && out_code) {
        *out_code = (int)exit_code;
    }
    CloseHandle(pi.hProcess);
    CloseHandle(pi.hThread);
    return out_buf ? out_buf : "";
#else
    int pipefd[2];
    if (pipe(pipefd) != 0) return "";
    pid_t pid = fork();
    if (pid < 0) {
        close(pipefd[0]);
        close(pipefd[1]);
        return "";
    }
    if (pid == 0) {
        close(pipefd[0]);
        dup2(pipefd[1], STDOUT_FILENO);
        close(pipefd[1]);
        execvp(argv[0], (char* const*)argv);
        _exit(127);
    }
    close(pipefd[1]);
    size_t out_cap = 4096;
    size_t out_len = 0;
    const size_t max_out = 16U * 1024U * 1024U;
    char* out_buf = (char*)llir_alloc(out_cap);
    if (out_buf) {
        for (;;) {
            if (out_len + 1 >= out_cap) {
                if (out_cap >= max_out) break;
                size_t ncap = (out_cap <= max_out / 2) ? (out_cap * 2) : (max_out + 1);
                char* nb = (char*)llir_realloc(out_buf, ncap);
                if (!nb) break;
                out_buf = nb;
                out_cap = ncap;
            }
            ssize_t nr = read(pipefd[0], out_buf + out_len, out_cap - out_len - 1);
            if (nr <= 0) break;
            out_len += (size_t)nr;
        }
        out_buf[out_len] = '\0';
    }
    close(pipefd[0]);
    int status = 0;
    waitpid(pid, &status, 0);
    if (out_code) {
        if (WIFEXITED(status)) *out_code = WEXITSTATUS(status);
        else *out_code = -1;
    }
    return out_buf ? out_buf : "";
#endif
}

LLIR_FN const char* llir_exec_argv(const char* const* argv) {
    return llir_exec_argv_status(argv, NULL);
}

LLIR_FN const char* llir_env_get(const char* name, const char* fallback) {
    if (!name || name[0] == '\0') return fallback ? fallback : "";
    const char* v = getenv(name);
    if (!v) return fallback ? fallback : "";
    return v;
}

LLIR_FN const char* llir_sh_exec_line(const char* cmd) {
    if (!cmd || cmd[0] == '\0') return "";
    const char* argv[65];
    int argc = 0;
    const char* p = cmd;
    while (*p && argc < 64) {
        while (*p == ' ' || *p == '\t' || *p == '\n' || *p == '\r') p++;
        if (!*p) break;
        char quote = 0;
        if (*p == '"' || *p == '\'') quote = *p++;
        const char* st = p;
        if (quote) {
            while (*p && *p != quote) p++;
        } else {
            while (*p && *p != ' ' && *p != '\t' && *p != '\n' && *p != '\r') p++;
        }
        size_t len = (size_t)(p - st);
        char* arg = (char*)llir_scratch_alloc(len + 1);
        if (!arg) break;
        if (len > 0) memcpy(arg, st, len);
        arg[len] = '\0';
        argv[argc++] = arg;
        if (quote && *p == quote) p++;
    }
    argv[argc] = NULL;
    if (argc == 0) return "";
    int code = 0;
    const char* out = llir_exec_argv_status(argv, &code);
    if (code != 0) llir_set_err("command failed");
    return out;
}

LLIR_FN const char* llir_sh_exec_argv(int argc, const char* const* argv) {
    if (argc <= 0 || !argv) return "";
    int code = 0;
    const char* out = llir_exec_argv_status(argv, &code);
    if (code != 0) llir_set_err("command failed");
    return out;
}
#endif /* LLIR_OS_RUNTIME */
