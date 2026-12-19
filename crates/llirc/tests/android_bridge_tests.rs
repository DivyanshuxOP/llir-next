use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT_ID: AtomicUsize = AtomicUsize::new(0);

fn temp_dir(name: &str) -> PathBuf {
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "llir_android_bridge_{name}_{}_{}",
        std::process::id(),
        id
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn std_android_compiles_under_minimal_android_library_profile() {
    let dir = temp_dir("minimal_std");
    let src = dir.join("mod.llir");
    let c_out = dir.join("mod.c");
    let h_out = dir.join("mod.h");

    fs::write(
        &src,
        r#"(Import "std/android.llir")
(Fn step ((state Int) (ev Int)) -> Int
    (Ret (Call android_lifecycle_next_state state ev)))
(Export step)
(Fn pack ((ev Int) (seq Int) (arg0 Int) (label Str)) -> Str
    (Ret (Call android_encode_event ev seq arg0 label)))
(Export pack)
(Fn unpack_kind ((rec Str)) -> Int
    (Ret (Call android_event_kind rec)))
(Export unpack_kind)
(Fn unpack_label ((rec Str)) -> Str
    (Ret (Call android_event_label rec)))
(Export unpack_label)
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
        "std/android minimal library compile failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    let library = dir.join(if cfg!(windows) {
        "mod.dll"
    } else {
        "libmod.so"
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
            dir.join("libmod.dll.a").display()
        ));
    }
    lib_cmd.arg("-o").arg(&library);
    let lib_out = lib_cmd.output().unwrap();
    assert!(
        lib_out.status.success(),
        "shared build failed:\n{}",
        String::from_utf8_lossy(&lib_out.stderr)
    );

    // Copy host bridge files into temp dir and compile strict C11 host test
    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf();
    let bridge_dir = repo_root.join("templates/android/app/src/main/cpp");
    fs::copy(
        bridge_dir.join("llir_android_host.h"),
        dir.join("llir_android_host.h"),
    )
    .unwrap();
    fs::copy(
        bridge_dir.join("llir_android_host.c"),
        dir.join("llir_android_host.c"),
    )
    .unwrap();

    let host_c = dir.join("host.c");
    let host_bin = dir.join(if cfg!(windows) { "host.exe" } else { "host" });
    fs::write(
        &host_c,
        r#"#include "mod.h"
#include "llir_android_host.h"
#include <string.h>

typedef struct DispatchState {
    int32_t llir_state;
    int32_t seen;
    int32_t last_arg0;
} DispatchState;

static int32_t on_android_event(const LlirAndroidEvent* ev, void* user_data) {
    DispatchState* ds = (DispatchState*)user_data;
    LlirAbiValue args[2];
    LlirAbiValue out;
    LlirAbiError err;
    args[0].tag = LLIR_ABI_INT; args[0].flags = 0; args[0].as.integer = ds->llir_state;
    args[1].tag = LLIR_ABI_INT; args[1].flags = 0; args[1].as.integer = ev->kind;
    if (llir_abi_step(args, 2, &out, &err) != LLIR_ABI_OK) {
        llir_abi_error_release(&err);
        return -1;
    }
    ds->llir_state = out.as.integer;
    ds->seen += 1;
    ds->last_arg0 = ev->arg0;
    llir_abi_value_release(&out);
    return LLIR_ANDROID_OK;
}

int main(void) {
    if (llir_abi_init() != LLIR_ABI_OK) return 1;

    // 1. Test std/android pack/unpack + invalid event
    LlirAbiValue pack_args[4], pack_out;
    LlirAbiError err;
    pack_args[0] = (LlirAbiValue){ LLIR_ABI_INT, 0, { .integer = 8 } };
    pack_args[1] = (LlirAbiValue){ LLIR_ABI_INT, 0, { .integer = 42 } };
    pack_args[2] = (LlirAbiValue){ LLIR_ABI_INT, 0, { .integer = 1 } };
    pack_args[3] = (LlirAbiValue){ LLIR_ABI_UTF8, 0, { .utf8 = { (const uint8_t*)"perm:cam|ok", 11 } } };
    if (llir_abi_pack(pack_args, 4, &pack_out, &err) != LLIR_ABI_OK) return 2;

    LlirAbiValue kind_out, label_out;
    LlirAbiValue rec_arg = { LLIR_ABI_UTF8, 0, { .utf8 = { pack_out.as.utf8.data, pack_out.as.utf8.len } } };
    if (llir_abi_unpack_kind(&rec_arg, 1, &kind_out, &err) != LLIR_ABI_OK) return 3;
    if (kind_out.as.integer != 8) return 4;
    if (llir_abi_unpack_label(&rec_arg, 1, &label_out, &err) != LLIR_ABI_OK) return 5;
    if (label_out.as.utf8.len != 11 || memcmp(label_out.as.utf8.data, "perm:cam_ok", 11) != 0) return 6;
    llir_abi_value_release(&label_out);
    llir_abi_value_release(&kind_out);
    llir_abi_value_release(&pack_out);

    // 2. Host bridge: missing callback, invalid event, over-limit label, queue saturation
    LlirAndroidHostBridge bridge;
    llir_android_host_init(&bridge);
    if (llir_android_host_dispatch_one(&bridge, 1U) != LLIR_ANDROID_ERR_NO_CALLBACK) return 7;
    if (llir_android_host_push(&bridge, 99, 0, "bad") != LLIR_ANDROID_ERR_INVALID_EVENT) return 8;

    char too_long[140];
    memset(too_long, 'a', sizeof(too_long) - 1);
    too_long[sizeof(too_long) - 1] = '\0';
    if (llir_android_host_push(&bridge, 1, 0, too_long) != LLIR_ANDROID_ERR_LIMIT) return 9;

    for (size_t i = 0; i < LLIR_ANDROID_EVENT_CAP; i++) {
        if (llir_android_host_push(&bridge, 1, (int32_t)i, "ok") != LLIR_ANDROID_OK) return 10;
    }
    if (llir_android_host_push(&bridge, 1, 0, "overflow") != LLIR_ANDROID_ERR_QUEUE_FULL) return 11;

    DispatchState ds = { 0, 0, 0 };
    uint64_t handle_gen = 0;
    if (llir_android_host_set_callback(&bridge, on_android_event, &ds, &handle_gen) != LLIR_ANDROID_OK) return 12;
    if (llir_android_host_dispatch_one(&bridge, handle_gen) != LLIR_ANDROID_OK) return 13;
    if (ds.llir_state != 1 || ds.seen != 1) return 14;

    // 3. Activity recreation invalidates stale handle until new callback is registered
    uint64_t new_gen = llir_android_host_recreate(&bridge);
    if (new_gen <= handle_gen) return 15;
    if (llir_android_host_dispatch_one(&bridge, handle_gen) != LLIR_ANDROID_ERR_NO_CALLBACK) return 16;
    uint64_t handle_gen2 = 0;
    if (llir_android_host_set_callback(&bridge, on_android_event, &ds, &handle_gen2) != LLIR_ANDROID_OK) return 17;
    if (llir_android_host_dispatch_one(&bridge, handle_gen) != LLIR_ANDROID_ERR_STALE_HANDLE) return 18;
    if (llir_android_host_dispatch_one(&bridge, handle_gen2) != LLIR_ANDROID_ERR_QUEUE_EMPTY) return 19;
    if (ds.seen != 1) return 20;
    if (llir_android_host_push(&bridge, 1, 4242, "new-activity") != LLIR_ANDROID_OK) return 21;
    if (llir_android_host_dispatch_one(&bridge, handle_gen2) != LLIR_ANDROID_OK) return 22;
    if (ds.seen != 2 || ds.last_arg0 != 4242) return 23;

    llir_abi_shutdown();
    return 0;
}
"#,
    )
    .unwrap();

    let mut host_cmd = Command::new("clang");
    host_cmd
        .args(["-std=c11", "-Wall", "-Wextra", "-Werror", "-I"])
        .arg(&dir)
        .arg(&host_c)
        .arg(dir.join("llir_android_host.c"));
    if cfg!(windows) {
        host_cmd.arg(dir.join("libmod.dll.a"));
    } else {
        host_cmd
            .arg(&library)
            .arg(format!("-Wl,-rpath,{}", dir.display()));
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
        "bridge host failed with code {:?}",
        run_out.status.code()
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn cli_init_android_scaffolds_llir_and_llh_library_modules() {
    let dir = temp_dir("init_android");
    let proj_llh = dir.join("app_llh");
    let init_out = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .args(["init", "--android", proj_llh.to_str().unwrap(), "--llh"])
        .output()
        .unwrap();
    assert!(
        init_out.status.success(),
        "llirc init --android --llh failed: {}",
        String::from_utf8_lossy(&init_out.stderr)
    );

    let mod_llh = proj_llh.join("app/src/main/llir/module.llh");
    assert!(mod_llh.exists());
    let gradle_txt = fs::read_to_string(proj_llh.join("app/build.gradle.kts")).unwrap();
    assert!(gradle_txt.contains("src/main/llir/module.llh"));

    // Overwrite refusal without --force
    let no_force = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .args(["init", "--android", proj_llh.to_str().unwrap(), "--llh"])
        .output()
        .unwrap();
    assert!(!no_force.status.success());

    // Direct .llh compilation under --library --target=android
    let c_out = dir.join("llh_mod.c");
    let h_out = dir.join("llh_mod.h");
    let comp = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .args([
            mod_llh.to_str().unwrap(),
            "-c",
            "--library",
            "--target=android",
            "--header",
            h_out.to_str().unwrap(),
            "-o",
            c_out.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        comp.status.success(),
        "module.llh --library --target=android failed: {}",
        String::from_utf8_lossy(&comp.stderr)
    );
    let h_txt = fs::read_to_string(&h_out).unwrap();
    assert!(h_txt.contains("llir_abi_add"));
    assert!(h_txt.contains("llir_abi_lifecycle_step"));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn std_android_audio_compiles_under_minimal_android_library_profile() {
    let dir = temp_dir("minimal_std_audio");
    let src = dir.join("audio_mod.llir");
    let c_out = dir.join("audio_mod.c");
    let h_out = dir.join("audio_mod.h");

    fs::write(
        &src,
        r#"(Import "std/android/audio.llir")
(Fn frame_bytes ((rate Int) (ch Int) (ms Int)) -> Int
    (Ret (Call android_audio_frame_bytes rate ch ms)))
(Export frame_bytes)
(Fn can_capture ((perm Int) (fg Int) (st Int)) -> Int
    (Ret (Call android_audio_can_start_capture perm fg st)))
(Export can_capture)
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
        "std/android/audio minimal library compile failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let h_txt = fs::read_to_string(&h_out).unwrap();
    assert!(h_txt.contains("llir_abi_frame_bytes"));
    assert!(h_txt.contains("llir_abi_can_capture"));
    let _ = fs::remove_dir_all(&dir);
}
