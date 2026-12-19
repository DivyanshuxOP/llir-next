use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT_ID: AtomicUsize = AtomicUsize::new(0);

fn temp_dir(name: &str) -> PathBuf {
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "llir_android_audio_{name}_{}_{}",
        std::process::id(),
        id
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn android_audio_bounds_permissions_and_lifecycle_teardown() {
    let dir = temp_dir("audio");
    let src = dir.join("audio_mod.llir");
    let c_out = dir.join("audio_mod.c");
    let h_out = dir.join("audio_mod.h");

    fs::write(
        &src,
        r#"(Import "std/android.llir")
(Fn audio_bytes ((rate Int) (channels Int) (frame_ms Int)) -> Int
    (Ret (Call android_audio_frame_bytes rate channels frame_ms)))
(Export audio_bytes)
(Fn audio_queue_capacity ((ignored Int)) -> Int
    (Ret (+ (Call android_audio_queue_capacity) (* ignored 0))))
(Export audio_queue_capacity)
(Fn audio_max_frame_bytes ((ignored Int)) -> Int
    (Ret (+ (Call android_audio_max_frame_bytes) (* ignored 0))))
(Export audio_max_frame_bytes)
"#,
    )
    .unwrap();

    let out = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .args([
            src.to_str().unwrap(),
            "-c",
            "--library",
            "--target=android",
            "--cap=none",
            "--header",
            h_out.to_str().unwrap(),
            "-o",
            c_out.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "audio_mod compile failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    let library = dir.join(if cfg!(windows) {
        "audio_mod.dll"
    } else {
        "libaudio_mod.so"
    });
    let mut lib_cmd = Command::new("clang");
    lib_cmd.args([
        "-std=c11",
        "-Wall",
        "-Wextra",
        "-Werror",
        "-Wno-unused-function",
        "-Wno-parentheses-equality",
        "-shared",
    ]);
    if !cfg!(windows) {
        lib_cmd.arg("-fPIC");
    }
    lib_cmd.arg(&c_out);
    if cfg!(windows) {
        lib_cmd.arg(format!(
            "-Wl,--out-implib,{}",
            dir.join("libaudio_mod.dll.a").display()
        ));
    }
    lib_cmd.arg("-o").arg(&library);
    let lib_out = lib_cmd.output().unwrap();
    assert!(
        lib_out.status.success(),
        "shared build failed:\n{}",
        String::from_utf8_lossy(&lib_out.stderr)
    );

    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf();
    let bridge_dir = repo_root.join("templates/android/app/src/main/cpp");
    fs::copy(
        bridge_dir.join("llir_android_audio.h"),
        dir.join("llir_android_audio.h"),
    )
    .unwrap();
    fs::copy(
        bridge_dir.join("llir_android_audio.c"),
        dir.join("llir_android_audio.c"),
    )
    .unwrap();

    let host_c = dir.join("host.c");
    let host_bin = dir.join(if cfg!(windows) { "host.exe" } else { "host" });
    fs::write(
        &host_c,
        r#"#include "audio_mod.h"
#include "llir_android_audio.h"
#include <string.h>
#if !defined(_WIN32)
#include <pthread.h>
#include <sched.h>
#define AUDIO_STRESS_FRAMES 50000U
typedef struct AudioStressContext {
    LlirAndroidAudioStream* stream;
    atomic_int failed;
    int capture_mode;
} AudioStressContext;

static void* audio_stress_producer(void* opaque) {
    AudioStressContext* ctx = (AudioStressContext*)opaque;
    uint8_t frame[640];
    for (uint32_t seq = 0; seq < AUDIO_STRESS_FRAMES; seq++) {
        memset(frame, (int)(seq & 0xffU), sizeof(frame));
        memcpy(frame, &seq, sizeof(seq));
        int32_t rc;
        do {
#if defined(_WIN32)
            rc = ctx->capture_mode
                ? llir_android_audio_test_capture_publish(ctx->stream, frame, sizeof(frame))
                : llir_android_audio_playback_write_frame(ctx->stream, frame, sizeof(frame));
#else
            rc = ctx->capture_mode
                ? llir_android_audio_test_capture_publish(ctx->stream, frame, sizeof(frame))
                : llir_android_audio_playback_write_frame(ctx->stream, frame, sizeof(frame));
            if (rc == LLIR_ANDROID_AUDIO_ERR_OVERFLOW) sched_yield();
#endif
        } while (rc == LLIR_ANDROID_AUDIO_ERR_OVERFLOW);
        if (rc != LLIR_ANDROID_AUDIO_OK) {
            atomic_store_explicit(&ctx->failed, 1, memory_order_relaxed);
            return NULL;
        }
    }
    return NULL;
}

static void* audio_stress_consumer(void* opaque) {
    AudioStressContext* ctx = (AudioStressContext*)opaque;
    uint8_t frame[640];
    for (uint32_t expected = 0; expected < AUDIO_STRESS_FRAMES; expected++) {
        size_t out_len = 0;
        int32_t rc;
        do {
            rc = ctx->capture_mode
                ? llir_android_audio_capture_read_frame(ctx->stream, frame, sizeof(frame), &out_len)
                : llir_android_audio_test_playback_read(ctx->stream, frame, sizeof(frame), &out_len);
#if !defined(_WIN32)
            if (rc == LLIR_ANDROID_AUDIO_ERR_UNDERRUN) sched_yield();
#endif
        } while (rc == LLIR_ANDROID_AUDIO_ERR_UNDERRUN);
        uint32_t actual = UINT32_MAX;
        if (rc != LLIR_ANDROID_AUDIO_OK || out_len != sizeof(frame)) {
            atomic_store_explicit(&ctx->failed, 1, memory_order_relaxed);
            return NULL;
        }
        memcpy(&actual, frame, sizeof(actual));
        if (actual != expected) {
            atomic_store_explicit(&ctx->failed, 1, memory_order_relaxed);
            return NULL;
        }
        uint8_t expected_fill = (uint8_t)(expected & 0xffU);
        for (size_t i = sizeof(actual); i < sizeof(frame); i++) {
            if (frame[i] != expected_fill) {
                atomic_store_explicit(&ctx->failed, 1, memory_order_relaxed);
                return NULL;
            }
        }
    }
    return NULL;
}
#endif

int main(void) {
    if (llir_abi_init() != LLIR_ABI_OK) return 1;

    // 1. Validate LLIR frame_bytes helper (16 kHz mono 20ms = 640 bytes; invalid rate = -23)
    LlirAbiValue cfg[3], out;
    LlirAbiError err;
    cfg[0] = (LlirAbiValue){ LLIR_ABI_INT, 0, { .integer = 16000 } };
    cfg[1] = (LlirAbiValue){ LLIR_ABI_INT, 0, { .integer = 1 } };
    cfg[2] = (LlirAbiValue){ LLIR_ABI_INT, 0, { .integer = 20 } };
    if (llir_abi_audio_bytes(cfg, 3, &out, &err) != LLIR_ABI_OK || out.as.integer != 640) return 2;
    LlirAbiValue meta;
    LlirAbiValue meta_arg = { LLIR_ABI_INT, 0, { .integer = 0 } };
    if (llir_abi_audio_queue_capacity(&meta_arg, 1, &meta, &err) != LLIR_ABI_OK ||
        meta.as.integer != (int32_t)LLIR_ANDROID_AUDIO_QUEUE_CAP) return 38;
    llir_abi_value_release(&meta);
    if (llir_abi_audio_max_frame_bytes(&meta_arg, 1, &meta, &err) != LLIR_ABI_OK ||
        meta.as.integer != (int32_t)LLIR_ANDROID_AUDIO_MAX_FRAME_BYTES) return 39;
    llir_abi_value_release(&meta);

    cfg[0].as.integer = 44100;
    if (llir_abi_audio_bytes(cfg, 3, &out, &err) != LLIR_ABI_OK || out.as.integer != LLIR_ANDROID_AUDIO_ERR_INVALID) return 3;

    // 2. Permission & foreground checks
    LlirAndroidAudioStream st;
    if (llir_android_audio_init(&st, 16000, 1, 20) != LLIR_ANDROID_AUDIO_OK) return 4;
    if (llir_android_audio_start_capture(&st) != LLIR_ANDROID_AUDIO_ERR_PERM) return 5;
    llir_android_audio_set_permission(&st, 1);
    if (llir_android_audio_start_capture(&st) != LLIR_ANDROID_AUDIO_ERR_BACKGROUND) return 6;
    llir_android_audio_set_foreground(&st, 1);
    if (llir_android_audio_start_capture(&st) != LLIR_ANDROID_AUDIO_OK) return 7;
    if (llir_android_audio_start_playback(&st) != LLIR_ANDROID_AUDIO_OK) return 8;

    // 3. Capture and playback use independent bounded queues.
    uint8_t frame[640];
    memset(frame, 0x5a, sizeof(frame));
    uint8_t playback_frame[640];
    memset(playback_frame, 0xa5, sizeof(playback_frame));
    if (llir_android_audio_test_capture_publish(&st, frame, sizeof(frame)) != LLIR_ANDROID_AUDIO_OK) return 9;
    if (llir_android_audio_playback_write_frame(&st, playback_frame, sizeof(playback_frame)) != LLIR_ANDROID_AUDIO_OK) return 10;
    uint8_t out_buf[640];
    size_t out_len = 0;
    if (llir_android_audio_test_playback_render(&st, out_buf, 200U) != LLIR_ANDROID_AUDIO_OK ||
        llir_android_audio_playback_pending_frames(&st) != 1U) return 11;
    if (llir_android_audio_test_playback_render(&st, out_buf + 200U, sizeof(out_buf) - 200U) != LLIR_ANDROID_AUDIO_OK ||
        llir_android_audio_playback_pending_frames(&st) != 0U) return 12;
    for (size_t i = 0; i < sizeof(out_buf); i++) {
        if (out_buf[i] != 0xa5) return 13;
    }
    if (llir_android_audio_capture_read_frame(&st, out_buf, sizeof(out_buf), &out_len) != LLIR_ANDROID_AUDIO_OK ||
        out_len != sizeof(frame) || out_buf[0] != 0x5a) return 14;

    for (size_t i = 0; i < LLIR_ANDROID_AUDIO_QUEUE_CAP; i++) {
        if (llir_android_audio_test_capture_publish(&st, frame, sizeof(frame)) != LLIR_ANDROID_AUDIO_OK) return 13;
    }
    if (llir_android_audio_test_capture_publish(&st, frame, sizeof(frame)) != LLIR_ANDROID_AUDIO_ERR_OVERFLOW) return 14;
    if (llir_android_audio_capture_overflows(&st) != 1U) return 15;

    for (size_t i = 0; i < LLIR_ANDROID_AUDIO_QUEUE_CAP; i++) {
        if (llir_android_audio_capture_read_frame(&st, out_buf, sizeof(out_buf), &out_len) != LLIR_ANDROID_AUDIO_OK || out_len != 640) return 16;
    }
    if (llir_android_audio_capture_read_frame(&st, out_buf, sizeof(out_buf), &out_len) != LLIR_ANDROID_AUDIO_ERR_UNDERRUN) return 17;

    for (size_t i = 0; i < LLIR_ANDROID_AUDIO_QUEUE_CAP; i++) {
        if (llir_android_audio_playback_write_frame(&st, frame, sizeof(frame)) != LLIR_ANDROID_AUDIO_OK) return 18;
    }
    if (llir_android_audio_playback_write_frame(&st, frame, sizeof(frame)) != LLIR_ANDROID_AUDIO_ERR_OVERFLOW) return 19;
    if (llir_android_audio_playback_overflows(&st) != 1U) return 20;
    for (size_t i = 0; i < LLIR_ANDROID_AUDIO_QUEUE_CAP; i++) {
        if (llir_android_audio_test_playback_read(&st, out_buf, sizeof(out_buf), &out_len) != LLIR_ANDROID_AUDIO_OK || out_len != 640) return 21;
    }
    if (llir_android_audio_test_playback_read(&st, out_buf, sizeof(out_buf), &out_len) != LLIR_ANDROID_AUDIO_ERR_UNDERRUN) return 22;
    if (llir_android_audio_playback_underruns(&st) != 1U) return 23;

    // 4. Backgrounding, route change, permission revocation, reconfigure, repeated teardown
    llir_android_audio_set_foreground(&st, 0);
    if (llir_android_audio_test_capture_publish(&st, frame, sizeof(frame)) != LLIR_ANDROID_AUDIO_ERR_BACKGROUND) return 20;
    if (llir_android_audio_playback_write_frame(&st, frame, sizeof(frame)) != LLIR_ANDROID_AUDIO_OK) return 21;
    if (llir_android_audio_test_playback_read(&st, out_buf, sizeof(out_buf), &out_len) != LLIR_ANDROID_AUDIO_OK) return 22;
    llir_android_audio_set_foreground(&st, 1);
    if (llir_android_audio_start_capture(&st) != LLIR_ANDROID_AUDIO_OK) return 24;
    if (llir_android_audio_test_capture_publish(&st, frame, sizeof(frame)) != LLIR_ANDROID_AUDIO_OK) return 25;
    llir_android_audio_set_permission(&st, 0);
    if (llir_android_audio_capture_queued_frames(&st) != 0U) return 26;
    if (llir_android_audio_capture_read_frame(&st, out_buf, sizeof(out_buf), &out_len) != LLIR_ANDROID_AUDIO_ERR_PERM) return 27;
    if (llir_android_audio_test_capture_publish(&st, frame, sizeof(frame)) != LLIR_ANDROID_AUDIO_ERR_PERM) return 28;
    if (llir_android_audio_playback_write_frame(&st, frame, sizeof(frame)) != LLIR_ANDROID_AUDIO_OK) return 29;
    if (llir_android_audio_test_playback_read(&st, out_buf, sizeof(out_buf), &out_len) != LLIR_ANDROID_AUDIO_OK) return 30;

    llir_android_audio_on_route_changed(&st);
    if (atomic_load_explicit(&st.route_epoch, memory_order_relaxed) != 2U) return 26;
    if (llir_android_audio_reconfigure(&st, 48000, 2, 20) != LLIR_ANDROID_AUDIO_OK || st.frame_bytes != 3840U) return 27;
#if !defined(_WIN32)
    if (llir_android_audio_reconfigure(&st, 16000, 1, 20) != LLIR_ANDROID_AUDIO_OK) return 28;
    llir_android_audio_set_permission(&st, 1);
    llir_android_audio_set_foreground(&st, 1);
    if (llir_android_audio_start_capture(&st) != LLIR_ANDROID_AUDIO_OK ||
        llir_android_audio_start_playback(&st) != LLIR_ANDROID_AUDIO_OK) return 29;
    AudioStressContext stress = { &st, ATOMIC_VAR_INIT(0), 0 };
    pthread_t producer;
    pthread_t consumer;
    if (pthread_create(&producer, NULL, audio_stress_producer, &stress) != 0) return 30;
    if (pthread_create(&consumer, NULL, audio_stress_consumer, &stress) != 0) return 31;
    if (pthread_join(producer, NULL) != 0 || pthread_join(consumer, NULL) != 0) return 32;
    if (atomic_load_explicit(&stress.failed, memory_order_relaxed) ||
        llir_android_audio_playback_queued_frames(&st) != 0U) return 33;
    atomic_store_explicit(&stress.failed, 0, memory_order_relaxed);
    stress.capture_mode = 1;
    if (pthread_create(&producer, NULL, audio_stress_producer, &stress) != 0) return 34;
    if (pthread_create(&consumer, NULL, audio_stress_consumer, &stress) != 0) return 35;
    if (pthread_join(producer, NULL) != 0 || pthread_join(consumer, NULL) != 0) return 36;
    if (atomic_load_explicit(&stress.failed, memory_order_relaxed) ||
        llir_android_audio_capture_queued_frames(&st) != 0U) return 37;
#endif
    llir_android_audio_stop(&st);
    llir_android_audio_shutdown(&st);
    llir_android_audio_shutdown(&st);

    llir_abi_shutdown();
    return 0;
}
"#,
    )
    .unwrap();

    let mut host_cmd = Command::new("clang");
    host_cmd
        .args([
            "-std=c11",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-DLLIR_ANDROID_AUDIO_TESTING",
            "-I",
        ])
        .arg(&dir)
        .arg(&host_c)
        .arg(dir.join("llir_android_audio.c"))
        .args(["-fsanitize=address,undefined"]);
    if cfg!(windows) {
        host_cmd.arg(dir.join("libaudio_mod.dll.a"));
    } else {
        host_cmd
            .arg(&library)
            .arg(format!("-Wl,-rpath,{}", dir.display()))
            .arg("-pthread");
    }
    host_cmd.arg("-o").arg(&host_bin);
    let hc_out = host_cmd.output().unwrap();
    assert!(
        hc_out.status.success(),
        "host compile failed:\n{}",
        String::from_utf8_lossy(&hc_out.stderr)
    );

    let run_out = Command::new(&host_bin).output().unwrap();
    assert!(
        run_out.status.success(),
        "audio host failed with code {:?}",
        run_out.status.code()
    );
    let _ = fs::remove_dir_all(&dir);
}
