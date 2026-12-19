use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT_ID: AtomicUsize = AtomicUsize::new(0);

fn temp_dir(name: &str) -> PathBuf {
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "llir_android_net_{name}_{}_{}",
        std::process::id(),
        id
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn android_local_net_permissions_replay_and_loopback_udp() {
    let dir = temp_dir("local_net");
    let src = dir.join("net_mod.llir");
    let c_out = dir.join("net_mod.c");
    let h_out = dir.join("net_mod.h");

    fs::write(
        &src,
        r#"(Import "std/android.llir")
(Fn encode_pkt ((room Str) (peer Str) (seq Int) (msg Str)) -> Str
    (Ret (Call android_net_encode_frame room peer seq msg)))
(Export encode_pkt)
(Fn accept_pkt ((expected_room Str) (last_seq Int) (pkt Str)) -> Int
    (Ret (Call android_net_should_accept_frame expected_room last_seq pkt)))
(Export accept_pkt)
(Fn pkt_payload ((pkt Str)) -> Str
    (Ret (Call android_net_frame_payload pkt)))
(Export pkt_payload)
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
        "net_mod compile failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    let library = dir.join(if cfg!(windows) {
        "net_mod.dll"
    } else {
        "libnet_mod.so"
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
            dir.join("libnet_mod.dll.a").display()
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
        bridge_dir.join("llir_android_net.h"),
        dir.join("llir_android_net.h"),
    )
    .unwrap();
    fs::copy(
        bridge_dir.join("llir_android_net.c"),
        dir.join("llir_android_net.c"),
    )
    .unwrap();

    let host_c = dir.join("host.c");
    let host_bin = dir.join(if cfg!(windows) { "host.exe" } else { "host" });
    fs::write(
        &host_c,
        r#"#include "net_mod.h"
#include "llir_android_net.h"
#include <string.h>

static void dummy_nsd(const char* name, const char* ip, uint16_t port, void* ud) {
    (void)name; (void)ip; (void)port; (void)ud;
}

int main(void) {
    if (llir_abi_init() != LLIR_ABI_OK) return 1;

    // 1. Denied permission on API 37 yields typed error and zero traffic
    LlirAndroidNetCtx ctx;
    llir_android_net_init(&ctx, 37, 1U);
    LlirAndroidUdpSocket rx, tx;
    if (llir_android_udp_open(&ctx, &rx, "127.0.0.1", 0) != LLIR_ANDROID_NET_ERR_PERMISSION_DENIED) return 2;
    if (llir_android_nsd_browse(&ctx, 1U, "_llir._udp.", dummy_nsd, NULL) != LLIR_ANDROID_NET_ERR_PERMISSION_DENIED) return 3;
    if (ctx.tx_packets != 0U || ctx.nsd_calls != 0U) return 4;

    // 2. Grant permission on API 37 -> open loopback UDP sockets, encode frame, send & recv
    llir_android_net_set_permission(&ctx, 1);
    if (llir_android_udp_open(&ctx, &rx, "127.0.0.1", 0) != LLIR_ANDROID_NET_OK) return 5;
    if (llir_android_udp_open(&ctx, &tx, "127.0.0.1", 0) != LLIR_ANDROID_NET_OK) return 6;
    if (llir_android_nsd_browse(&ctx, 1U, "_llir._udp.", dummy_nsd, NULL) != LLIR_ANDROID_NET_OK) return 7;
    if (llir_android_nsd_browse(&ctx, 99U, "_llir._udp.", dummy_nsd, NULL) != LLIR_ANDROID_NET_ERR_STALE_HANDLE) return 8;

    LlirAbiValue enc_args[4], enc_out;
    LlirAbiError err;
    enc_args[0] = (LlirAbiValue){ LLIR_ABI_UTF8, 0, { .utf8 = { (const uint8_t*)"room1", 5 } } };
    enc_args[1] = (LlirAbiValue){ LLIR_ABI_UTF8, 0, { .utf8 = { (const uint8_t*)"peerA", 5 } } };
    enc_args[2] = (LlirAbiValue){ LLIR_ABI_INT, 0, { .integer = 7 } };
    enc_args[3] = (LlirAbiValue){ LLIR_ABI_UTF8, 0, { .utf8 = { (const uint8_t*)"ping", 4 } } };
    if (llir_abi_encode_pkt(enc_args, 4, &enc_out, &err) != LLIR_ABI_OK) return 9;

    if (llir_android_udp_send(&ctx, &tx, "127.0.0.1", rx.bound_port, enc_out.as.utf8.data, enc_out.as.utf8.len) != LLIR_ANDROID_NET_OK) return 10;

    uint8_t buf[1500];
    size_t rlen = 0;
    if (llir_android_udp_recv(&ctx, &rx, buf, sizeof(buf), &rlen, 1000) != LLIR_ANDROID_NET_OK) return 11;

    LlirAbiValue acc_args[3], acc_out;
    acc_args[0] = (LlirAbiValue){ LLIR_ABI_UTF8, 0, { .utf8 = { (const uint8_t*)"room1", 5 } } };
    acc_args[1] = (LlirAbiValue){ LLIR_ABI_INT, 0, { .integer = 6 } };
    acc_args[2] = (LlirAbiValue){ LLIR_ABI_UTF8, 0, { .utf8 = { buf, rlen } } };
    if (llir_abi_accept_pkt(acc_args, 3, &acc_out, &err) != LLIR_ABI_OK || acc_out.as.integer != 1) return 12;

    // Replay check (seq 7 <= last_seq 7) -> rejected
    acc_args[1].as.integer = 7;
    if (llir_abi_accept_pkt(acc_args, 3, &acc_out, &err) != LLIR_ABI_OK || acc_out.as.integer != 0) return 13;

    // Wrong room -> rejected
    acc_args[0] = (LlirAbiValue){ LLIR_ABI_UTF8, 0, { .utf8 = { (const uint8_t*)"other", 5 } } };
    acc_args[1].as.integer = 0;
    if (llir_abi_accept_pkt(acc_args, 3, &acc_out, &err) != LLIR_ABI_OK || acc_out.as.integer != 0) return 14;

    // Oversized datagram (> 1400 bytes) rejected
    uint8_t huge[1401];
    memset(huge, 'x', sizeof(huge));
    if (llir_android_udp_send(&ctx, &tx, "127.0.0.1", rx.bound_port, huge, sizeof(huge)) != LLIR_ANDROID_NET_ERR_INVALID_ARG) return 15;

    // 3. Permission revocation mid-session blocks send immediately
    uint64_t before_tx = ctx.tx_packets;
    llir_android_net_set_permission(&ctx, 0);
    if (llir_android_udp_send(&ctx, &tx, "127.0.0.1", rx.bound_port, enc_out.as.utf8.data, enc_out.as.utf8.len) != LLIR_ANDROID_NET_ERR_PERMISSION_DENIED) return 16;
    if (ctx.tx_packets != before_tx) return 17;

    // 4. Interface loss & cancellation
    llir_android_net_set_permission(&ctx, 1);
    llir_android_net_set_interface(&ctx, 0);
    if (llir_android_udp_send(&ctx, &tx, "127.0.0.1", rx.bound_port, enc_out.as.utf8.data, enc_out.as.utf8.len) != LLIR_ANDROID_NET_ERR_INTERFACE_LOST) return 18;
    llir_android_net_set_interface(&ctx, 1);
    llir_android_net_cancel(&ctx);
    if (llir_android_udp_recv(&ctx, &rx, buf, sizeof(buf), &rlen, 50) != LLIR_ANDROID_NET_ERR_CANCELLED) return 19;

    llir_abi_value_release(&enc_out);
    llir_android_udp_close(&tx);
    llir_android_udp_close(&rx);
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
        .arg(dir.join("llir_android_net.c"));
    if cfg!(windows) {
        host_cmd.arg(dir.join("libnet_mod.dll.a")).arg("-lws2_32");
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
        "net host failed with code {:?}",
        run_out.status.code()
    );
    let _ = fs::remove_dir_all(&dir);
}
