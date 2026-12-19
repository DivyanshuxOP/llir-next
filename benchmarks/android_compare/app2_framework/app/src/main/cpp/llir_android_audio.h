#ifndef LLIR_ANDROID_AUDIO_H
#define LLIR_ANDROID_AUDIO_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#define LLIR_ANDROID_AUDIO_QUEUE_CAP 16U
#define LLIR_ANDROID_AUDIO_MAX_FRAME_BYTES 3840U

enum LlirAndroidAudioStatus {
    LLIR_ANDROID_AUDIO_OK = 0,
    LLIR_ANDROID_AUDIO_ERR_PERM = -20,
    LLIR_ANDROID_AUDIO_ERR_BACKGROUND = -21,
    LLIR_ANDROID_AUDIO_ERR_STATE = -22,
    LLIR_ANDROID_AUDIO_ERR_INVALID = -23,
    LLIR_ANDROID_AUDIO_ERR_OVERFLOW = -24,
    LLIR_ANDROID_AUDIO_ERR_UNDERRUN = -25
};

typedef struct LlirAndroidAudioFrame {
    uint8_t data[LLIR_ANDROID_AUDIO_MAX_FRAME_BYTES];
    size_t len;
} LlirAndroidAudioFrame;

typedef struct LlirAndroidAudioStream {
    int32_t sample_rate;
    int32_t channels;
    int32_t frame_ms;
    size_t frame_bytes;
    int32_t has_record_perm;
    int32_t is_foreground;
    int32_t capturing;
    int32_t playing;
    uint32_t route_epoch;
    uint64_t overflow_count;
    uint64_t underrun_count;
    LlirAndroidAudioFrame ring[LLIR_ANDROID_AUDIO_QUEUE_CAP];
    size_t head;
    size_t count;
} LlirAndroidAudioStream;

int32_t llir_android_audio_init(
    LlirAndroidAudioStream* st,
    int32_t sample_rate,
    int32_t channels,
    int32_t frame_ms
);
int32_t llir_android_audio_reconfigure(
    LlirAndroidAudioStream* st,
    int32_t sample_rate,
    int32_t channels,
    int32_t frame_ms
);
void llir_android_audio_set_permission(LlirAndroidAudioStream* st, int32_t granted);
void llir_android_audio_set_foreground(LlirAndroidAudioStream* st, int32_t foreground);
void llir_android_audio_on_route_changed(LlirAndroidAudioStream* st);

int32_t llir_android_audio_start_capture(LlirAndroidAudioStream* st);
int32_t llir_android_audio_start_playback(LlirAndroidAudioStream* st);
void llir_android_audio_stop(LlirAndroidAudioStream* st);
void llir_android_audio_shutdown(LlirAndroidAudioStream* st);

int32_t llir_android_audio_push_frame(
    LlirAndroidAudioStream* st,
    const uint8_t* pcm,
    size_t len
);
int32_t llir_android_audio_pop_frame(
    LlirAndroidAudioStream* st,
    uint8_t* out_pcm,
    size_t out_cap,
    size_t* out_len
);

#ifdef __cplusplus
}
#endif
#endif
