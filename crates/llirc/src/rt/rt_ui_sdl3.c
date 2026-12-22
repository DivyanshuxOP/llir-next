#include "rt_prelude.h"

#ifdef LLIR_OS_RUNTIME
#include <stdbool.h>
#include <stddef.h>

/* M4.1 SDL3 2D Window & Renderer Adapter (generational handles, hardened DLL load) */

#define LLIR_SDL_MAX_WINDOWS 64
#define LLIR_SDL_INIT_VIDEO  0x00000020u
#define LLIR_SDL_EVENT_QUIT  0x100u
#define LLIR_SDL_EVENT_WINDOW_CLOSE_REQUESTED 0x210u
#define LLIR_SDL_FRAME_BUCKETS 1001

typedef struct LlirSdlFRect {
    float x;
    float y;
    float w;
    float h;
} LlirSdlFRect;

/* SDL3 stable event prefixes. Native alignment accounts for pointer width. */
typedef struct LlirSdlEventHeader {
    uint32_t type, reserved;
    uint64_t timestamp;
    uint32_t window;
} LlirSdlEventHeader;

typedef union LlirSdlEventBuf {
    LlirSdlEventHeader header;
    struct { uint32_t type, reserved; uint64_t timestamp; uint32_t window; const char* text; } input;
    struct { uint32_t type, reserved; uint64_t timestamp; uint32_t window, which, scancode; } key;
    struct { uint32_t type, reserved; uint64_t timestamp; uint32_t window, which; float x, y; uint32_t direction; } wheel;
    uint8_t bytes[128];
    max_align_t align;
} LlirSdlEventBuf;

typedef struct LlirSdlCtx {
    void* lib;
    void* win;
    void* ren;
    uint32_t win_id;
    int did_init_video;
    bool quit;
    float wheel;
    char edits[1024];
    size_t edit_count;
    bool (*sdl_start_text_input)(void* window);
    const char* (*sdl_get_video_driver)(void);
    uint64_t frame_count;
    uint64_t first_frame_ns;
    uint64_t last_frame_ns;
    uint64_t* frame_histogram;
    uint32_t (*sdl_was_init)(uint32_t flags);
    bool (*sdl_init)(uint32_t flags);
    void* (*sdl_create_window)(const char* title, int w, int h, uint64_t flags);
    uint32_t (*sdl_get_window_id)(void* window);
    void* (*sdl_create_renderer)(void* window, const char* name);
    const char* (*sdl_get_renderer_name)(void* ren);
    bool (*sdl_poll_event)(void* event);
    bool (*sdl_set_draw_color)(void* ren, uint8_t r, uint8_t g, uint8_t b, uint8_t a);
    bool (*sdl_render_clear)(void* ren);
    bool (*sdl_render_fill_rect)(void* ren, const LlirSdlFRect* rect);
    bool (*sdl_render_fill_rects)(void* ren, const LlirSdlFRect* rects, int count);
    bool (*sdl_render_present)(void* ren);
    LlirSdlFRect batch_rects[256];
    int batch_count;
    uint8_t batch_r;
    uint8_t batch_g;
    uint8_t batch_b;
    bool (*sdl_render_debug_text)(void* ren, float x, float y, const char* str);
    bool (*sdl_set_render_vsync)(void* ren, int vsync);
    uint32_t (*sdl_get_mouse_state)(float* x, float* y);
    const bool* (*sdl_get_keyboard_state)(int* numkeys);
    void (*sdl_destroy_renderer)(void* ren);
    void (*sdl_destroy_window)(void* win);
    void (*sdl_quit)(void);
} LlirSdlCtx;

typedef struct LlirSdlSlot {
    int active;
    uint32_t gen;
    LlirSdlCtx* ctx;
} LlirSdlSlot;

LLIR_GLOBAL LlirSdlSlot g_llir_sdl_slots[LLIR_SDL_MAX_WINDOWS];
LLIR_GLOBAL int g_llir_sdl_active_count = 0;
LLIR_GLOBAL void* g_llir_sdl_active_lib = NULL;
LLIR_GLOBAL int g_llir_sdl_owns_video_init = 0;
LLIR_GLOBAL void (*g_llir_sdl_owned_quit)(void) = NULL;

#ifdef _WIN32
static CRITICAL_SECTION g_llir_sdl_cs;
static INIT_ONCE g_llir_sdl_once = INIT_ONCE_STATIC_INIT;
static BOOL CALLBACK llir_sdl_init_cs(PINIT_ONCE once, PVOID param, PVOID* ctx) {
    (void)once; (void)param; (void)ctx;
    InitializeCriticalSection(&g_llir_sdl_cs);
    return TRUE;
}
static void llir_sdl_lock(void) {
    InitOnceExecuteOnce(&g_llir_sdl_once, llir_sdl_init_cs, NULL, NULL);
    EnterCriticalSection(&g_llir_sdl_cs);
}
static void llir_sdl_unlock(void) {
    LeaveCriticalSection(&g_llir_sdl_cs);
}
#else
static pthread_mutex_t g_llir_sdl_mtx = PTHREAD_MUTEX_INITIALIZER;
static void llir_sdl_lock(void) { pthread_mutex_lock(&g_llir_sdl_mtx); }
static void llir_sdl_unlock(void) { pthread_mutex_unlock(&g_llir_sdl_mtx); }
#endif

static uint64_t llir_sdl_now_ns(void) {
#ifdef _WIN32
    LARGE_INTEGER freq, cnt;
    if (!QueryPerformanceFrequency(&freq) || freq.QuadPart <= 0) return 0;
    QueryPerformanceCounter(&cnt);
    return (uint64_t)((cnt.QuadPart * 1000000000LL) / freq.QuadPart);
#else
    struct timespec ts;
    if (clock_gettime(CLOCK_MONOTONIC, &ts) != 0) return 0;
    return (uint64_t)ts.tv_sec * 1000000000ULL + (uint64_t)ts.tv_nsec;
#endif
}

static int llir_sdl_load_sym(void* lib, const char* name, void* fp_out, size_t fp_size) {
#ifdef _WIN32
    FARPROC sym = GetProcAddress((HMODULE)lib, name);
    if (!sym) return 0;
    intptr_t addr = (intptr_t)sym;
    memcpy(fp_out, &addr, fp_size);
    return 1;
#else
    void* sym = dlsym(lib, name);
    if (!sym) return 0;
    intptr_t addr = (intptr_t)sym;
    memcpy(fp_out, &addr, fp_size);
    return 1;
#endif
}

static void* llir_sdl_load_lib(const char* env_path) {
#ifdef _WIN32
    if (env_path && env_path[0] != '\0') {
        if (strchr(env_path, '\\') || strchr(env_path, '/')) {
            char full[MAX_PATH];
            DWORD n = GetFullPathNameA(env_path, MAX_PATH, full, NULL);
            if (n == 0 || n >= MAX_PATH) return NULL;
            return (void*)LoadLibraryExA(
                full, NULL, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32);
        }
        return (void*)LoadLibraryExA(
            env_path, NULL, LOAD_LIBRARY_SEARCH_APPLICATION_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32);
    }
    return (void*)LoadLibraryExA(
        "SDL3.dll", NULL, LOAD_LIBRARY_SEARCH_APPLICATION_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32);
#else
    const char* path = (env_path && env_path[0] != '\0') ? env_path : "libSDL3.so.0";
    return dlopen(path, RTLD_NOW | RTLD_LOCAL);
#endif
}

static void llir_sdl_unload_lib(void* lib) {
    if (!lib) return;
#ifdef _WIN32
    FreeLibrary((HMODULE)lib);
#else
    dlclose(lib);
#endif
}

static uint8_t llir_sdl_clamp_u8(int v) {
    if (v < 0) return 0;
    if (v > 255) return 255;
    return (uint8_t)v;
}

static int64_t llir_sdl_pack_handle(uint32_t idx, uint32_t gen) {
    return (int64_t)(((uint64_t)gen << 32) | (uint64_t)(idx + 1u));
}

static int llir_sdl_unpack_handle(LlirVal handle, uint32_t* idx_out, uint32_t* gen_out) {
    if (handle.tag != LLIR_VAL_SDL_WIN || handle.i == 0) return 0;
    uint64_t raw = (uint64_t)handle.i;
    uint32_t slot_one = (uint32_t)(raw & 0xFFFFFFFFULL);
    uint32_t gen = (uint32_t)(raw >> 32);
    if (slot_one == 0 || gen == 0) return 0;
    uint32_t idx = slot_one - 1u;
    if (idx >= LLIR_SDL_MAX_WINDOWS) return 0;
    *idx_out = idx;
    *gen_out = gen;
    return 1;
}

static LlirSdlCtx* llir_sdl_lookup_locked(LlirVal handle) {
    uint32_t idx = 0, gen = 0;
    if (!llir_sdl_unpack_handle(handle, &idx, &gen)) return NULL;
    LlirSdlSlot* slot = &g_llir_sdl_slots[idx];
    if (!slot->active || slot->gen != gen) return NULL;
    return slot->ctx;
}

static int llir_sdl_shutdown_owned_video_if_idle(void) {
    if (g_llir_sdl_active_count != 0 || !g_llir_sdl_owns_video_init) return 0;
    if (g_llir_sdl_owned_quit) g_llir_sdl_owned_quit();
    g_llir_sdl_owned_quit = NULL;
    g_llir_sdl_owns_video_init = 0;
    g_llir_sdl_active_lib = NULL;
    return 1;
}

LLIR_FN LlirVal llir_sdl_open(const char* title, int width, int height) {
    if (width <= 0 || height <= 0) {
        return llir_result_fail("sdl window dimensions must be positive");
    }
    void* lib = llir_sdl_load_lib(getenv("LLIR_SDL3_PATH"));
    if (!lib) {
        return llir_result_fail("failed to load SDL3 shared library");
    }

    LlirSdlCtx* ctx = (LlirSdlCtx*)calloc(1, sizeof(LlirSdlCtx));
    if (!ctx) {
        llir_sdl_unload_lib(lib);
        return llir_result_fail("out of memory");
    }
    ctx->lib = lib;

    if (!llir_sdl_load_sym(lib, "SDL_Init", &ctx->sdl_init, sizeof(ctx->sdl_init)) ||
        !llir_sdl_load_sym(lib, "SDL_CreateWindow", &ctx->sdl_create_window, sizeof(ctx->sdl_create_window)) ||
        !llir_sdl_load_sym(lib, "SDL_CreateRenderer", &ctx->sdl_create_renderer, sizeof(ctx->sdl_create_renderer)) ||
        !llir_sdl_load_sym(lib, "SDL_PollEvent", &ctx->sdl_poll_event, sizeof(ctx->sdl_poll_event)) ||
        !llir_sdl_load_sym(lib, "SDL_SetRenderDrawColor", &ctx->sdl_set_draw_color, sizeof(ctx->sdl_set_draw_color)) ||
        !llir_sdl_load_sym(lib, "SDL_RenderClear", &ctx->sdl_render_clear, sizeof(ctx->sdl_render_clear)) ||
        !llir_sdl_load_sym(lib, "SDL_RenderFillRect", &ctx->sdl_render_fill_rect, sizeof(ctx->sdl_render_fill_rect)) ||
        !llir_sdl_load_sym(lib, "SDL_RenderPresent", &ctx->sdl_render_present, sizeof(ctx->sdl_render_present)) ||
        !llir_sdl_load_sym(lib, "SDL_DestroyRenderer", &ctx->sdl_destroy_renderer, sizeof(ctx->sdl_destroy_renderer)) ||
        !llir_sdl_load_sym(lib, "SDL_DestroyWindow", &ctx->sdl_destroy_window, sizeof(ctx->sdl_destroy_window)) ||
        !llir_sdl_load_sym(lib, "SDL_Quit", &ctx->sdl_quit, sizeof(ctx->sdl_quit))) {
        free(ctx);
        llir_sdl_unload_lib(lib);
        return llir_result_fail("missing required SDL3 symbol");
    }
    (void)llir_sdl_load_sym(lib, "SDL_StartTextInput", &ctx->sdl_start_text_input, sizeof(ctx->sdl_start_text_input));
    (void)llir_sdl_load_sym(lib, "SDL_GetCurrentVideoDriver", &ctx->sdl_get_video_driver, sizeof(ctx->sdl_get_video_driver));
    (void)llir_sdl_load_sym(lib, "SDL_WasInit", &ctx->sdl_was_init, sizeof(ctx->sdl_was_init));
    (void)llir_sdl_load_sym(lib, "SDL_GetWindowID", &ctx->sdl_get_window_id, sizeof(ctx->sdl_get_window_id));
    (void)llir_sdl_load_sym(lib, "SDL_GetRendererName", &ctx->sdl_get_renderer_name, sizeof(ctx->sdl_get_renderer_name));
    (void)llir_sdl_load_sym(lib, "SDL_RenderFillRects", &ctx->sdl_render_fill_rects, sizeof(ctx->sdl_render_fill_rects));
    (void)llir_sdl_load_sym(lib, "SDL_RenderDebugText", &ctx->sdl_render_debug_text, sizeof(ctx->sdl_render_debug_text));
    (void)llir_sdl_load_sym(lib, "SDL_SetRenderVSync", &ctx->sdl_set_render_vsync, sizeof(ctx->sdl_set_render_vsync));
    (void)llir_sdl_load_sym(lib, "SDL_GetMouseState", &ctx->sdl_get_mouse_state, sizeof(ctx->sdl_get_mouse_state));
    (void)llir_sdl_load_sym(lib, "SDL_GetKeyboardState", &ctx->sdl_get_keyboard_state, sizeof(ctx->sdl_get_keyboard_state));

    llir_sdl_lock();
    if (g_llir_sdl_active_count > 0 && g_llir_sdl_active_lib != lib) {
        llir_sdl_unlock();
        free(ctx);
        llir_sdl_unload_lib(lib);
        return llir_result_fail("all active SDL3 windows must use the same library");
    }
    int already_init = ctx->sdl_was_init ? ((ctx->sdl_was_init(LLIR_SDL_INIT_VIDEO) & LLIR_SDL_INIT_VIDEO) != 0) : (g_llir_sdl_active_count > 0);
    if (!already_init) {
        if (!ctx->sdl_init(LLIR_SDL_INIT_VIDEO)) {
            llir_sdl_unlock();
            free(ctx);
            llir_sdl_unload_lib(lib);
            return llir_result_fail("SDL_Init(SDL_INIT_VIDEO) failed");
        }
        ctx->did_init_video = 1;
        g_llir_sdl_owns_video_init = 1;
        g_llir_sdl_owned_quit = ctx->sdl_quit;
    }

    const char* hidden_env = getenv("LLIR_SDL3_HIDDEN");
    uint64_t win_flags = (hidden_env && strcmp(hidden_env, "1") == 0) ? 0x00000008ULL : 0ULL;
    ctx->win = ctx->sdl_create_window(title ? title : "LLIR SDL3", width, height, win_flags);
    if (!ctx->win) {
        (void)llir_sdl_shutdown_owned_video_if_idle();
        llir_sdl_unlock();
        free(ctx);
        llir_sdl_unload_lib(lib);
        return llir_result_fail("SDL_CreateWindow failed");
    }
    if (ctx->sdl_get_window_id) {
        ctx->win_id = ctx->sdl_get_window_id(ctx->win);
    }

    if (ctx->sdl_start_text_input) ctx->sdl_start_text_input(ctx->win);
    ctx->ren = ctx->sdl_create_renderer(ctx->win, NULL);
    if (!ctx->ren) {
        ctx->sdl_destroy_window(ctx->win);
        (void)llir_sdl_shutdown_owned_video_if_idle();
        llir_sdl_unlock();
        free(ctx);
        llir_sdl_unload_lib(lib);
        return llir_result_fail("SDL_CreateRenderer failed");
    }

    int slot_idx = -1;
    for (int i = 0; i < LLIR_SDL_MAX_WINDOWS; i++) {
        if (!g_llir_sdl_slots[i].active) {
            slot_idx = i;
            break;
        }
    }
    if (slot_idx < 0) {
        ctx->sdl_destroy_renderer(ctx->ren);
        ctx->sdl_destroy_window(ctx->win);
        (void)llir_sdl_shutdown_owned_video_if_idle();
        llir_sdl_unlock();
        free(ctx);
        llir_sdl_unload_lib(lib);
        return llir_result_fail("too many active SDL3 windows");
    }

    if (g_llir_sdl_slots[slot_idx].gen == 0) g_llir_sdl_slots[slot_idx].gen = 1;
    g_llir_sdl_slots[slot_idx].active = 1;
    g_llir_sdl_slots[slot_idx].ctx = ctx;
    g_llir_sdl_active_count++;
    if (g_llir_sdl_active_count == 1) g_llir_sdl_active_lib = lib;
    int64_t packed = llir_sdl_pack_handle((uint32_t)slot_idx, g_llir_sdl_slots[slot_idx].gen);

    const char* bench_env = getenv("LLIR_SDL3_BENCH");
    if (bench_env && strcmp(bench_env, "1") == 0) {
        const char* driver = ctx->sdl_get_video_driver ? ctx->sdl_get_video_driver() : NULL;
        printf("[SDL3_VIDEO_DRIVER:%s]\n", driver ? driver : "unknown");
        const char* rname = ctx->sdl_get_renderer_name ? ctx->sdl_get_renderer_name(ctx->ren) : "unknown";
        printf("[SDL3_RENDERER:%s]\n", rname ? rname : "unknown");
    }
    const char* profile = getenv("LLIR_SDL3_FRAME_PROFILE");
    if (profile && strcmp(profile, "1") == 0)
        ctx->frame_histogram = (uint64_t*)calloc(LLIR_SDL_FRAME_BUCKETS, sizeof(uint64_t));
    llir_sdl_unlock();
    LlirVal v = { .tag = LLIR_VAL_SDL_WIN, .i = packed };
    return llir_result_ok(v);
}

LLIR_FN int llir_sdl_poll_quit(LlirVal handle) {
    llir_sdl_lock();
    LlirSdlCtx* ctx = llir_sdl_lookup_locked(handle);
    if (!ctx || !ctx->sdl_poll_event) {
        llir_sdl_unlock();
        return 1;
    }
    LlirSdlEventBuf ev;
    memset(&ev, 0, sizeof(ev));
    while (ctx->sdl_poll_event(ev.bytes)) {
        /* SDL has one queue for all windows. Keep each frame's events with its owner. */
        for (int i = 0; i < LLIR_SDL_MAX_WINDOWS; ++i) {
            LlirSdlCtx* dst = g_llir_sdl_slots[i].ctx;
            if (!dst) continue;
            if (ev.header.type == LLIR_SDL_EVENT_QUIT) {
                dst->quit = true;
                continue;
            }
            if (dst->win_id ? dst->win_id != ev.header.window : dst != ctx) continue;
            switch (ev.header.type) {
            case LLIR_SDL_EVENT_WINDOW_CLOSE_REQUESTED:
                dst->quit = true;
                break;
            case 0x300: /* SDL_EVENT_KEY_DOWN, SDL_SCANCODE_BACKSPACE */
                if (ev.key.scancode == 42 && dst->edit_count < sizeof(dst->edits))
                    dst->edits[dst->edit_count++] = '\b';
                break;
            case 0x303: /* SDL_EVENT_TEXT_INPUT, transient SDL-owned pointer */
                for (const char* p = ev.input.text; p && *p && dst->edit_count < sizeof(dst->edits); ++p)
                    if (*p >= ' ' && *p <= '~') dst->edits[dst->edit_count++] = *p;
                break;
            case 0x403: /* SDL_EVENT_MOUSE_WHEEL */
                dst->wheel += ev.wheel.direction == 1 ? -ev.wheel.y : ev.wheel.y;
                break;
            }
        }
    }
    int quit = ctx->quit;
    llir_sdl_unlock();
    return quit;
}

LLIR_FN int llir_sdl_wheel(LlirVal handle) {
    llir_sdl_lock();
    LlirSdlCtx* ctx = llir_sdl_lookup_locked(handle);
    int steps = 0;
    if (ctx) {
        if (ctx->wheel >= -32767 && ctx->wheel <= 32767) steps = (int)ctx->wheel;
        else ctx->wheel = 0;
        ctx->wheel -= steps;
    }
    llir_sdl_unlock();
    return steps;
}

LLIR_FN const char* llir_sdl_edit(LlirVal handle, const char* value, int limit) {
    if (!value) value = "";
    if (limit <= 0) return "";
    llir_sdl_lock();
    LlirSdlCtx* ctx = llir_sdl_lookup_locked(handle);
    if (!ctx || !ctx->edit_count) {
        llir_sdl_unlock();
        return value;
    }
    size_t len = strlen(value);
    size_t capacity = len + ctx->edit_count + 1;
    char* out = (char*)llir_scratch_alloc(capacity);
    if (out) {
        memcpy(out, value, len);
        for (size_t i = 0; i < ctx->edit_count; ++i) {
            if (ctx->edits[i] == '\b') {
                if (len) {
                    --len;
                    while (len && (out[len] & 0xc0) == 0x80) --len;
                }
            } else if (len < (size_t)limit) out[len++] = ctx->edits[i];
        }
        out[len] = 0;
    }
    ctx->edit_count = 0;
    llir_sdl_unlock();
    return out ? out : value;
}

static int llir_sdl_flush_batch(LlirSdlCtx* ctx) {
    if (!ctx || !ctx->ren || ctx->batch_count <= 0) return 1;
    ctx->sdl_set_draw_color(ctx->ren, ctx->batch_r, ctx->batch_g, ctx->batch_b, 255);
    int ok = 1;
    if (ctx->sdl_render_fill_rects) {
        ok = ctx->sdl_render_fill_rects(ctx->ren, ctx->batch_rects, ctx->batch_count) ? 1 : 0;
    } else {
        for (int i = 0; i < ctx->batch_count; i++) {
            if (!ctx->sdl_render_fill_rect(ctx->ren, &ctx->batch_rects[i])) ok = 0;
        }
    }
    ctx->batch_count = 0;
    return ok;
}

LLIR_FN int llir_sdl_clear(LlirVal handle, int r, int g, int b) {
    llir_sdl_lock();
    LlirSdlCtx* ctx = llir_sdl_lookup_locked(handle);
    if (!ctx || !ctx->ren) {
        llir_sdl_unlock();
        return 0;
    }
    ctx->batch_count = 0;
    ctx->sdl_set_draw_color(ctx->ren, llir_sdl_clamp_u8(r), llir_sdl_clamp_u8(g), llir_sdl_clamp_u8(b), 255);
    int ok = ctx->sdl_render_clear(ctx->ren) ? 1 : 0;
    llir_sdl_unlock();
    return ok;
}

LLIR_FN int llir_sdl_rect(LlirVal handle, int x, int y, int w, int h, int r, int g, int b) {
    llir_sdl_lock();
    LlirSdlCtx* ctx = llir_sdl_lookup_locked(handle);
    if (!ctx || !ctx->ren) {
        llir_sdl_unlock();
        return 0;
    }
    if (w <= 0 || h <= 0) {
        llir_sdl_unlock();
        return 1;
    }
    uint8_t r8 = llir_sdl_clamp_u8(r);
    uint8_t g8 = llir_sdl_clamp_u8(g);
    uint8_t b8 = llir_sdl_clamp_u8(b);
    int ok = 1;
    if (ctx->batch_count > 0 &&
        (ctx->batch_count >= 256 || ctx->batch_r != r8 || ctx->batch_g != g8 || ctx->batch_b != b8)) {
        ok = llir_sdl_flush_batch(ctx);
    }
    if (ctx->batch_count == 0) {
        ctx->batch_r = r8;
        ctx->batch_g = g8;
        ctx->batch_b = b8;
    }
    LlirSdlFRect rect = { (float)x, (float)y, (float)w, (float)h };
    ctx->batch_rects[ctx->batch_count++] = rect;
    llir_sdl_unlock();
    return ok;
}

LLIR_FN int llir_sdl_present(LlirVal handle) {
    llir_sdl_lock();
    LlirSdlCtx* ctx = llir_sdl_lookup_locked(handle);
    if (!ctx || !ctx->ren) {
        llir_sdl_unlock();
        return 0;
    }
    if (ctx->frame_count == 0) {
        ctx->first_frame_ns = llir_sdl_now_ns();
    }
    llir_sdl_flush_batch(ctx);
    int ok = ctx->sdl_render_present(ctx->ren) ? 1 : 0;
    uint64_t now = llir_sdl_now_ns();
    if (ctx->frame_histogram && ctx->frame_count && now >= ctx->last_frame_ns) {
        uint64_t delta = now - ctx->last_frame_ns;
        /* Upper bounds in 0.1 ms units. Last bucket contains intervals over 100 ms. */
        uint64_t bucket = delta / 100000u + (delta % 100000u != 0);
        if (bucket >= LLIR_SDL_FRAME_BUCKETS) bucket = LLIR_SDL_FRAME_BUCKETS - 1;
        ctx->frame_histogram[bucket]++;
    }
    ctx->last_frame_ns = now;
    ctx->frame_count++;
    ctx->edit_count = 0;
    if (ctx->wheel >= 1 || ctx->wheel <= -1) ctx->wheel = 0;
    llir_sdl_unlock();
    return ok;
}

LLIR_FN int llir_sdl_close(LlirVal handle) {
    llir_sdl_lock();
    uint32_t idx = 0, gen = 0;
    if (!llir_sdl_unpack_handle(handle, &idx, &gen)) {
        llir_sdl_unlock();
        return 0;
    }
    LlirSdlSlot* slot = &g_llir_sdl_slots[idx];
    if (!slot->active || slot->gen != gen || !slot->ctx) {
        llir_sdl_unlock();
        return 0;
    }
    LlirSdlCtx* ctx = slot->ctx;
    slot->active = 0;
    slot->ctx = NULL;
    slot->gen++;
    if (slot->gen == 0) slot->gen = 1;
    if (g_llir_sdl_active_count > 0) g_llir_sdl_active_count--;
    int remaining = g_llir_sdl_active_count;

    const char* bench_env = getenv("LLIR_SDL3_BENCH");
    if (bench_env && strcmp(bench_env, "1") == 0 && ctx->frame_count > 0) {
        uint64_t elapsed_ns = (ctx->last_frame_ns > ctx->first_frame_ns)
            ? (ctx->last_frame_ns - ctx->first_frame_ns)
            : 0;
        double loop_ms = (double)elapsed_ns / 1000000.0;
        double avg_frame_ms = loop_ms / (double)ctx->frame_count;
        double fps = (elapsed_ns > 0) ? ((double)ctx->frame_count * 1000000000.0 / (double)elapsed_ns) : 0.0;
        printf("[SDL3_FRAME_STATS frames=%llu loop_ms=%.2f avg_frame_ms=%.3f fps=%.1f]\n",
               (unsigned long long)ctx->frame_count, loop_ms, avg_frame_ms, fps);
    }

    if (ctx->frame_histogram) {
        uint64_t total = 0, cumulative = 0;
        double p95 = -1, p99 = -1;
        for (int i = 0; i < LLIR_SDL_FRAME_BUCKETS; ++i) total += ctx->frame_histogram[i];
        for (int i = 0; i < LLIR_SDL_FRAME_BUCKETS; ++i) {
            cumulative += ctx->frame_histogram[i];
            if (total && p95 < 0 && cumulative >= (total * 95 + 99) / 100)
                p95 = i == LLIR_SDL_FRAME_BUCKETS - 1 ? -2 : i / 10.0;
            if (total && p99 < 0 && cumulative >= (total * 99 + 99) / 100)
                p99 = i == LLIR_SDL_FRAME_BUCKETS - 1 ? -2 : i / 10.0;
        }
        printf("[SDL3_FRAME_PROFILE samples=%llu p95_upper_ms=%.1f p99_upper_ms=%.1f]\n",
               (unsigned long long)total, p95, p99);
        free(ctx->frame_histogram);
    }
    if (ctx->ren && ctx->sdl_destroy_renderer) ctx->sdl_destroy_renderer(ctx->ren);
    if (ctx->win && ctx->sdl_destroy_window) ctx->sdl_destroy_window(ctx->win);
    int video_shutdown = remaining == 0 ? llir_sdl_shutdown_owned_video_if_idle() : 0;
    if (bench_env && strcmp(bench_env, "1") == 0 && remaining == 0) {
        printf("[SDL3_VIDEO_SHUTDOWN:%s]\n", video_shutdown ? "performed" : "not-owned");
    }
    llir_sdl_unload_lib(ctx->lib);
    free(ctx);
    llir_sdl_unlock();
    return 1;
}

LLIR_FN int llir_sdl_text(LlirVal handle, const char* text, int x, int y, int r, int g, int b) {
    llir_sdl_lock();
    LlirSdlCtx* ctx = llir_sdl_lookup_locked(handle);
    if (!ctx || !ctx->ren || !ctx->sdl_render_debug_text || !text) {
        llir_sdl_unlock();
        return 0;
    }
    llir_sdl_flush_batch(ctx);
    ctx->sdl_set_draw_color(ctx->ren, llir_sdl_clamp_u8(r), llir_sdl_clamp_u8(g), llir_sdl_clamp_u8(b), 255);
    int ok = ctx->sdl_render_debug_text(ctx->ren, (float)x, (float)y, text) ? 1 : 0;
    llir_sdl_unlock();
    return ok;
}

LLIR_FN int llir_sdl_set_vsync(LlirVal handle, int mode) {
    llir_sdl_lock();
    LlirSdlCtx* ctx = llir_sdl_lookup_locked(handle);
    if (!ctx || !ctx->ren || !ctx->sdl_set_render_vsync) {
        llir_sdl_unlock();
        return 0;
    }
    int ok = ctx->sdl_set_render_vsync(ctx->ren, mode) ? 1 : 0;
    llir_sdl_unlock();
    return ok;
}

LLIR_FN int llir_sdl_mouse_x(LlirVal handle) {
    llir_sdl_lock();
    LlirSdlCtx* ctx = llir_sdl_lookup_locked(handle);
    if (!ctx || !ctx->sdl_get_mouse_state) {
        llir_sdl_unlock();
        return 0;
    }
    float mx = 0.0f, my = 0.0f;
    (void)ctx->sdl_get_mouse_state(&mx, &my);
    llir_sdl_unlock();
    return (int)mx;
}

LLIR_FN int llir_sdl_mouse_y(LlirVal handle) {
    llir_sdl_lock();
    LlirSdlCtx* ctx = llir_sdl_lookup_locked(handle);
    if (!ctx || !ctx->sdl_get_mouse_state) {
        llir_sdl_unlock();
        return 0;
    }
    float mx = 0.0f, my = 0.0f;
    (void)ctx->sdl_get_mouse_state(&mx, &my);
    llir_sdl_unlock();
    return (int)my;
}

LLIR_FN int llir_sdl_mouse_down(LlirVal handle) {
    llir_sdl_lock();
    LlirSdlCtx* ctx = llir_sdl_lookup_locked(handle);
    if (!ctx || !ctx->sdl_get_mouse_state) {
        llir_sdl_unlock();
        return 0;
    }
    uint32_t mask = ctx->sdl_get_mouse_state(NULL, NULL);
    llir_sdl_unlock();
    return (mask & 1u) ? 1 : 0;
}

LLIR_FN int llir_sdl_key_down(LlirVal handle, int scancode) {
    llir_sdl_lock();
    LlirSdlCtx* ctx = llir_sdl_lookup_locked(handle);
    if (!ctx || !ctx->sdl_get_keyboard_state || scancode < 0) {
        llir_sdl_unlock();
        return 0;
    }
    int numkeys = 0;
    const bool* keys = ctx->sdl_get_keyboard_state(&numkeys);
    int down = (keys && scancode < numkeys && keys[scancode]) ? 1 : 0;
    llir_sdl_unlock();
    return down;
}

#else
LLIR_FN LlirVal llir_sdl_open(const char* title, int width, int height) {
    (void)title; (void)width; (void)height;
    return llir_result_fail("sdl3 requires OS runtime");
}
LLIR_FN int llir_sdl_poll_quit(LlirVal handle) { (void)handle; return 1; }
LLIR_FN int llir_sdl_clear(LlirVal handle, int r, int g, int b) { (void)handle; (void)r; (void)g; (void)b; return 0; }
LLIR_FN int llir_sdl_rect(LlirVal handle, int x, int y, int w, int h, int r, int g, int b) { (void)handle; (void)x; (void)y; (void)w; (void)h; (void)r; (void)g; (void)b; return 0; }
LLIR_FN int llir_sdl_present(LlirVal handle) { (void)handle; return 0; }
LLIR_FN int llir_sdl_close(LlirVal handle) { (void)handle; return 0; }
LLIR_FN int llir_sdl_text(LlirVal handle, const char* text, int x, int y, int r, int g, int b) { (void)handle; (void)text; (void)x; (void)y; (void)r; (void)g; (void)b; return 0; }
LLIR_FN int llir_sdl_set_vsync(LlirVal handle, int mode) { (void)handle; (void)mode; return 0; }
LLIR_FN int llir_sdl_mouse_x(LlirVal handle) { (void)handle; return 0; }
LLIR_FN int llir_sdl_mouse_y(LlirVal handle) { (void)handle; return 0; }
LLIR_FN int llir_sdl_mouse_down(LlirVal handle) { (void)handle; return 0; }
LLIR_FN int llir_sdl_wheel(LlirVal handle) { (void)handle; return 0; }
LLIR_FN const char* llir_sdl_edit(LlirVal handle, const char* value, int limit) { (void)handle; (void)limit; return value; }
LLIR_FN int llir_sdl_key_down(LlirVal handle, int scancode) { (void)handle; (void)scancode; return 0; }
#endif
