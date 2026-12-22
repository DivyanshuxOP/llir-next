"""Qualify an isolated packaged SDL3 dashboard on the current host."""
import argparse
import ctypes
import json
import os
from pathlib import Path
import re
import shutil
import statistics
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parent.parent


def peak_rss(proc):
    if os.name != "nt":
        return None
    from ctypes import wintypes

    class Counters(ctypes.Structure):
        _fields_ = [("cb", wintypes.DWORD), ("faults", wintypes.DWORD)] + [
            (name, ctypes.c_size_t) for name in (
                "peak_ws", "ws", "peak_paged", "paged", "peak_nonpaged",
                "nonpaged", "pagefile", "peak_pagefile")
        ]
    counters = Counters()
    counters.cb = ctypes.sizeof(counters)
    fn = ctypes.WinDLL("psapi", use_last_error=True).GetProcessMemoryInfo
    fn.argtypes = [wintypes.HANDLE, ctypes.POINTER(Counters), wintypes.DWORD]
    fn.restype = wintypes.BOOL
    return counters.peak_ws if fn(int(proc._handle), ctypes.byref(counters), counters.cb) else None


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--sdl", type=Path, required=True)
    p.add_argument("--llirc", type=Path, default=ROOT / "target/release" / ("llirc.exe" if os.name == "nt" else "llirc"))
    p.add_argument("--frames", type=int, default=180)
    p.add_argument("--report", type=Path, required=True)
    args = p.parse_args()
    if not 30 <= args.frames <= 1000:
        p.error("frames must be 30..1000")
    with tempfile.TemporaryDirectory(prefix="llir-desktop-") as tmp:
        root = Path(tmp)
        binary = root / ("dashboard.exe" if os.name == "nt" else "dashboard")
        subprocess.run([str(args.llirc.resolve()), str(ROOT / "examples/sdl3_dashboard.llir"),
                        "--cap=ffi,env", "-o", str(binary)], cwd=ROOT, check=True)
        archive, install = root / "desktop.zip", root / "installed"
        package = [sys.executable, str(ROOT / "scripts/package_app.py")]
        subprocess.run(package + ["build", "--kind", "desktop", "--binary", str(binary),
                                  "--sdl", str(args.sdl.resolve()), "--output", str(archive)], check=True)
        subprocess.run(package + ["verify", str(archive)], check=True)
        subprocess.run(package + ["install", str(archive), "--prefix", str(install)], check=True)
        env = dict(os.environ, LLIR_SDL3_HIDDEN="1", LLIR_SDL3_BENCH="1",
                   LLIR_SDL3_MAX_FRAMES=str(args.frames))
        env.pop("SDL_RENDER_DRIVER", None)
        env.pop("LLIR_SDL3_PATH", None)
        if os.name != "nt":
            env["LLIR_SDL3_PATH"] = str(install / "libSDL3.so.0")
        results = {}
        for mode in ("default", "software", "missing"):
            samples = []
            for _ in range(3 if mode != "missing" else 1):
                run_env = env.copy()
                if mode == "software":
                    run_env["SDL_RENDER_DRIVER"] = "software"
                if mode == "missing":
                    run_env["LLIR_SDL3_PATH"] = str(install / "absent-sdl3-library")
                proc = subprocess.Popen([str(install / binary.name)], cwd=install, env=run_env,
                                        stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
                try:
                    out, err = proc.communicate(timeout=90)
                except subprocess.TimeoutExpired:
                    proc.kill()
                    proc.communicate()
                    raise RuntimeError(f"{mode} timed out")
                renderer = re.search(r"\[SDL3_RENDERER:([^\]]+)\]", out)
                stats = re.search(r"\[SDL3_FRAME_STATS frames=(\d+) loop_ms=([\d.]+) avg_frame_ms=([\d.]+) fps=([\d.]+)\]", out)
                if mode == "missing":
                    if proc.returncode or "SDL3_UNAVAILABLE:" not in out:
                        raise RuntimeError(f"missing-library guidance failed: {out} {err}")
                    samples.append({"guidance": out.strip()})
                else:
                    if proc.returncode or not renderer or not stats or int(stats[1]) != args.frames:
                        raise RuntimeError(f"{mode} rendering failed: {out} {err}")
                    samples.append({"renderer": renderer[1], "frames": int(stats[1]),
                                    "avg_frame_ms": float(stats[3]), "fps": float(stats[4]),
                                    "peak_rss_bytes": peak_rss(proc)})
            if mode == "software" and any(s["renderer"] != "software" for s in samples):
                raise RuntimeError("SDL did not select the requested software renderer")
            results[mode] = samples
        subprocess.run(package + ["uninstall", "--prefix", str(install)], check=True)
        report = {"platform": sys.platform, "frames_per_run": args.frames,
                  "hidden_window": True, "sdl_sha256": __import__("hashlib").sha256(args.sdl.read_bytes()).hexdigest(),
                  "results": results, "median_frame_ms": {
                      mode: statistics.median(s["avg_frame_ms"] for s in results[mode])
                      for mode in ("default", "software")}}
        args.report.parent.mkdir(parents=True, exist_ok=True)
        args.report.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
        print(args.report)


if __name__ == "__main__":
    main()
