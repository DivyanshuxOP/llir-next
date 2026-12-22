"""Build a standalone LLIR GPU test kit for the current OS and architecture."""
import argparse
import hashlib
import os
from pathlib import Path
import platform
import shutil
import subprocess
import tempfile
import zipfile

ROOT = Path(__file__).resolve().parent.parent


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--llirc", type=Path, default=ROOT / "target" / "release" / ("llirc.exe" if os.name == "nt" else "llirc"))
    parser.add_argument("--cc", default="clang" if os.name == "nt" else "cc")
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    system = platform.system().lower()
    if system not in ("windows", "linux"):
        parser.error("build on Windows or Linux")
    arch = platform.machine().lower()
    output = args.output or ROOT / "dist" / f"llir-gpu-friend-v2-{system}-{arch}.zip"
    output = output.resolve()
    output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="llir-gpu-kit-") as tmp:
        work = Path(tmp)
        kit = work / "llir-gpu-friend"
        kit.mkdir()
        source = work / "probe.llir"
        source.write_text("(P (GPUInfo))\n", encoding="utf-8")
        emitted = work / "runtime.c"
        subprocess.run([str(args.llirc.resolve()), "-c", "--cap=gpu", str(source), "-o", str(emitted)], check=True)
        runtime = emitted.read_text(encoding="utf-8")
        marker = "LLIR_FN int llir_gpu_exec_f32("
        branch = "if (!cache_hit) {"
        if runtime.count(marker) != 1 or runtime.count(branch) != 1:
            raise RuntimeError("GPU cache instrumentation no longer matches the runtime")
        runtime = runtime.replace(marker, "static unsigned long friend_cache_hits = 0, friend_cache_misses = 0;\n" + marker)
        runtime = runtime.replace(branch, "if (cache_hit) ++friend_cache_hits; else ++friend_cache_misses;\n    " + branch)
        pos = runtime.rfind("int main(")
        if pos < 0:
            raise RuntimeError("could not locate generated main")
        driver = (ROOT / "tools/gpu_friend/driver.c").read_text(encoding="utf-8")
        combined = kit / "llir-gpu-source.c"
        combined.write_text(runtime[:pos] + driver, encoding="utf-8")
        exe = kit / ("llir-gpu-test.exe" if os.name == "nt" else "llir-gpu-test")
        flags = ["-static", "-lws2_32", "-lgdi32", "-luser32"] if os.name == "nt" else ["-pthread", "-ldl", "-lm"]
        subprocess.run([args.cc, "-O2", "-std=c11", str(combined), "-o", str(exe), *flags], check=True)
        shutil.copy(ROOT / "tools/gpu_friend/README.txt", kit / "README.txt")
        shutil.copy(ROOT / "LICENSE", kit / "LICENSE.txt")
        (kit / "Run-Windows.bat").write_text(
            '@echo off\ncd /d "%~dp0"\nllir-gpu-test.exe\necho.\npause\n', encoding="ascii")
        (kit / "run-linux.sh").write_text(
            '#!/bin/sh\ncd "$(dirname "$0")" || exit 1\nchmod +x ./llir-gpu-test\n./llir-gpu-test\n', encoding="ascii")
        manifest = hashlib.sha256(exe.read_bytes()).hexdigest()
        (kit / "SHA256.txt").write_text(f"{manifest}  {exe.name}\n", encoding="ascii")
        with zipfile.ZipFile(output, "w", zipfile.ZIP_DEFLATED) as archive:
            for path in sorted(kit.iterdir()):
                archive.write(path, "llir-gpu-friend/" + path.name)
    print(output)


if __name__ == "__main__":
    main()
