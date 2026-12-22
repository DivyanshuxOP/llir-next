"""Exercise SDL resize, synthetic text/close events, and reopen on a visible window."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parent.parent


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--sdl", type=Path, required=True)
    parser.add_argument("--llirc", type=Path, default=ROOT / "target/release" / ("llirc.exe" if os.name == "nt" else "llirc"))
    parser.add_argument("--cc", default="clang" if os.name == "nt" else "cc")
    parser.add_argument("--report", type=Path, required=True)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="llir-sdl-lifecycle-") as tmp:
        root = Path(tmp)
        src, c = root / "probe.llir", root / "probe.c"
        exe = root / ("probe.exe" if os.name == "nt" else "probe")
        src.write_text('(Set w (SdlOpen "probe" 320 200))\n', encoding="utf-8")
        subprocess.run([str(args.llirc.resolve()), "-c", "--cap=ffi", str(src), "-o", str(c)], check=True)
        runtime = c.read_text(encoding="utf-8")
        pos = runtime.rfind("int main(")
        if pos < 0:
            raise RuntimeError("generated main not found")
        c.write_text(runtime[:pos] + (ROOT / "tools/desktop_qual/lifecycle.c").read_text(encoding="utf-8"), encoding="utf-8")
        flags = ["-lws2_32", "-lgdi32", "-luser32"] if os.name == "nt" else ["-pthread", "-ldl", "-lm"]
        subprocess.run([args.cc, "-O2", "-std=c11", str(c), "-o", str(exe), *flags], check=True)
        env = dict(os.environ, LLIR_SDL3_PATH=str(args.sdl.resolve()), LLIR_SDL3_HIDDEN="0")
        result = subprocess.run([str(exe)], env=env, capture_output=True, text=True, timeout=60)
        report = {"exit": result.returncode, "output": result.stdout.strip(), "stderr": result.stderr.strip(),
                  "scope": "visible programmatic resize and synthetic SDL events; focus requests may be denied by OS"}
        args.report.parent.mkdir(parents=True, exist_ok=True)
        args.report.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
        print(args.report)
        if result.returncode:
            raise SystemExit(result.returncode)


if __name__ == "__main__":
    main()
