#ifndef LLIR_ANDROID_AUDIO_H
#define LLIR_ANDROID_AUDIO_H

#include <stddef.h>
#include <stdint.h>
#include <stdatomic.h>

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
    uint64_t enqueued_monotonic_ns;
} LlirAndroidAudioFrame;

typedef struct LlirAndroidAudioQueue {
    LlirAndroidAudioFrame ring[LLIR_ANDROID_AUDIO_QUEUE_CAP];
    atomic_size_t head;
    atomic_size_t tail;
    atomic_uint_fast64_t overflow_count;
    atomic_uint_fast64_t underrun_count;
} LlirAndroidAudioQueue;

typedef struct LlirAndroidAudioStream {
    int32_t sample_rate;
    int32_t channels;
    int32_t frame_ms;
    size_t frame_bytes;
    atomic_int_least32_t has_record_perm;
    atomic_int_least32_t is_foreground;
    atomic_int_least32_t capturing;
    atomic_int_least32_t playing;
    atomic_uint_least32_t route_epoch;
    atomic_uint_least32_t playback_stage_pending;
    atomic_uint_fast64_t playback_callback_count;
    atomic_uint_fast64_t playback_latency_samples;
    atomic_uint_fast64_t playback_latency_total_ns;
    atomic_uint_fast64_t playback_latency_max_ns;
    /* Capture is callback -> host. Playback is host -> callback. */
    LlirAndroidAudioQueue capture_queue;
    LlirAndroidAudioQueue playback_queue;
    void* aaudio_in;
    void* aaudio_out;
    uint8_t cap_stage[LLIR_ANDROID_AUDIO_MAX_FRAME_BYTES];
    size_t cap_stage_len;
    uint8_t play_stage[LLIR_ANDROID_AUDIO_MAX_FRAME_BYTES];
    size_t play_stage_len;
    size_t play_stage_offset;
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
int32_t llir_android_audio_start_live_capture(LlirAndroidAudioStream* st);
int32_t llir_android_audio_start_live_playback(LlirAndroidAudioStream* st);
void llir_android_audio_stop_capture(LlirAndroidAudioStream* st);
void llir_android_audio_stop_playback(LlirAndroidAudioStream* st);
void llir_android_audio_stop(LlirAndroidAudioStream* st);
void llir_android_audio_shutdown(LlirAndroidAudioStream* st);

/* Host/network producer to the output callback. Input bytes are copied. */
int32_t llir_android_audio_playback_write_frame(
    LlirAndroidAudioStream* st,
    const uint8_t* pcm,
    size_t len
);
/* Input callback to host/network consumer. Output bytes are copied. */
int32_t llir_android_audio_capture_read_frame(
    LlirAndroidAudioStream* st,
    uint8_t* out_pcm,
    size_t out_cap,
    size_t* out_len
);
size_t llir_android_audio_capture_queued_frames(const LlirAndroidAudioStream* st);
size_t llir_android_audio_playback_queued_frames(const LlirAndroidAudioStream* st);
size_t llir_android_audio_playback_pending_frames(const LlirAndroidAudioStream* st);
uint64_t llir_android_audio_capture_overflows(const LlirAndroidAudioStream* st);
uint64_t llir_android_audio_playback_overflows(const LlirAndroidAudioStream* st);
uint64_t llir_android_audio_playback_underruns(const LlirAndroidAudioStream* st);
uint64_t llir_android_audio_playback_callbacks(const LlirAndroidAudioStream* st);
uint64_t llir_android_audio_playback_latency_avg_ns(const LlirAndroidAudioStream* st);
uint64_t llir_android_audio_playback_latency_max_ns(const LlirAndroidAudioStream* st);

#if defined(LLIR_ANDROID_AUDIO_TESTING)
int32_t llir_android_audio_test_capture_publish(
    LlirAndroidAudioStream* st,
    const uint8_t* pcm,
    size_t len
);
int32_t llir_android_audio_test_playback_read(
    LlirAndroidAudioStream* st,
    uint8_t* out_pcm,
    size_t out_cap,
    size_t* out_len
);
int32_t llir_android_audio_test_playback_render(
    LlirAndroidAudioStream* st,
    uint8_t* out_pcm,
    size_t out_bytes
);
#endif

#ifdef __cplusplus
}
#endif
#endif
