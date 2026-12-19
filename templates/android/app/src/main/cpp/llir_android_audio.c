#include "llir_android_audio.h"
#include <string.h>

#ifdef __ANDROID__
#include <aaudio/AAudio.h>
#include <time.h>
#endif

static uint64_t llir_audio_monotonic_now_ns(void) {
#ifdef __ANDROID__
    struct timespec ts;
    if (clock_gettime(CLOCK_MONOTONIC, &ts) == 0) {
        return (uint64_t)ts.tv_sec * 1000000000ULL + (uint64_t)ts.tv_nsec;
    }
#endif
    return 0U;
}

static int32_t llir_audio_calc_frame_bytes(
    int32_t sample_rate,
    int32_t channels,
    int32_t frame_ms,
    size_t* out_bytes
) {
    if ((sample_rate != 16000 && sample_rate != 48000) ||
        (channels != 1 && channels != 2) ||
        frame_ms != 20) {
        return LLIR_ANDROID_AUDIO_ERR_INVALID;
    }
    size_t bytes = ((size_t)(sample_rate / 1000) * (size_t)frame_ms) * (size_t)channels * 2U;
    if (bytes == 0U || bytes > LLIR_ANDROID_AUDIO_MAX_FRAME_BYTES) {
        return LLIR_ANDROID_AUDIO_ERR_INVALID;
    }
    *out_bytes = bytes;
    return LLIR_ANDROID_AUDIO_OK;
}

static void llir_audio_queue_init(LlirAndroidAudioQueue* queue) {
    atomic_init(&queue->head, 0U);
    atomic_init(&queue->tail, 0U);
    atomic_init(&queue->overflow_count, 0U);
    atomic_init(&queue->underrun_count, 0U);
}

/* Reset only after the queue's producer and consumer have stopped. */
static void llir_audio_queue_reset(LlirAndroidAudioQueue* queue) {
    for (size_t i = 0; i < LLIR_ANDROID_AUDIO_QUEUE_CAP; i++) {
        memset(queue->ring[i].data, 0, sizeof(queue->ring[i].data));
        queue->ring[i].len = 0U;
        queue->ring[i].enqueued_monotonic_ns = 0U;
    }
    atomic_store_explicit(&queue->head, 0U, memory_order_relaxed);
    atomic_store_explicit(&queue->tail, 0U, memory_order_relaxed);
}

static int32_t llir_audio_queue_push(
    LlirAndroidAudioQueue* queue,
    const uint8_t* pcm,
    size_t len
) {
    size_t tail = atomic_load_explicit(&queue->tail, memory_order_relaxed);
    size_t head = atomic_load_explicit(&queue->head, memory_order_acquire);
    if (tail - head >= LLIR_ANDROID_AUDIO_QUEUE_CAP) {
        (void)atomic_fetch_add_explicit(&queue->overflow_count, 1U, memory_order_relaxed);
        return LLIR_ANDROID_AUDIO_ERR_OVERFLOW;
    }
    LlirAndroidAudioFrame* slot = &queue->ring[tail % LLIR_ANDROID_AUDIO_QUEUE_CAP];
    memcpy(slot->data, pcm, len);
    slot->len = len;
    slot->enqueued_monotonic_ns = llir_audio_monotonic_now_ns();
    atomic_store_explicit(&queue->tail, tail + 1U, memory_order_release);
    return LLIR_ANDROID_AUDIO_OK;
}

static int32_t llir_audio_queue_pop(
    LlirAndroidAudioQueue* queue,
    size_t frame_bytes,
    uint8_t* out_pcm,
    size_t out_cap,
    size_t* out_len,
    uint64_t* out_enqueued_monotonic_ns
) {
    size_t head = atomic_load_explicit(&queue->head, memory_order_relaxed);
    size_t tail = atomic_load_explicit(&queue->tail, memory_order_acquire);
    if (head == tail) {
        (void)atomic_fetch_add_explicit(&queue->underrun_count, 1U, memory_order_relaxed);
        *out_len = 0U;
        if (out_enqueued_monotonic_ns) *out_enqueued_monotonic_ns = 0U;
        return LLIR_ANDROID_AUDIO_ERR_UNDERRUN;
    }
    LlirAndroidAudioFrame* slot = &queue->ring[head % LLIR_ANDROID_AUDIO_QUEUE_CAP];
    if (slot->len != frame_bytes || slot->len > out_cap) {
        *out_len = 0U;
        if (out_enqueued_monotonic_ns) *out_enqueued_monotonic_ns = 0U;
        return LLIR_ANDROID_AUDIO_ERR_STATE;
    }
    memcpy(out_pcm, slot->data, slot->len);
    *out_len = slot->len;
    if (out_enqueued_monotonic_ns) {
        *out_enqueued_monotonic_ns = slot->enqueued_monotonic_ns;
    }
    atomic_store_explicit(&queue->head, head + 1U, memory_order_release);
    return LLIR_ANDROID_AUDIO_OK;
}

static size_t llir_audio_queue_count(const LlirAndroidAudioQueue* queue) {
    for (unsigned int attempt = 0; attempt < 4U; attempt++) {
        size_t head = atomic_load_explicit(&queue->head, memory_order_acquire);
        size_t tail = atomic_load_explicit(&queue->tail, memory_order_acquire);
        size_t queued = tail - head;
        if (queued <= LLIR_ANDROID_AUDIO_QUEUE_CAP) return queued;
    }
    return LLIR_ANDROID_AUDIO_QUEUE_CAP;
}

int32_t llir_android_audio_init(
    LlirAndroidAudioStream* st,
    int32_t sample_rate,
    int32_t channels,
    int32_t frame_ms
) {
    if (!st) return LLIR_ANDROID_AUDIO_ERR_INVALID;
    size_t fbytes = 0;
    int32_t rc = llir_audio_calc_frame_bytes(sample_rate, channels, frame_ms, &fbytes);
    if (rc != LLIR_ANDROID_AUDIO_OK) return rc;
    memset(st, 0, sizeof(*st));
    st->sample_rate = sample_rate;
    st->channels = channels;
    st->frame_ms = frame_ms;
    st->frame_bytes = fbytes;
    atomic_init(&st->has_record_perm, 0);
    atomic_init(&st->is_foreground, 0);
    atomic_init(&st->capturing, 0);
    atomic_init(&st->playing, 0);
    atomic_init(&st->route_epoch, 1U);
    atomic_init(&st->playback_stage_pending, 0U);
    atomic_init(&st->playback_callback_count, 0U);
    atomic_init(&st->playback_latency_samples, 0U);
    atomic_init(&st->playback_latency_total_ns, 0U);
    atomic_init(&st->playback_latency_max_ns, 0U);
    llir_audio_queue_init(&st->capture_queue);
    llir_audio_queue_init(&st->playback_queue);
    return LLIR_ANDROID_AUDIO_OK;
}

int32_t llir_android_audio_reconfigure(
    LlirAndroidAudioStream* st,
    int32_t sample_rate,
    int32_t channels,
    int32_t frame_ms
) {
    if (!st) return LLIR_ANDROID_AUDIO_ERR_INVALID;
    size_t fbytes = 0;
    int32_t rc = llir_audio_calc_frame_bytes(sample_rate, channels, frame_ms, &fbytes);
    if (rc != LLIR_ANDROID_AUDIO_OK) return rc;
    llir_android_audio_stop(st);
    st->sample_rate = sample_rate;
    st->channels = channels;
    st->frame_ms = frame_ms;
    st->frame_bytes = fbytes;
    return LLIR_ANDROID_AUDIO_OK;
}

void llir_android_audio_set_permission(LlirAndroidAudioStream* st, int32_t granted) {
    if (!st) return;
    atomic_store_explicit(&st->has_record_perm, granted ? 1 : 0, memory_order_release);
    if (!granted) llir_android_audio_stop_capture(st);
}

void llir_android_audio_set_foreground(LlirAndroidAudioStream* st, int32_t foreground) {
    if (!st) return;
    atomic_store_explicit(&st->is_foreground, foreground ? 1 : 0, memory_order_release);
    if (!foreground) llir_android_audio_stop_capture(st);
}

void llir_android_audio_on_route_changed(LlirAndroidAudioStream* st) {
    if (!st) return;
    (void)atomic_fetch_add_explicit(&st->route_epoch, 1U, memory_order_relaxed);
}

int32_t llir_android_audio_start_capture(LlirAndroidAudioStream* st) {
    if (!st || st->frame_bytes == 0U) return LLIR_ANDROID_AUDIO_ERR_STATE;
    if (!atomic_load_explicit(&st->has_record_perm, memory_order_acquire)) return LLIR_ANDROID_AUDIO_ERR_PERM;
    if (!atomic_load_explicit(&st->is_foreground, memory_order_acquire)) return LLIR_ANDROID_AUDIO_ERR_BACKGROUND;
    atomic_store_explicit(&st->capturing, 1, memory_order_release);
    return LLIR_ANDROID_AUDIO_OK;
}

int32_t llir_android_audio_start_playback(LlirAndroidAudioStream* st) {
    if (!st || st->frame_bytes == 0U) return LLIR_ANDROID_AUDIO_ERR_STATE;
    atomic_store_explicit(&st->playing, 1, memory_order_release);
    return LLIR_ANDROID_AUDIO_OK;
}

void llir_android_audio_stop_capture(LlirAndroidAudioStream* st) {
    if (!st) return;
    atomic_store_explicit(&st->capturing, 0, memory_order_release);
#ifdef __ANDROID__
    if (st->aaudio_in) {
        AAudioStream* in_stream = (AAudioStream*)st->aaudio_in;
        AAudioStream_requestStop(in_stream);
        AAudioStream_close(in_stream);
        st->aaudio_in = NULL;
    }
#endif
    llir_audio_queue_reset(&st->capture_queue);
    st->cap_stage_len = 0U;
}

void llir_android_audio_stop_playback(LlirAndroidAudioStream* st) {
    if (!st) return;
    atomic_store_explicit(&st->playing, 0, memory_order_release);
#ifdef __ANDROID__
    if (st->aaudio_out) {
        AAudioStream* out_stream = (AAudioStream*)st->aaudio_out;
        AAudioStream_requestStop(out_stream);
        AAudioStream_close(out_stream);
        st->aaudio_out = NULL;
    }
#endif
    llir_audio_queue_reset(&st->playback_queue);
    memset(st->play_stage, 0, sizeof(st->play_stage));
    st->play_stage_len = 0U;
    st->play_stage_offset = 0U;
    atomic_store_explicit(&st->playback_stage_pending, 0U, memory_order_release);
}

void llir_android_audio_stop(LlirAndroidAudioStream* st) {
    if (!st) return;
    llir_android_audio_stop_capture(st);
    llir_android_audio_stop_playback(st);
}

void llir_android_audio_shutdown(LlirAndroidAudioStream* st) {
    if (!st) return;
    llir_android_audio_stop(st);
}

static int32_t llir_audio_playback_render(
    LlirAndroidAudioStream* st,
    uint8_t* dst,
    size_t bytes
) {
    size_t offset = 0U;
    while (offset < bytes) {
        if (st->play_stage_offset == st->play_stage_len) {
            size_t frame_len = 0U;
            uint64_t enqueued_ns = 0U;
            if (st->frame_bytes == 0U ||
                llir_audio_queue_pop(
                    &st->playback_queue,
                    st->frame_bytes,
                    st->play_stage,
                    sizeof(st->play_stage),
                    &frame_len,
                    &enqueued_ns
                ) != LLIR_ANDROID_AUDIO_OK) {
                atomic_store_explicit(&st->playback_stage_pending, 0U, memory_order_release);
                st->play_stage_len = 0U;
                st->play_stage_offset = 0U;
                memset(dst + offset, 0, bytes - offset);
                return LLIR_ANDROID_AUDIO_ERR_UNDERRUN;
            }
            uint64_t played_ns = llir_audio_monotonic_now_ns();
            if (enqueued_ns != 0U && played_ns >= enqueued_ns) {
                uint64_t latency_ns = played_ns - enqueued_ns;
                (void)atomic_fetch_add_explicit(
                    &st->playback_latency_samples,
                    1U,
                    memory_order_relaxed
                );
                (void)atomic_fetch_add_explicit(
                    &st->playback_latency_total_ns,
                    latency_ns,
                    memory_order_relaxed
                );
                uint64_t old_max = atomic_load_explicit(
                    &st->playback_latency_max_ns,
                    memory_order_relaxed
                );
                while (latency_ns > old_max &&
                    !atomic_compare_exchange_weak_explicit(
                        &st->playback_latency_max_ns,
                        &old_max,
                        latency_ns,
                        memory_order_relaxed,
                        memory_order_relaxed
                    )) {}
            }
            st->play_stage_len = frame_len;
            st->play_stage_offset = 0U;
            atomic_store_explicit(&st->playback_stage_pending, 1U, memory_order_release);
        }
        size_t available = st->play_stage_len - st->play_stage_offset;
        size_t remaining = bytes - offset;
        size_t take = available < remaining ? available : remaining;
        memcpy(dst + offset, st->play_stage + st->play_stage_offset, take);
        offset += take;
        st->play_stage_offset += take;
        if (st->play_stage_offset == st->play_stage_len) {
            st->play_stage_len = 0U;
            st->play_stage_offset = 0U;
            atomic_store_explicit(&st->playback_stage_pending, 0U, memory_order_release);
        }
        if (take == 0U) {
            memset(dst + offset, 0, bytes - offset);
            return LLIR_ANDROID_AUDIO_ERR_STATE;
        }
    }
    return LLIR_ANDROID_AUDIO_OK;
}

#ifdef __ANDROID__
static aaudio_data_callback_result_t llir_aaudio_in_cb(
    AAudioStream* stream,
    void* user_data,
    void* audio_data,
    int32_t num_frames
) {
    (void)stream;
    LlirAndroidAudioStream* st = (LlirAndroidAudioStream*)user_data;
    if (!st || !atomic_load_explicit(&st->capturing, memory_order_acquire) || !audio_data || num_frames <= 0) {
        return AAUDIO_CALLBACK_RESULT_STOP;
    }
    size_t bytes = (size_t)num_frames * (size_t)st->channels * 2U;
    const uint8_t* src = (const uint8_t*)audio_data;
    while (bytes > 0U && st->frame_bytes > 0U) {
        size_t space = st->frame_bytes - st->cap_stage_len;
        size_t take = bytes < space ? bytes : space;
        memcpy(st->cap_stage + st->cap_stage_len, src, take);
        st->cap_stage_len += take;
        src += take;
        bytes -= take;
        if (st->cap_stage_len == st->frame_bytes) {
            (void)llir_audio_queue_push(&st->capture_queue, st->cap_stage, st->frame_bytes);
            st->cap_stage_len = 0U;
        }
    }
    return AAUDIO_CALLBACK_RESULT_CONTINUE;
}

static aaudio_data_callback_result_t llir_aaudio_out_cb(
    AAudioStream* stream,
    void* user_data,
    void* audio_data,
    int32_t num_frames
) {
    (void)stream;
    LlirAndroidAudioStream* st = (LlirAndroidAudioStream*)user_data;
    if (!st || !atomic_load_explicit(&st->playing, memory_order_acquire) || !audio_data || num_frames <= 0) {
        return AAUDIO_CALLBACK_RESULT_STOP;
    }
    (void)atomic_fetch_add_explicit(&st->playback_callback_count, 1U, memory_order_relaxed);
    size_t bytes = (size_t)num_frames * (size_t)st->channels * 2U;
    (void)llir_audio_playback_render(st, (uint8_t*)audio_data, bytes);
    return AAUDIO_CALLBACK_RESULT_CONTINUE;
}
#endif

int32_t llir_android_audio_start_live_capture(LlirAndroidAudioStream* st) {
    int32_t rc = llir_android_audio_start_capture(st);
    if (rc != LLIR_ANDROID_AUDIO_OK) return rc;
#ifdef __ANDROID__
    if (st->aaudio_in) {
        AAudioStream* stream = (AAudioStream*)st->aaudio_in;
        aaudio_stream_state_t state = AAudioStream_getState(stream);
        if (state == AAUDIO_STREAM_STATE_STARTED || state == AAUDIO_STREAM_STATE_STARTING) {
            return LLIR_ANDROID_AUDIO_OK;
        }
        if (state == AAUDIO_STREAM_STATE_STOPPED && AAudioStream_requestStart(stream) == AAUDIO_OK) {
            return LLIR_ANDROID_AUDIO_OK;
        }
        atomic_store_explicit(&st->capturing, 0, memory_order_release);
        return LLIR_ANDROID_AUDIO_ERR_STATE;
    }
    AAudioStreamBuilder* builder = NULL;
    if (AAudio_createStreamBuilder(&builder) != AAUDIO_OK || !builder) {
        atomic_store_explicit(&st->capturing, 0, memory_order_release);
        return LLIR_ANDROID_AUDIO_ERR_STATE;
    }
    AAudioStreamBuilder_setDirection(builder, AAUDIO_DIRECTION_INPUT);
    AAudioStreamBuilder_setSampleRate(builder, st->sample_rate);
    AAudioStreamBuilder_setChannelCount(builder, st->channels);
    AAudioStreamBuilder_setFormat(builder, AAUDIO_FORMAT_PCM_I16);
    AAudioStreamBuilder_setInputPreset(builder, AAUDIO_INPUT_PRESET_VOICE_COMMUNICATION);
    AAudioStreamBuilder_setPerformanceMode(builder, AAUDIO_PERFORMANCE_MODE_LOW_LATENCY);
    AAudioStreamBuilder_setDataCallback(builder, llir_aaudio_in_cb, st);
    AAudioStream* stream = NULL;
    aaudio_result_t res = AAudioStreamBuilder_openStream(builder, &stream);
    AAudioStreamBuilder_delete(builder);
    if (res != AAUDIO_OK || !stream) {
        atomic_store_explicit(&st->capturing, 0, memory_order_release);
        return LLIR_ANDROID_AUDIO_ERR_STATE;
    }
    if (AAudioStream_requestStart(stream) != AAUDIO_OK) {
        AAudioStream_close(stream);
        atomic_store_explicit(&st->capturing, 0, memory_order_release);
        return LLIR_ANDROID_AUDIO_ERR_STATE;
    }
    st->aaudio_in = stream;
#endif
    return LLIR_ANDROID_AUDIO_OK;
}

int32_t llir_android_audio_start_live_playback(LlirAndroidAudioStream* st) {
    int32_t rc = llir_android_audio_start_playback(st);
    if (rc != LLIR_ANDROID_AUDIO_OK) return rc;
#ifdef __ANDROID__
    if (st->aaudio_out) {
        AAudioStream* stream = (AAudioStream*)st->aaudio_out;
        aaudio_stream_state_t state = AAudioStream_getState(stream);
        if (state == AAUDIO_STREAM_STATE_STARTED || state == AAUDIO_STREAM_STATE_STARTING) {
            return LLIR_ANDROID_AUDIO_OK;
        }
        if (state == AAUDIO_STREAM_STATE_STOPPED && AAudioStream_requestStart(stream) == AAUDIO_OK) {
            return LLIR_ANDROID_AUDIO_OK;
        }
        atomic_store_explicit(&st->playing, 0, memory_order_release);
        return LLIR_ANDROID_AUDIO_ERR_STATE;
    }
    AAudioStreamBuilder* builder = NULL;
    if (AAudio_createStreamBuilder(&builder) != AAUDIO_OK || !builder) {
        atomic_store_explicit(&st->playing, 0, memory_order_release);
        return LLIR_ANDROID_AUDIO_ERR_STATE;
    }
    AAudioStreamBuilder_setDirection(builder, AAUDIO_DIRECTION_OUTPUT);
    AAudioStreamBuilder_setSampleRate(builder, st->sample_rate);
    AAudioStreamBuilder_setChannelCount(builder, st->channels);
    AAudioStreamBuilder_setFormat(builder, AAUDIO_FORMAT_PCM_I16);
    AAudioStreamBuilder_setUsage(builder, AAUDIO_USAGE_VOICE_COMMUNICATION);
    AAudioStreamBuilder_setPerformanceMode(builder, AAUDIO_PERFORMANCE_MODE_LOW_LATENCY);
    AAudioStreamBuilder_setDataCallback(builder, llir_aaudio_out_cb, st);
    AAudioStream* stream = NULL;
    aaudio_result_t res = AAudioStreamBuilder_openStream(builder, &stream);
    AAudioStreamBuilder_delete(builder);
    if (res != AAUDIO_OK || !stream) {
        atomic_store_explicit(&st->playing, 0, memory_order_release);
        return LLIR_ANDROID_AUDIO_ERR_STATE;
    }
    if (AAudioStream_requestStart(stream) != AAUDIO_OK) {
        AAudioStream_close(stream);
        atomic_store_explicit(&st->playing, 0, memory_order_release);
        return LLIR_ANDROID_AUDIO_ERR_STATE;
    }
    st->aaudio_out = stream;
#endif
    return LLIR_ANDROID_AUDIO_OK;
}

int32_t llir_android_audio_playback_write_frame(
    LlirAndroidAudioStream* st,
    const uint8_t* pcm,
    size_t len
) {
    if (!st || !pcm || len != st->frame_bytes) return LLIR_ANDROID_AUDIO_ERR_INVALID;
    if (!atomic_load_explicit(&st->playing, memory_order_acquire)) return LLIR_ANDROID_AUDIO_ERR_STATE;
    return llir_audio_queue_push(&st->playback_queue, pcm, len);
}

int32_t llir_android_audio_capture_read_frame(
    LlirAndroidAudioStream* st,
    uint8_t* out_pcm,
    size_t out_cap,
    size_t* out_len
) {
    if (!st || !out_pcm || !out_len || out_cap < st->frame_bytes) {
        return LLIR_ANDROID_AUDIO_ERR_INVALID;
    }
    *out_len = 0U;
    if (!atomic_load_explicit(&st->has_record_perm, memory_order_acquire)) return LLIR_ANDROID_AUDIO_ERR_PERM;
    if (!atomic_load_explicit(&st->is_foreground, memory_order_acquire)) return LLIR_ANDROID_AUDIO_ERR_BACKGROUND;
    if (!atomic_load_explicit(&st->capturing, memory_order_acquire)) return LLIR_ANDROID_AUDIO_ERR_STATE;
    return llir_audio_queue_pop(
        &st->capture_queue,
        st->frame_bytes,
        out_pcm,
        out_cap,
        out_len,
        NULL
    );
}

size_t llir_android_audio_capture_queued_frames(const LlirAndroidAudioStream* st) {
    if (!st) return 0U;
    return llir_audio_queue_count(&st->capture_queue);
}

size_t llir_android_audio_playback_queued_frames(const LlirAndroidAudioStream* st) {
    if (!st) return 0U;
    return llir_audio_queue_count(&st->playback_queue);
}

size_t llir_android_audio_playback_pending_frames(const LlirAndroidAudioStream* st) {
    if (!st) return 0U;
    return llir_audio_queue_count(&st->playback_queue) +
        (size_t)atomic_load_explicit(&st->playback_stage_pending, memory_order_acquire);
}

uint64_t llir_android_audio_capture_overflows(const LlirAndroidAudioStream* st) {
    return st ? atomic_load_explicit(&st->capture_queue.overflow_count, memory_order_relaxed) : 0U;
}

uint64_t llir_android_audio_playback_overflows(const LlirAndroidAudioStream* st) {
    return st ? atomic_load_explicit(&st->playback_queue.overflow_count, memory_order_relaxed) : 0U;
}

uint64_t llir_android_audio_playback_underruns(const LlirAndroidAudioStream* st) {
    return st ? atomic_load_explicit(&st->playback_queue.underrun_count, memory_order_relaxed) : 0U;
}

uint64_t llir_android_audio_playback_callbacks(const LlirAndroidAudioStream* st) {
    return st ? atomic_load_explicit(&st->playback_callback_count, memory_order_relaxed) : 0U;
}

uint64_t llir_android_audio_playback_latency_avg_ns(const LlirAndroidAudioStream* st) {
    if (!st) return 0U;
    uint64_t samples = atomic_load_explicit(&st->playback_latency_samples, memory_order_relaxed);
    if (samples == 0U) return 0U;
    return atomic_load_explicit(&st->playback_latency_total_ns, memory_order_relaxed) / samples;
}

uint64_t llir_android_audio_playback_latency_max_ns(const LlirAndroidAudioStream* st) {
    return st ? atomic_load_explicit(&st->playback_latency_max_ns, memory_order_relaxed) : 0U;
}

#if defined(LLIR_ANDROID_AUDIO_TESTING)
int32_t llir_android_audio_test_capture_publish(
    LlirAndroidAudioStream* st,
    const uint8_t* pcm,
    size_t len
) {
    if (!st || !pcm || len != st->frame_bytes) return LLIR_ANDROID_AUDIO_ERR_INVALID;
    if (!atomic_load_explicit(&st->has_record_perm, memory_order_acquire)) return LLIR_ANDROID_AUDIO_ERR_PERM;
    if (!atomic_load_explicit(&st->is_foreground, memory_order_acquire)) return LLIR_ANDROID_AUDIO_ERR_BACKGROUND;
    if (!atomic_load_explicit(&st->capturing, memory_order_acquire)) return LLIR_ANDROID_AUDIO_ERR_STATE;
    return llir_audio_queue_push(&st->capture_queue, pcm, len);
}

int32_t llir_android_audio_test_playback_read(
    LlirAndroidAudioStream* st,
    uint8_t* out_pcm,
    size_t out_cap,
    size_t* out_len
) {
    if (!st || !out_pcm || !out_len || out_cap < st->frame_bytes) return LLIR_ANDROID_AUDIO_ERR_INVALID;
    *out_len = 0U;
    if (!atomic_load_explicit(&st->playing, memory_order_acquire)) return LLIR_ANDROID_AUDIO_ERR_STATE;
    return llir_audio_queue_pop(
        &st->playback_queue,
        st->frame_bytes,
        out_pcm,
        out_cap,
        out_len,
        NULL
    );
}

int32_t llir_android_audio_test_playback_render(
    LlirAndroidAudioStream* st,
    uint8_t* out_pcm,
    size_t out_bytes
) {
    if (!st || (!out_pcm && out_bytes != 0U)) return LLIR_ANDROID_AUDIO_ERR_INVALID;
    if (!atomic_load_explicit(&st->playing, memory_order_acquire)) return LLIR_ANDROID_AUDIO_ERR_STATE;
    return llir_audio_playback_render(st, out_pcm, out_bytes);
}
#endif
