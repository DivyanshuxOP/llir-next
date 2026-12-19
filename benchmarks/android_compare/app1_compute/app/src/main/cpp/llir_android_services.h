#ifndef LLIR_ANDROID_SERVICES_H
#define LLIR_ANDROID_SERVICES_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#define LLIR_ANDROID_KS_MAX_ENTRIES 32U
#define LLIR_ANDROID_KS_KEY_MAX 127U
#define LLIR_ANDROID_KS_VAL_MAX 511U

enum LlirAndroidSvcStatus {
    LLIR_ANDROID_SVC_OK = 0,
    LLIR_ANDROID_SVC_ERR_INVALID = -40,
    LLIR_ANDROID_SVC_ERR_PERM = -41,
    LLIR_ANDROID_SVC_ERR_FULL = -42,
    LLIR_ANDROID_SVC_ERR_NOT_FOUND = -43,
    LLIR_ANDROID_SVC_ERR_SHUTDOWN = -44
};

typedef struct LlirAndroidSvcCtx {
    int32_t api_level;
    int32_t has_saf_perm;
    int32_t has_notify_perm;
    int32_t abi_active;
    uint32_t notifications_posted;
    uint32_t work_scheduled;
    char ks_keys[LLIR_ANDROID_KS_MAX_ENTRIES][LLIR_ANDROID_KS_KEY_MAX + 1U];
    char ks_vals[LLIR_ANDROID_KS_MAX_ENTRIES][LLIR_ANDROID_KS_VAL_MAX + 1U];
    size_t ks_count;
} LlirAndroidSvcCtx;

void llir_android_svc_init(LlirAndroidSvcCtx* ctx, int32_t api_level);
void llir_android_svc_shutdown(LlirAndroidSvcCtx* ctx);
int32_t llir_android_saf_check_uri(const LlirAndroidSvcCtx* ctx, const char* uri);
int32_t llir_android_keystore_put(LlirAndroidSvcCtx* ctx, const char* key, const char* val);
int32_t llir_android_keystore_get(
    const LlirAndroidSvcCtx* ctx,
    const char* key,
    char* out_val,
    size_t out_cap
);
int32_t llir_android_notify_post(
    LlirAndroidSvcCtx* ctx,
    const char* channel_id,
    const char* title
);
int32_t llir_android_work_enqueue(LlirAndroidSvcCtx* ctx, const char* task_name);

#ifdef __cplusplus
}
#endif
#endif
