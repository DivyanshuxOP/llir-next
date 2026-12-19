#include "llir_android_host.h"
#include <string.h>

static int llir_android_valid_kind(int32_t kind) {
    return kind >= 1 && kind <= 8;
}

void llir_android_host_init(LlirAndroidHostBridge* bridge) {
    if (!bridge) return;
    memset(bridge, 0, sizeof(*bridge));
    bridge->generation = 1U;
}

uint64_t llir_android_host_recreate(LlirAndroidHostBridge* bridge) {
    if (!bridge) return 0U;
    bridge->generation += 1U;
    bridge->head = 0U;
    bridge->count = 0U;
    bridge->callback = NULL;
    bridge->callback_user_data = NULL;
    bridge->callback_generation = 0U;
    return bridge->generation;
}

int32_t llir_android_host_set_callback(
    LlirAndroidHostBridge* bridge,
    LlirAndroidCallbackFn cb,
    void* user_data,
    uint64_t* out_handle_gen
) {
    if (!bridge || !cb) return LLIR_ANDROID_ERR_NO_CALLBACK;
    bridge->callback = cb;
    bridge->callback_user_data = user_data;
    bridge->callback_generation = bridge->generation;
    if (out_handle_gen) *out_handle_gen = bridge->callback_generation;
    return LLIR_ANDROID_OK;
}

int32_t llir_android_host_push(
    LlirAndroidHostBridge* bridge,
    int32_t kind,
    int32_t arg0,
    const char* label
) {
    if (!bridge || !llir_android_valid_kind(kind)) {
        return LLIR_ANDROID_ERR_INVALID_EVENT;
    }
    if (bridge->count >= LLIR_ANDROID_EVENT_CAP) {
        return LLIR_ANDROID_ERR_QUEUE_FULL;
    }
    size_t len = label ? strlen(label) : 0U;
    if (len > LLIR_ANDROID_LABEL_MAX) {
        return LLIR_ANDROID_ERR_LIMIT;
    }
    size_t tail = (bridge->head + bridge->count) % LLIR_ANDROID_EVENT_CAP;
    LlirAndroidEvent* slot = &bridge->queue[tail];
    memset(slot, 0, sizeof(*slot));
    slot->kind = kind;
    slot->arg0 = arg0;
    slot->seq = ++bridge->next_seq;
    slot->generation = bridge->generation;
    if (len > 0U) {
        memcpy(slot->label, label, len);
    }
    slot->label[len] = '\0';
    bridge->count += 1U;
    return LLIR_ANDROID_OK;
}

int32_t llir_android_host_dispatch_one(
    LlirAndroidHostBridge* bridge,
    uint64_t expected_handle_gen
) {
    if (!bridge || !bridge->callback) {
        return LLIR_ANDROID_ERR_NO_CALLBACK;
    }
    if (expected_handle_gen == 0U ||
        expected_handle_gen != bridge->generation ||
        bridge->callback_generation != bridge->generation) {
        return LLIR_ANDROID_ERR_STALE_HANDLE;
    }
    if (bridge->count == 0U) {
        return LLIR_ANDROID_ERR_QUEUE_EMPTY;
    }
    LlirAndroidEvent ev = bridge->queue[bridge->head];
    bridge->head = (bridge->head + 1U) % LLIR_ANDROID_EVENT_CAP;
    bridge->count -= 1U;
    if (ev.generation != bridge->generation) {
        return LLIR_ANDROID_ERR_STALE_HANDLE;
    }
    return bridge->callback(&ev, bridge->callback_user_data);
}
