#!/usr/bin/env python3
"""Measure M4 desktop prototype gate candidates (Candidate A native vs Candidate B SDL3)."""

import ctypes
import ctypes.wintypes
import json
import os
import re
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
LLIRC = os.environ.get("LLIRC_BIN", str(ROOT / "target" / "release" / ("llirc.exe" if os.name == "nt" else "llirc")))
if not Path(LLIRC).exists():
    LLIRC = "llirc"

CAND_A = ROOT / "benchmarks" / "desktop_m4" / "candidate_a_native.llir"
CAND_B = ROOT / "benchmarks" / "desktop_m4" / "candidate_b_sdl3.llir"


def build_and_measure(src: Path, flags: list[str], out_path: Path) -> dict:
    t0 = time.perf_counter()
    proc = subprocess.run(
        [LLIRC, str(src), *flags, "--timings=json", "-o", str(out_path)],
        capture_output=True,
        text=True,
        check=True,
    )
    wall_ms = (time.perf_counter() - t0) * 1000.0
    timings = None
    for line in proc.stderr.splitlines():
        if line.strip().startswith("{"):
            timings = json.loads(line)
            break
    return {
        "binary_bytes": out_path.stat().st_size,
        "compile_wall_ms": round(wall_ms, 2),
        "timings": timings,
    }


def win_peak_rss_bytes(handle_int: int) -> int | None:
    if os.name != "nt":
        return None

    class PROCESS_MEMORY_COUNTERS(ctypes.Structure):
        _fields_ = [
            ("cb", ctypes.wintypes.DWORD),
            ("PageFaultCount", ctypes.wintypes.DWORD),
            ("PeakWorkingSetSize", ctypes.c_size_t),
            ("WorkingSetSize", ctypes.c_size_t),
            ("QuotaPeakPagedPoolUsage", ctypes.c_size_t),
            ("QuotaPagedPoolUsage", ctypes.c_size_t),
            ("QuotaPeakNonPagedPoolUsage", ctypes.c_size_t),
            ("QuotaNonPagedPoolUsage", ctypes.c_size_t),
            ("PagefileUsage", ctypes.c_size_t),
            ("PeakPagefileUsage", ctypes.c_size_t),
        ]

    pmc = PROCESS_MEMORY_COUNTERS()
    pmc.cb = ctypes.sizeof(PROCESS_MEMORY_COUNTERS)
    psapi = ctypes.WinDLL("psapi")
    if psapi.GetProcessMemoryInfo(ctypes.wintypes.HANDLE(handle_int), ctypes.byref(pmc), pmc.cb):
        return int(pmc.PeakWorkingSetSize)
    return None


def run_with_rss(exe: Path, env: dict[str, str]) -> dict:
    t0 = time.perf_counter()
    if os.name == "nt":
        proc = subprocess.Popen(
            [str(exe)],
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            env=env,
        )
        stdout, stderr = proc.communicate()
        wall_ms = (time.perf_counter() - t0) * 1000.0
        peak_rss = win_peak_rss_bytes(int(proc._handle))
    else:
        import resource

        proc = subprocess.run([str(exe)], capture_output=True, text=True, env=env)
        wall_ms = (time.perf_counter() - t0) * 1000.0
        stdout, stderr = proc.stdout, proc.stderr
        peak_rss = resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss * 1024

    renderer = None
    frame_stats = None
    for line in stdout.splitlines():
        m_ren = re.match(r"\[SDL3_RENDERER:(.+)\]", line.strip())
        if m_ren:
            renderer = m_ren.group(1)
        m_fs = re.match(
            r"\[SDL3_FRAME_STATS frames=(\d+) loop_ms=([0-9.]+) avg_frame_ms=([0-9.]+) fps=([0-9.]+)\]",
            line.strip(),
        )
        if m_fs:
            frame_stats = {
                "frames": int(m_fs.group(1)),
                "loop_ms": float(m_fs.group(2)),
                "avg_frame_ms": float(m_fs.group(3)),
                "fps": float(m_fs.group(4)),
            }

    return {
        "probe_wall_ms": round(wall_ms, 2),
        "probe_exit": proc.returncode,
        "peak_rss_bytes": peak_rss,
        "renderer": renderer,
        "frame_stats": frame_stats,
        "probe_stdout": stdout.strip(),
        "probe_stderr": stderr.strip(),
    }


def main() -> int:
    with tempfile.TemporaryDirectory() as td:
        ext = ".exe" if os.name == "nt" else ""
        out_a = Path(td) / f"candidate_a{ext}"
        out_b = Path(td) / f"candidate_b{ext}"

        res_a = build_and_measure(CAND_A, ["--gui"], out_a)
        res_b = build_and_measure(CAND_B, ["--cap=ffi"], out_b)

        env = os.environ.copy()
        env["LLIR_SDL3_BENCH"] = "1"
        run_b = run_with_rss(out_b, env)

        sdl_path = env.get("LLIR_SDL3_PATH")
        sdl_dll_bytes = Path(sdl_path).stat().st_size if sdl_path and Path(sdl_path).exists() else None

        report = {
            "platform": sys.platform,
            "candidate_a_native": res_a,
            "candidate_b_sdl3": {
                **res_b,
                "sdl3_shared_lib_bytes": sdl_dll_bytes,
                **run_b,
            },
        }
        print(json.dumps(report, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
