#ifndef LLIR_ANDROID_UI_H
#define LLIR_ANDROID_UI_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#define LLIR_ANDROID_UI_MAX_NODES 32U
#define LLIR_ANDROID_UI_LABEL_MAX 127U

enum LlirAndroidUiStatus {
    LLIR_ANDROID_UI_OK = 0,
    LLIR_ANDROID_UI_ERR_INVALID = -30,
    LLIR_ANDROID_UI_ERR_FULL = -31,
    LLIR_ANDROID_UI_ERR_LIMIT = -32
};

typedef struct LlirAndroidUiNode {
    int32_t node_id;
    int32_t kind;
    int32_t enabled;
    char label[LLIR_ANDROID_UI_LABEL_MAX + 1U];
} LlirAndroidUiNode;

typedef struct LlirAndroidUiTree {
    uint64_t revision;
    size_t count;
    uint32_t dirty_mask;
    LlirAndroidUiNode nodes[LLIR_ANDROID_UI_MAX_NODES];
} LlirAndroidUiTree;

void llir_android_ui_reset(LlirAndroidUiTree* tree);
int32_t llir_android_ui_put_node(
    LlirAndroidUiTree* tree,
    int32_t node_id,
    int32_t kind,
    const char* label,
    int32_t enabled
);
void llir_android_ui_commit(LlirAndroidUiTree* tree);
uint32_t llir_android_ui_take_dirty_mask(LlirAndroidUiTree* tree);

#ifdef __cplusplus
}
#endif
#endif
