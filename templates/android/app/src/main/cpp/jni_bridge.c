#include <jni.h>
#include <stdio.h>
#include <string.h>
#ifdef __ANDROID__
#include <unistd.h>
#endif
#include "llir_module.h"
#include "llir_android_audio.h"
#include "llir_android_host.h"
#include "llir_android_ui.h"

static LlirAndroidHostBridge g_host_bridge;
static LlirAndroidUiTree g_ui_tree;
static uint64_t g_host_cb_gen = 0ULL;
static int32_t g_host_lifecycle_state = 0;
static int32_t g_nsd_resolved_count = 0;

static int32_t jni_lifecycle_callback(const LlirAndroidEvent* ev, void* user_data) {
    (void)user_data;
    if (!ev) return LLIR_ANDROID_ERR_INVALID_EVENT;
    LlirAbiValue args[2];
    memset(args, 0, sizeof(args));
    args[0].tag = LLIR_ABI_INT;
    args[0].as.integer = g_host_lifecycle_state;
    args[1].tag = LLIR_ABI_INT;
    args[1].as.integer = ev->kind;
    LlirAbiValue out;
    LlirAbiError err;
    if (llir_abi_lifecycle_step(args, 2, &out, &err) != LLIR_ABI_OK) {
        llir_abi_error_release(&err);
        return LLIR_ANDROID_ERR_INVALID_EVENT;
    }
    if (out.tag == LLIR_ABI_INT && out.as.integer >= 0) {
        g_host_lifecycle_state = out.as.integer;
    }
    llir_abi_value_release(&out);
    return LLIR_ANDROID_OK;
}

JNIEXPORT jstring JNICALL
Java_dev_llir_template_MainActivity_runSmoke(JNIEnv* env, jclass clazz) {
    (void)clazz;
    char msg[128];

    if (llir_abi_version() != LLIR_MODULE_ABI_VERSION) {
        snprintf(msg, sizeof(msg), "LLIR ABI version mismatch: got v%u, expected v%u",
                 (unsigned)llir_abi_version(), (unsigned)LLIR_MODULE_ABI_VERSION);
        return (*env)->NewStringUTF(env, msg);
    }
    if (llir_abi_init() != LLIR_ABI_OK) {
        return (*env)->NewStringUTF(env, "LLIR init failed");
    }

    LlirAbiValue add_args[2];
    memset(add_args, 0, sizeof(add_args));
    add_args[0].tag = LLIR_ABI_INT;
    add_args[0].as.integer = 20;
    add_args[1].tag = LLIR_ABI_INT;
    add_args[1].as.integer = 22;

    LlirAbiValue add_out;
    LlirAbiError err;
    if (llir_abi_add(add_args, 2, &add_out, &err) != LLIR_ABI_OK) {
        llir_abi_error_release(&err);
        llir_abi_thread_cleanup();
        return (*env)->NewStringUTF(env, "LLIR add failed");
    }

    LlirAbiValue echo_arg;
    memset(&echo_arg, 0, sizeof(echo_arg));
    echo_arg.tag = LLIR_ABI_UTF8;
    echo_arg.as.utf8.data = (const uint8_t*)"llir";
    echo_arg.as.utf8.len = 4;

    LlirAbiValue echo_out;
    if (llir_abi_echo(&echo_arg, 1, &echo_out, &err) != LLIR_ABI_OK) {
        llir_abi_error_release(&err);
        llir_abi_value_release(&add_out);
        llir_abi_thread_cleanup();
        return (*env)->NewStringUTF(env, "LLIR echo failed");
    }

    char echo_buf[64];
    size_t copy_len = echo_out.as.utf8.len < sizeof(echo_buf) - 1 ? echo_out.as.utf8.len : sizeof(echo_buf) - 1;
    memcpy(echo_buf, echo_out.as.utf8.data, copy_len);
    echo_buf[copy_len] = '\0';

    snprintf(
        msg,
        sizeof(msg),
        "LLIR ABI v%u OK: 20+22=%d, echo=%s",
        (unsigned)llir_abi_version(),
        (int)add_out.as.integer,
        echo_buf
    );

    llir_abi_value_release(&echo_out);
    llir_abi_value_release(&add_out);
    llir_abi_thread_cleanup();
    return (*env)->NewStringUTF(env, msg);
}

JNIEXPORT jint JNICALL
Java_dev_llir_template_MainActivity_probeLiveAAudioOutput(JNIEnv* env, jclass clazz) {
    (void)env;
    (void)clazz;
    LlirAndroidAudioStream st;
    if (llir_android_audio_init(&st, 48000, 1, 20) != LLIR_ANDROID_AUDIO_OK) {
        return -1;
    }
    llir_android_audio_set_foreground(&st, 1);
    uint8_t silence[1920];
    memset(silence, 0, sizeof(silence));
    int32_t rc = llir_android_audio_start_live_playback(&st);
    if (rc == LLIR_ANDROID_AUDIO_OK) {
        rc = llir_android_audio_playback_write_frame(&st, silence, sizeof(silence));
#ifdef __ANDROID__
        if (rc == LLIR_ANDROID_AUDIO_OK) {
            for (unsigned int attempt = 0; attempt < 100U; attempt++) {
                if (llir_android_audio_playback_pending_frames(&st) == 0U) break;
                usleep(10000);
            }
        }
#endif
        if (rc == LLIR_ANDROID_AUDIO_OK) {
            size_t queued = llir_android_audio_playback_pending_frames(&st);
            uint64_t callbacks = llir_android_audio_playback_callbacks(&st);
            if (callbacks == 0U) rc = LLIR_ANDROID_AUDIO_ERR_STATE;
            else if (queued != 0U) rc = -(int32_t)queued;
        }
    }
    llir_android_audio_shutdown(&st);
    return (jint)rc;
}

JNIEXPORT jint JNICALL
Java_dev_llir_template_MainActivity_probeLiveAAudioCapture(JNIEnv* env, jclass clazz) {
    (void)env;
    (void)clazz;
    LlirAndroidAudioStream st;
    if (llir_android_audio_init(&st, 48000, 1, 20) != LLIR_ANDROID_AUDIO_OK) {
        return -1;
    }
    llir_android_audio_set_permission(&st, 1);
    llir_android_audio_set_foreground(&st, 1);
    int32_t rc = llir_android_audio_start_live_capture(&st);
    if (rc != LLIR_ANDROID_AUDIO_OK) {
        llir_android_audio_shutdown(&st);
        return (jint)rc;
    }
#ifdef __ANDROID__
    usleep(1000000);
#endif
    int32_t captured = (int32_t)llir_android_audio_capture_queued_frames(&st);
    llir_android_audio_shutdown(&st);
    return (jint)captured;
}

JNIEXPORT jint JNICALL
Java_dev_llir_template_MainActivity_nativeInitHost(JNIEnv* env, jclass clazz) {
    (void)env;
    (void)clazz;
    if (llir_abi_version() != LLIR_MODULE_ABI_VERSION || llir_abi_init() != LLIR_ABI_OK) {
        return -1;
    }
    llir_android_host_init(&g_host_bridge);
    g_host_lifecycle_state = 0;
    return (jint)llir_android_host_set_callback(&g_host_bridge, jni_lifecycle_callback, NULL, &g_host_cb_gen);
}

JNIEXPORT jint JNICALL
Java_dev_llir_template_MainActivity_nativePushLifecycle(
    JNIEnv* env, jclass clazz, jint kind, jint arg0, jstring label
) {
    (void)clazz;
    const char* label_c = label ? (*env)->GetStringUTFChars(env, label, NULL) : "";
    int32_t rc = llir_android_host_push(&g_host_bridge, (int32_t)kind, (int32_t)arg0, label_c ? label_c : "");
    if (label && label_c) (*env)->ReleaseStringUTFChars(env, label, label_c);
    if (rc != LLIR_ANDROID_OK) return (jint)rc;
    rc = llir_android_host_dispatch_one(&g_host_bridge, g_host_cb_gen);
    return (rc == LLIR_ANDROID_OK) ? (jint)g_host_lifecycle_state : (jint)-rc;
}

JNIEXPORT jint JNICALL
Java_dev_llir_template_MainActivity_nativeRecreateHost(JNIEnv* env, jclass clazz) {
    (void)env;
    (void)clazz;
    uint64_t new_gen = llir_android_host_recreate(&g_host_bridge);
    llir_android_host_set_callback(&g_host_bridge, jni_lifecycle_callback, NULL, &g_host_cb_gen);
    return (jint)(new_gen > 0ULL ? 0 : -1);
}

JNIEXPORT void JNICALL
Java_dev_llir_template_MainActivity_nativeShutdownHost(JNIEnv* env, jclass clazz) {
    (void)env;
    (void)clazz;
    llir_android_host_recreate(&g_host_bridge);
    g_host_cb_gen = 0ULL;
    llir_abi_shutdown();
}

JNIEXPORT void JNICALL
Java_dev_llir_template_MainActivity_nativeOnNsdResolved(
    JNIEnv* env, jclass clazz, jstring name, jstring hostIp, jint port
) {
    (void)env;
    (void)clazz;
    (void)name;
    (void)hostIp;
    if (port > 0 && port <= 65535) {
        g_nsd_resolved_count++;
    }
}

JNIEXPORT jint JNICALL
Java_dev_llir_template_MainActivity_nativeNsdResolvedCount(JNIEnv* env, jclass clazz) {
    (void)env;
    (void)clazz;
    return (jint)g_nsd_resolved_count;
}

JNIEXPORT void JNICALL
Java_dev_llir_template_MainActivity_nativeUiReset(JNIEnv* env, jclass clazz) {
    (void)env;
    (void)clazz;
    llir_android_ui_reset(&g_ui_tree);
}

JNIEXPORT jint JNICALL
Java_dev_llir_template_MainActivity_nativeUiPutNode(
    JNIEnv* env, jclass clazz, jint nodeId, jint kind, jstring label, jboolean enabled
) {
    (void)clazz;
    const char* label_c = label ? (*env)->GetStringUTFChars(env, label, NULL) : "";
    int32_t rc = llir_android_ui_put_node(
        &g_ui_tree, (int32_t)nodeId, (int32_t)kind, label_c ? label_c : "", enabled ? 1 : 0
    );
    if (label && label_c) (*env)->ReleaseStringUTFChars(env, label, label_c);
    return (jint)rc;
}

JNIEXPORT jint JNICALL
Java_dev_llir_template_MainActivity_nativeUiCommitDirtyMask(JNIEnv* env, jclass clazz) {
    (void)env;
    (void)clazz;
    llir_android_ui_commit(&g_ui_tree);
    return (jint)llir_android_ui_take_dirty_mask(&g_ui_tree);
}
