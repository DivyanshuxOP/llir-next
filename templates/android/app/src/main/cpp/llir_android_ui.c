#include "llir_android_ui.h"
#include <string.h>

void llir_android_ui_reset(LlirAndroidUiTree* tree) {
    if (!tree) return;
    tree->count = 0U;
    tree->dirty_mask = 0U;
}

int32_t llir_android_ui_put_node(
    LlirAndroidUiTree* tree,
    int32_t node_id,
    int32_t kind,
    const char* label,
    int32_t enabled
) {
    if (!tree || tree->count > LLIR_ANDROID_UI_MAX_NODES || node_id < 0 || kind < 1 || kind > 6) {
        return LLIR_ANDROID_UI_ERR_INVALID;
    }
    const char* safe_label = label ? label : "";
    size_t len = strlen(safe_label);
    if (len > LLIR_ANDROID_UI_LABEL_MAX) {
        return LLIR_ANDROID_UI_ERR_LIMIT;
    }
    int32_t norm_en = enabled ? 1 : 0;

    for (size_t i = 0; i < tree->count; i++) {
        if (tree->nodes[i].node_id == node_id) {
            LlirAndroidUiNode* n = &tree->nodes[i];
            if (n->kind == kind &&
                n->enabled == norm_en &&
                memcmp(n->label, safe_label, len + 1U) == 0) {
                return LLIR_ANDROID_UI_OK;
            }
            n->kind = kind;
            n->enabled = norm_en;
            if (len) memcpy(n->label, safe_label, len);
            n->label[len] = '\0';
            tree->dirty_mask |= (1U << (uint32_t)i);
            return LLIR_ANDROID_UI_OK;
        }
    }
    if (tree->count >= LLIR_ANDROID_UI_MAX_NODES) {
        return LLIR_ANDROID_UI_ERR_FULL;
    }
    size_t idx = tree->count++;
    LlirAndroidUiNode* n = &tree->nodes[idx];
    n->node_id = node_id;
    n->kind = kind;
    n->enabled = norm_en;
    if (len) memcpy(n->label, safe_label, len);
    n->label[len] = '\0';
    tree->dirty_mask |= (1U << (uint32_t)idx);
    return LLIR_ANDROID_UI_OK;
}

void llir_android_ui_commit(LlirAndroidUiTree* tree) {
    if (!tree) return;
    tree->revision += 1U;
}

uint32_t llir_android_ui_take_dirty_mask(LlirAndroidUiTree* tree) {
    if (!tree) return 0U;
    uint32_t mask = tree->dirty_mask;
    tree->dirty_mask = 0U;
    return mask;
}
