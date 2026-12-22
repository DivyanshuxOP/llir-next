import os
import pathlib
import subprocess
import tempfile
import shutil

ROOT = pathlib.Path(__file__).resolve().parent.parent
LLIRC = ROOT / "target" / "release" / ("llirc.exe" if os.name == "nt" else "llirc")
NDK_BIN = pathlib.Path(
    os.environ.get(
        "ANDROID_NDK_BIN",
        os.path.expandvars(
            r"%LOCALAPPDATA%\Android\Sdk\ndk\29.0.13846066\toolchains\llvm\prebuilt\windows-x86_64\bin"
        ),
    )
)

BENCH_HOST_C = r"""
#include "mod.h"
#include "llir_android_net.h"
#include "llir_android_audio.h"
#include <stdio.h>
#include <string.h>
#include <time.h>

static double elapsed_ns(struct timespec a, struct timespec b) {
    return (double)(b.tv_sec - a.tv_sec) * 1e9 + (double)(b.tv_nsec - a.tv_nsec);
}

int main(void) {
    if (llir_abi_init() != LLIR_ABI_OK) return 1;
    struct timespec t0, t1;

    /* 1. 100,000 scalar ABI calls */
    LlirAbiValue add_args[2], out;
    LlirAbiError err;
    add_args[0] = (LlirAbiValue){ LLIR_ABI_INT, 0, { .integer = 20 } };
    add_args[1] = (LlirAbiValue){ LLIR_ABI_INT, 0, { .integer = 22 } };
    timespec_get(&t0, TIME_UTC);
    for (int i = 0; i < 100000; i++) {
        if (llir_abi_add(add_args, 2, &out, &err) != LLIR_ABI_OK) return 2;
    }
    timespec_get(&t1, TIME_UTC);
    double add_ns = elapsed_ns(t0, t1) / 100000.0;

    /* 2. 20,000 UTF-8 ABI calls + release */
    LlirAbiValue echo_arg = { LLIR_ABI_UTF8, 0, { .utf8 = { (const uint8_t*)"android-bench", 13 } } };
    timespec_get(&t0, TIME_UTC);
    for (int i = 0; i < 20000; i++) {
        if (llir_abi_echo(&echo_arg, 1, &out, &err) != LLIR_ABI_OK) return 3;
        llir_abi_value_release(&out);
    }
    timespec_get(&t1, TIME_UTC);
    double echo_ns = elapsed_ns(t0, t1) / 20000.0;

    /* 3. 1,000 UDP loopback round-trips */
    LlirAndroidNetCtx nctx;
    llir_android_net_init(&nctx, 37, 1U);
    llir_android_net_set_permission(&nctx, 1);
    LlirAndroidUdpSocket rx, tx;
    if (llir_android_udp_open(&nctx, &rx, "127.0.0.1", 0) != LLIR_ANDROID_NET_OK) return 4;
    if (llir_android_udp_open(&nctx, &tx, "127.0.0.1", 0) != LLIR_ANDROID_NET_OK) return 5;
    uint8_t pkt[64];
    memset(pkt, 'p', sizeof(pkt));
    uint8_t rbuf[128];
    size_t rlen = 0;
    timespec_get(&t0, TIME_UTC);
    for (int i = 0; i < 1000; i++) {
        if (llir_android_udp_send(&nctx, &tx, "127.0.0.1", rx.bound_port, pkt, sizeof(pkt)) != LLIR_ANDROID_NET_OK) return 6;
        if (llir_android_udp_recv(&nctx, &rx, rbuf, sizeof(rbuf), &rlen, 1000) != LLIR_ANDROID_NET_OK) return 7;
    }
    timespec_get(&t1, TIME_UTC);
    double udp_us = (elapsed_ns(t0, t1) / 1000.0) / 1000.0;
    llir_android_udp_close(&tx);
    llir_android_udp_close(&rx);

    /* 4. 100,000 audio 640-byte frame push+pop */
    LlirAndroidAudioStream ast;
    if (llir_android_audio_init(&ast, 16000, 1, 20) != LLIR_ANDROID_AUDIO_OK) return 8;
    llir_android_audio_set_permission(&ast, 1);
    llir_android_audio_set_foreground(&ast, 1);
    if (llir_android_audio_start_capture(&ast) != LLIR_ANDROID_AUDIO_OK) return 9;
    if (llir_android_audio_start_playback(&ast) != LLIR_ANDROID_AUDIO_OK) return 10;
    uint8_t af[640], aout[640];
    size_t alen = 0;
    memset(af, 0x33, sizeof(af));
    timespec_get(&t0, TIME_UTC);
    for (int i = 0; i < 100000; i++) {
        if (llir_android_audio_playback_write_frame(&ast, af, sizeof(af)) != LLIR_ANDROID_AUDIO_OK) return 11;
        if (llir_android_audio_test_playback_read(&ast, aout, sizeof(aout), &alen) != LLIR_ANDROID_AUDIO_OK) return 12;
    }
    timespec_get(&t1, TIME_UTC);
    double audio_ns = elapsed_ns(t0, t1) / 100000.0;
    llir_android_audio_shutdown(&ast);

    llir_abi_shutdown();
    printf("ABI_ADD_NS=%.1f\nABI_ECHO_NS=%.1f\nUDP_RTT_US=%.2f\nAUDIO_FRAME_NS=%.1f\n",
           add_ns, echo_ns, udp_us, audio_ns);
    return 0;
}
"""


def check_ndk_symbols() -> None:
    cxx_dir = ROOT / "templates" / "android" / "app" / "build" / "intermediates" / "cxx"
    nm = NDK_BIN / ("llvm-nm.exe" if os.name == "nt" else "llvm-nm")
    if not nm.exists() or not cxx_dir.exists():
        print("NDK symbol audit skipped (build artifacts or llvm-nm not found)")
        return
    for abi in ("arm64-v8a", "x86_64"):
        matches = [p for p in cxx_dir.rglob("libllir_module.so") if abi in str(p)]
        assert matches, f"Missing libllir_module.so for {abi}"
        res = subprocess.run(
            [str(nm), "-D", "--defined-only", str(matches[0])],
            capture_output=True,
            text=True,
            check=True,
        )
        syms = [line.split()[-1] for line in res.stdout.strip().splitlines() if line.strip()]
        bad = [s for s in syms if not s.startswith("llir_abi_")]
        assert not bad, f"Unexpected exported symbols for {abi}: {bad}"
        print(f"NDK {abi} symbol audit OK ({len(syms)} llir_abi_* symbols)")


def run_host_bench() -> None:
    cpp_dir = ROOT / "templates" / "android" / "app" / "src" / "main" / "cpp"
    mod_llir = ROOT / "templates" / "android" / "app" / "src" / "main" / "llir" / "module.llir"
    with tempfile.TemporaryDirectory() as td:
        tmp = pathlib.Path(td)
        subprocess.run(
            [
                str(LLIRC),
                str(mod_llir),
                "-c",
                "--library",
                "--target=android",
                "--header",
                str(tmp / "mod.h"),
                "-o",
                str(tmp / "mod.c"),
            ],
            check=True,
            capture_output=True,
        )
        for name in (
            "llir_android_net.h",
            "llir_android_net.c",
            "llir_android_audio.h",
            "llir_android_audio.c",
        ):
            shutil.copy(cpp_dir / name, tmp / name)
        (tmp / "bench.c").write_text(BENCH_HOST_C, encoding="utf-8")

        lib_cmd = [
            "clang",
            "-std=c11",
            "-O2",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-Wno-unused-function",
            "-Wno-parentheses-equality",
            "-shared",
        ]
        if os.name != "nt":
            lib_cmd.append("-fPIC")
        lib_cmd.append(str(tmp / "mod.c"))
        if os.name == "nt":
            lib_cmd.append(f"-Wl,--out-implib,{tmp / 'libmod.dll.a'}")
            lib_cmd.extend(["-o", str(tmp / "mod.dll")])
        else:
            lib_cmd.extend(["-o", str(tmp / "libmod.so")])
        subprocess.run(lib_cmd, check=True)

        host_cmd = [
            "clang",
            "-std=c11",
            "-O2",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-DLLIR_ANDROID_AUDIO_TESTING",
            "-I",
            str(tmp),
            str(tmp / "bench.c"),
            str(tmp / "llir_android_net.c"),
            str(tmp / "llir_android_audio.c"),
        ]
        if os.name == "nt":
            host_cmd.extend([str(tmp / "libmod.dll.a"), "-lws2_32", "-o", str(tmp / "bench.exe")])
            exe = tmp / "bench.exe"
        else:
            host_cmd.extend([str(tmp / "libmod.so"), f"-Wl,-rpath,{tmp}", "-o", str(tmp / "bench")])
            exe = tmp / "bench"
        subprocess.run(host_cmd, check=True)
        out = subprocess.run([str(exe)], capture_output=True, text=True, check=True)
        print(out.stdout.strip())


if __name__ == "__main__":
    check_ndk_symbols()
    run_host_bench()
