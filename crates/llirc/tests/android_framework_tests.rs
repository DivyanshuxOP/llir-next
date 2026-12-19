use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT_ID: AtomicUsize = AtomicUsize::new(0);

fn temp_dir(name: &str) -> PathBuf {
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "llir_android_fw_{name}_{}_{}",
        std::process::id(),
        id
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn android_activity_permission_recheck_and_lifecycle_teardown_contract() {
    let activity = include_str!(
        "../../../templates/android/app/src/main/java/dev/llir/template/MainActivity.java"
    );
    let platform = include_str!(
        "../../../templates/android/app/src/main/java/dev/llir/template/LlirAndroidPlatform.java"
    );

    let permission_result = activity
        .split("public void onRequestPermissionsResult(")
        .nth(1)
        .expect("permission callback exists");
    let permission_result = permission_result
        .split("private void startPlatformProbes()")
        .next()
        .expect("permission callback is bounded");
    assert!(permission_result.contains("hasAllRequestedPermissions()"));
    assert!(permission_result.contains("nativePushLifecycle(8, granted"));
    assert!(
        !permission_result.contains("grantResults.length > 0 && grantResults[0] == 0"),
        "permission state must be re-read because the callback can report partial grants"
    );

    assert!(platform.contains("Build.VERSION.SDK_INT >= 33"));
    assert!(platform.contains("Manifest.permission.POST_NOTIFICATIONS"));
    assert!(platform.contains("activity.requestPermissions"));

    let destroy = activity
        .split("protected void onDestroy()")
        .nth(1)
        .expect("onDestroy exists");
    let stop_nsd = destroy
        .find("LlirAndroidPlatform.stopNsdDiscovery()")
        .unwrap();
    let lifecycle = destroy.find("nativePushLifecycle(6,").unwrap();
    let recreate = destroy.find("nativeRecreateHost()").unwrap();
    let shutdown = destroy.find("nativeShutdownHost()").unwrap();
    assert!(stop_nsd < lifecycle && lifecycle < recreate && lifecycle < shutdown);
    assert!(destroy.contains("if (isChangingConfigurations())"));
}

#[test]
fn android_host_recreation_discards_events_from_old_activity_generation() {
    let dir = temp_dir("host_recreate");
    let host_c = dir.join("host_test.c");
    let host_bin = dir.join(if cfg!(windows) {
        "host_test.exe"
    } else {
        "host_test"
    });
    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf();
    let bridge_dir = repo_root.join("templates/android/app/src/main/cpp");
    fs::write(
        &host_c,
        r#"#include "llir_android_host.h"
#include <string.h>

typedef struct Hits {
    int count;
    uint64_t seq;
    uint64_t generation;
    char label[LLIR_ANDROID_LABEL_MAX + 1U];
} Hits;

static int32_t record_event(const LlirAndroidEvent* ev, void* user_data) {
    Hits* hits = (Hits*)user_data;
    hits->count += 1;
    hits->seq = ev->seq;
    hits->generation = ev->generation;
    memcpy(hits->label, ev->label, sizeof(hits->label));
    return LLIR_ANDROID_OK;
}

int main(void) {
    LlirAndroidHostBridge bridge;
    Hits old_hits = {0};
    Hits new_hits = {0};
    uint64_t old_generation = 0U;
    uint64_t new_generation = 0U;
    llir_android_host_init(&bridge);
    if (llir_android_host_set_callback(&bridge, record_event, &old_hits, &old_generation) != LLIR_ANDROID_OK) return 1;
    if (llir_android_host_push(&bridge, 1, 11, "old-activity") != LLIR_ANDROID_OK) return 2;
    LlirAndroidEvent old_event = bridge.queue[bridge.head];

    new_generation = llir_android_host_recreate(&bridge);
    if (new_generation == old_generation || bridge.head != 0U || bridge.count != 0U) return 3;
    if (llir_android_host_set_callback(&bridge, record_event, &new_hits, NULL) != LLIR_ANDROID_OK) return 4;
    if (llir_android_host_dispatch_one(&bridge, new_generation) != LLIR_ANDROID_ERR_QUEUE_EMPTY) return 5;
    if (old_hits.count != 0 || new_hits.count != 0) return 6;

    /* A producer racing recreation may still surface a stale queue entry. */
    bridge.queue[bridge.head] = old_event;
    bridge.count = 1U;
    if (llir_android_host_dispatch_one(&bridge, new_generation) != LLIR_ANDROID_ERR_STALE_HANDLE) return 7;
    if (new_hits.count != 0) return 8;

    if (llir_android_host_push(&bridge, 2, 22, "new-activity") != LLIR_ANDROID_OK) return 9;
    if (llir_android_host_dispatch_one(&bridge, new_generation) != LLIR_ANDROID_OK) return 10;
    if (new_hits.count != 1 || new_hits.generation != new_generation ||
        strcmp(new_hits.label, "new-activity") != 0 || old_hits.count != 0) return 11;
    return 0;
}
"#,
    )
    .unwrap();

    let mut compile = Command::new("clang");
    compile
        .args(["-std=c11", "-Wall", "-Wextra", "-Werror", "-I"])
        .arg(&bridge_dir)
        .arg(&host_c)
        .arg(bridge_dir.join("llir_android_host.c"))
        .arg("-o")
        .arg(&host_bin);
    let output = compile.output().unwrap();
    assert!(
        output.status.success(),
        "host lifecycle test compile failed:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let run = Command::new(&host_bin).output().unwrap();
    assert!(
        run.status.success(),
        "host lifecycle test failed with code {:?}",
        run.status.code()
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn android_ui_bridge_and_platform_services_contracts() {
    let dir = temp_dir("ui_svc");
    let src = dir.join("fw_mod.llir");
    let c_out = dir.join("fw_mod.c");
    let h_out = dir.join("fw_mod.h");

    fs::write(
        &src,
        r#"(Import "std/android.llir")
(Fn ui_node ((id Int) (kind Int) (label Str) (en Int)) -> Str
    (Ret (Call android_ui_encode_node id kind label en)))
(Export ui_node)
(Fn saf_ok ((uri Str)) -> Int
    (Ret (Call android_saf_is_valid_uri uri)))
(Export saf_ok)
(Fn ks_ok ((key Str)) -> Int
    (Ret (Call android_keystore_is_valid_key key)))
(Export ks_ok)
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
        "fw_mod compile failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    let library = dir.join(if cfg!(windows) {
        "fw_mod.dll"
    } else {
        "libfw_mod.so"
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
            dir.join("libfw_mod.dll.a").display()
        ));
    }
    lib_cmd.arg("-o").arg(&library);
    assert!(lib_cmd.output().unwrap().status.success());

    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf();
    let bridge_dir = repo_root.join("templates/android/app/src/main/cpp");
    for f in [
        "llir_android_ui.h",
        "llir_android_ui.c",
        "llir_android_services.h",
        "llir_android_services.c",
    ] {
        fs::copy(bridge_dir.join(f), dir.join(f)).unwrap();
    }

    let host_c = dir.join("host.c");
    let host_bin = dir.join(if cfg!(windows) { "host.exe" } else { "host" });
    fs::write(
        &host_c,
        r#"#include "fw_mod.h"
#include "llir_android_ui.h"
#include "llir_android_services.h"
#include <string.h>

int main(void) {
    if (llir_abi_init() != LLIR_ABI_OK) return 1;

    // 1. std/android UI node + SAF URI + Keystore validation
    LlirAbiValue uargs[4], out;
    LlirAbiError err;
    uargs[0] = (LlirAbiValue){ LLIR_ABI_INT, 0, { .integer = 1 } };
    uargs[1] = (LlirAbiValue){ LLIR_ABI_INT, 0, { .integer = 2 } };
    uargs[2] = (LlirAbiValue){ LLIR_ABI_UTF8, 0, { .utf8 = { (const uint8_t*)"Send|Now", 8 } } };
    uargs[3] = (LlirAbiValue){ LLIR_ABI_INT, 0, { .integer = 1 } };
    if (llir_abi_ui_node(uargs, 4, &out, &err) != LLIR_ABI_OK) return 2;
    if (out.as.utf8.len != 14 || memcmp(out.as.utf8.data, "1|2|1|Send_Now", 14) != 0) return 3;
    llir_abi_value_release(&out);

    LlirAbiValue uri_good = { LLIR_ABI_UTF8, 0, { .utf8 = { (const uint8_t*)"content://com.app/doc/1", 23 } } };
    LlirAbiValue uri_bad  = { LLIR_ABI_UTF8, 0, { .utf8 = { (const uint8_t*)"/sdcard/secret.txt", 18 } } };
    if (llir_abi_saf_ok(&uri_good, 1, &out, &err) != LLIR_ABI_OK || out.as.integer != 1) return 4;
    if (llir_abi_saf_ok(&uri_bad, 1, &out, &err) != LLIR_ABI_OK || out.as.integer != 0) return 5;

    LlirAbiValue ks_bad = { LLIR_ABI_UTF8, 0, { .utf8 = { (const uint8_t*)"../bad", 6 } } };
    if (llir_abi_ks_ok(&ks_bad, 1, &out, &err) != LLIR_ABI_OK || out.as.integer != 0) return 6;

    // 2. Bounded UI tree (32 nodes max, updates in-place, revision increment)
    LlirAndroidUiTree tree;
    memset(&tree, 0, sizeof(tree));
    for (int32_t i = 0; i < (int32_t)LLIR_ANDROID_UI_MAX_NODES; i++) {
        if (llir_android_ui_put_node(&tree, i, 1, "item", 1) != LLIR_ANDROID_UI_OK) return 7;
    }
    if (llir_android_ui_put_node(&tree, 99, 1, "overflow", 1) != LLIR_ANDROID_UI_ERR_FULL) return 8;
    if (llir_android_ui_put_node(&tree, 0, 2, "updated", 0) != LLIR_ANDROID_UI_OK) return 9;
    llir_android_ui_commit(&tree);
    if (tree.revision != 1U || strcmp(tree.nodes[0].label, "updated") != 0) return 10;

    // 3. Platform services (SAF perm, Keystore roundtrip, API 33+ POST_NOTIFICATIONS, WorkManager, shutdown)
    LlirAndroidSvcCtx svc;
    llir_android_svc_init(&svc, 36);
    if (llir_android_saf_check_uri(&svc, "content://com.app/doc/1") != LLIR_ANDROID_SVC_ERR_PERM) return 11;
    svc.has_saf_perm = 1;
    if (llir_android_saf_check_uri(&svc, "content://com.app/doc/1") != LLIR_ANDROID_SVC_OK) return 12;
    if (llir_android_saf_check_uri(&svc, "file:///etc/passwd") != LLIR_ANDROID_SVC_ERR_INVALID) return 13;

    if (llir_android_keystore_put(&svc, "api_tok", "secret-val") != LLIR_ANDROID_SVC_OK) return 14;
    char kv[64];
    if (llir_android_keystore_get(&svc, "api_tok", kv, sizeof(kv)) != LLIR_ANDROID_SVC_OK || strcmp(kv, "secret-val") != 0) return 15;

    if (llir_android_notify_post(&svc, "alerts", "Ready") != LLIR_ANDROID_SVC_ERR_PERM) return 16;
    svc.has_notify_perm = 1;
    if (llir_android_notify_post(&svc, "alerts", "Ready") != LLIR_ANDROID_SVC_OK || svc.notifications_posted != 1U) return 17;
    if (llir_android_work_enqueue(&svc, "sync_job") != LLIR_ANDROID_SVC_OK || svc.work_scheduled != 1U) return 18;

    llir_android_svc_shutdown(&svc);
    if (llir_android_work_enqueue(&svc, "after_stop") != LLIR_ANDROID_SVC_ERR_SHUTDOWN) return 19;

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
        .arg(dir.join("llir_android_ui.c"))
        .arg(dir.join("llir_android_services.c"));
    if cfg!(windows) {
        host_cmd.arg(dir.join("libfw_mod.dll.a"));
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
        "framework host failed with code {:?}",
        run_out.status.code()
    );

    // 4. Verify llirc build --target=android fails cleanly outside an Android project
    let bad_build = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .args(["build", "--target=android"])
        .current_dir(&dir)
        .output()
        .unwrap();
    assert!(!bad_build.status.success());
    assert!(String::from_utf8_lossy(&bad_build.stderr).contains("llirc init --android"));

    let _ = fs::remove_dir_all(&dir);
}
