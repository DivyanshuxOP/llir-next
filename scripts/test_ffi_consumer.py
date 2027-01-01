"""Rebuild a pinned native adapter and independent LLIR consumer offline."""
import argparse
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--llirc", required=True, type=Path)
    args = parser.parse_args()
    compiler = shutil.which("clang") or shutil.which("gcc")
    if not compiler:
        parser.error("clang or gcc is required")
    with tempfile.TemporaryDirectory(prefix="llir-consumer-") as tmp:
        root = Path(tmp)
        library = root / ("adapter.dll" if os.name == "nt" else "libadapter.so")
        shutil.copy(ROOT / "examples/ffi_pinned_adapter/adapter_v1.c", root / "adapter.c")
        flags = ["-shared", "-O2", "-std=c11", "-Wall", "-Wextra", "-Werror"]
        if os.name != "nt":
            flags.append("-fPIC")
        subprocess.run([compiler, *flags, str(root / "adapter.c"), "-o", str(library)], check=True)
        source = (ROOT / "examples/ffi_pinned_adapter/main.llir").read_text(encoding="utf-8")
        # Native loaders require an explicit path for libraries in the working directory.
        source += '\n(Set r (Call safe_add "./' + library.name + '" 800 500))\n'
        source += '(If (Not (IsOk r)) (Ret 1))\n(P (Str (ResultValue r)))\n'
        (root / "consumer.llir").write_text(source, encoding="utf-8")
        llirc = args.llirc.resolve()
        exe = root / ("consumer.exe" if os.name == "nt" else "consumer")
        subprocess.run([str(llirc), str(root / "consumer.llir"), "--cap=ffi", "-o", str(exe)],
                       cwd=root, check=True)
        result = subprocess.run([str(exe)], cwd=root, capture_output=True, text=True, check=True)
        if result.stdout.strip() != "1000":
            raise ValueError(f"unexpected adapter result: {result.stdout!r}")
        denied = subprocess.run([str(llirc), "check", str(root / "consumer.llir"), "--cap=none"],
                                cwd=root, capture_output=True)
        if denied.returncode == 0:
            raise ValueError("FFI capability was not enforced")
        print("Offline adapter build, consumer and denied capability verified")


if __name__ == "__main__":
    main()
