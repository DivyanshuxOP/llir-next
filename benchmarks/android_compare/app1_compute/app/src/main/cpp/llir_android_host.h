#ifndef LLIR_ANDROID_HOST_H
#define LLIR_ANDROID_HOST_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#define LLIR_ANDROID_EVENT_CAP 64U
#define LLIR_ANDROID_LABEL_MAX 127U

enum LlirAndroidHostStatus {
    LLIR_ANDROID_OK = 0,
    LLIR_ANDROID_ERR_INVALID_EVENT = 1,
    LLIR_ANDROID_ERR_QUEUE_FULL = 2,
    LLIR_ANDROID_ERR_QUEUE_EMPTY = 3,
    LLIR_ANDROID_ERR_NO_CALLBACK = 4,
    LLIR_ANDROID_ERR_STALE_HANDLE = 5,
    LLIR_ANDROID_ERR_LIMIT = 6
};

typedef struct LlirAndroidEvent {
    int32_t kind;
    int32_t arg0;
    uint64_t seq;
    uint64_t generation;
    char label[LLIR_ANDROID_LABEL_MAX + 1U];
} LlirAndroidEvent;

typedef int32_t (*LlirAndroidCallbackFn)(const LlirAndroidEvent* ev, void* user_data);

typedef struct LlirAndroidHostBridge {
    LlirAndroidEvent queue[LLIR_ANDROID_EVENT_CAP];
    size_t head;
    size_t count;
    uint64_t next_seq;
    uint64_t generation;
    LlirAndroidCallbackFn callback;
    void* callback_user_data;
    uint64_t callback_generation;
} LlirAndroidHostBridge;

void llir_android_host_init(LlirAndroidHostBridge* bridge);
uint64_t llir_android_host_recreate(LlirAndroidHostBridge* bridge);
int32_t llir_android_host_set_callback(
    LlirAndroidHostBridge* bridge,
    LlirAndroidCallbackFn cb,
    void* user_data,
    uint64_t* out_handle_gen
);
int32_t llir_android_host_push(
    LlirAndroidHostBridge* bridge,
    int32_t kind,
    int32_t arg0,
    const char* label
);
int32_t llir_android_host_dispatch_one(
    LlirAndroidHostBridge* bridge,
    uint64_t expected_handle_gen
);

#ifdef __cplusplus
}
#endif
#endif
