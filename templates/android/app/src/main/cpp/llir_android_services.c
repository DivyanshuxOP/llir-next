#include "llir_android_services.h"
#include <string.h>

static void llir_secure_zero(void* ptr, size_t n) {
    volatile uint8_t* p = (volatile uint8_t*)ptr;
    while (n--) *p++ = 0U;
}

static int llir_has_encoded_dotdot(const char* s) {
    for (size_t i = 0; s[i] != '\0'; i++) {
        unsigned char c = (unsigned char)s[i];
        if (c < 0x20U || c == 0x7FU || c == '\\') return 1;
        if (s[i] == '.' && s[i + 1] == '.') return 1;
        if (s[i] == '%' && s[i + 1] == '2' && (s[i + 2] == 'e' || s[i + 2] == 'E')) {
            return 1;
        }
    }
    return 0;
}

void llir_android_svc_init(LlirAndroidSvcCtx* ctx, int32_t api_level) {
    if (!ctx) return;
    memset(ctx, 0, sizeof(*ctx));
    ctx->api_level = api_level;
    ctx->abi_active = 1;
}

void llir_android_svc_shutdown(LlirAndroidSvcCtx* ctx) {
    if (!ctx) return;
    llir_secure_zero(ctx->ks_vals, sizeof(ctx->ks_vals));
    llir_secure_zero(ctx->ks_keys, sizeof(ctx->ks_keys));
    ctx->ks_count = 0U;
    ctx->abi_active = 0;
}

int32_t llir_android_saf_check_uri(const LlirAndroidSvcCtx* ctx, const char* uri) {
    if (!ctx || !ctx->abi_active) return LLIR_ANDROID_SVC_ERR_SHUTDOWN;
    if (!ctx->has_saf_perm) return LLIR_ANDROID_SVC_ERR_PERM;
    if (!uri) return LLIR_ANDROID_SVC_ERR_INVALID;
    size_t len = strlen(uri);
    if (len < 11U || len > 512U || strncmp(uri, "content://", 10) != 0 || llir_has_encoded_dotdot(uri)) {
        return LLIR_ANDROID_SVC_ERR_INVALID;
    }
    return LLIR_ANDROID_SVC_OK;
}

int32_t llir_android_keystore_put(LlirAndroidSvcCtx* ctx, const char* key, const char* val) {
    if (!ctx || !ctx->abi_active) return LLIR_ANDROID_SVC_ERR_SHUTDOWN;
    if (!key || !val) return LLIR_ANDROID_SVC_ERR_INVALID;
    size_t klen = strlen(key);
    size_t vlen = strlen(val);
    if (klen == 0U || klen > LLIR_ANDROID_KS_KEY_MAX || vlen > LLIR_ANDROID_KS_VAL_MAX ||
        strchr(key, '/') != NULL || strchr(key, '\\') != NULL || strstr(key, "..") != NULL) {
        return LLIR_ANDROID_SVC_ERR_INVALID;
    }
    for (size_t i = 0; i < ctx->ks_count; i++) {
        if (strcmp(ctx->ks_keys[i], key) == 0) {
            memcpy(ctx->ks_vals[i], val, vlen);
            ctx->ks_vals[i][vlen] = '\0';
            return LLIR_ANDROID_SVC_OK;
        }
    }
    if (ctx->ks_count >= LLIR_ANDROID_KS_MAX_ENTRIES) return LLIR_ANDROID_SVC_ERR_FULL;
    size_t idx = ctx->ks_count++;
    memcpy(ctx->ks_keys[idx], key, klen);
    ctx->ks_keys[idx][klen] = '\0';
    memcpy(ctx->ks_vals[idx], val, vlen);
    ctx->ks_vals[idx][vlen] = '\0';
    return LLIR_ANDROID_SVC_OK;
}

int32_t llir_android_keystore_get(
    const LlirAndroidSvcCtx* ctx,
    const char* key,
    char* out_val,
    size_t out_cap
) {
    if (!ctx || !ctx->abi_active) return LLIR_ANDROID_SVC_ERR_SHUTDOWN;
    if (!key || !out_val || out_cap == 0U) return LLIR_ANDROID_SVC_ERR_INVALID;
    for (size_t i = 0; i < ctx->ks_count; i++) {
        if (strcmp(ctx->ks_keys[i], key) == 0) {
            size_t vlen = strlen(ctx->ks_vals[i]);
            if (vlen + 1U > out_cap) return LLIR_ANDROID_SVC_ERR_INVALID;
            memcpy(out_val, ctx->ks_vals[i], vlen + 1U);
            return LLIR_ANDROID_SVC_OK;
        }
    }
    return LLIR_ANDROID_SVC_ERR_NOT_FOUND;
}

int32_t llir_android_notify_post(
    LlirAndroidSvcCtx* ctx,
    const char* channel_id,
    const char* title
) {
    if (!ctx || !ctx->abi_active) return LLIR_ANDROID_SVC_ERR_SHUTDOWN;
    if (!channel_id || !channel_id[0] || !title || !title[0]) return LLIR_ANDROID_SVC_ERR_INVALID;
    if (ctx->api_level >= 33 && !ctx->has_notify_perm) {
        return LLIR_ANDROID_SVC_ERR_PERM;
    }
    ctx->notifications_posted += 1U;
    return LLIR_ANDROID_SVC_OK;
}

int32_t llir_android_work_enqueue(LlirAndroidSvcCtx* ctx, const char* task_name) {
    if (!ctx || !ctx->abi_active) return LLIR_ANDROID_SVC_ERR_SHUTDOWN;
    if (!task_name || !task_name[0]) return LLIR_ANDROID_SVC_ERR_INVALID;
    ctx->work_scheduled += 1U;
    return LLIR_ANDROID_SVC_OK;
}
