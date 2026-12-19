#!/usr/bin/env python3
"""M6.1 Reproducible Benchmark Suite: JSON parsing, Matrix multiplication, HTTP server, and Desktop frame times."""

import argparse
import concurrent.futures
import ctypes
import ctypes.wintypes
import http.client
import json
import math
import os
import platform
import re
import shutil
import socket
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SDL_FRAME_STATS_RE = re.compile(
    r"\[SDL3_FRAME_STATS frames=(\d+) loop_ms=([0-9]+(?:\.[0-9]+)?) "
    r"avg_frame_ms=([0-9]+(?:\.[0-9]+)?) fps=([0-9]+(?:\.[0-9]+)?)\]"
)
MATMUL_BACKEND_RE = re.compile(
    r"\[LLIR_MATMUL_BACKEND:(opencl-gpu|cpu-tiled) device=(.*?) reason=([^\]]+)\]"
)


def parse_sdl_frame_stats(output: str, expected_frames: int) -> dict[str, float | int]:
    matches = list(SDL_FRAME_STATS_RE.finditer(output))
    if not matches:
        raise ValueError("SDL3 frame stats missing from benchmark output")
    match = matches[-1]
    frames = int(match.group(1))
    if frames != expected_frames:
        raise ValueError(f"expected {expected_frames} frames, got {frames}")
    return {
        "frames": frames,
        "loop_ms": float(match.group(2)),
        "avg_frame_ms": float(match.group(3)),
        "fps": float(match.group(4)),
    }


def parse_matmul_backend(output: str) -> dict[str, str]:
    matches = list(MATMUL_BACKEND_RE.finditer(output))
    if not matches:
        raise ValueError("matrix backend marker missing from benchmark output")
    match = matches[-1]
    return {"backend": match.group(1), "device": match.group(2), "reason": match.group(3)}


def find_llirc() -> str:
    env_bin = os.environ.get("LLIRC_BIN") or os.environ.get("LLIRC")
    if env_bin and Path(env_bin).exists():
        return env_bin
    exe = "llirc.exe" if os.name == "nt" else "llirc"
    for profile in ("release", "debug"):
        cand = ROOT / "target" / profile / exe
        if cand.exists():
            return str(cand)
    found = shutil.which("llirc")
    if found:
        return found
    raise RuntimeError("llirc binary not found; build with cargo build --release or set LLIRC_BIN")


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


def linux_proc_rss_bytes(pid: int) -> int | None:
    if os.name == "nt":
        return None
    try:
        text = Path(f"/proc/{pid}/status").read_text(encoding="utf-8", errors="replace")
        for key in ("VmHWM:", "VmRSS:"):
            m = re.search(rf"^{key}\s+(\d+)\s+kB", text, re.MULTILINE)
            if m:
                return int(m.group(1)) * 1024
    except OSError:
        pass
    return None


def compile_llir(llirc: str, src: Path, out_path: Path, flags: list[str] | None = None) -> dict:
    cmd = [llirc, str(src), "--cap=all", "--timings=json", *(flags or []), "-o", str(out_path)]
    t0 = time.perf_counter()
    proc = subprocess.run(cmd, capture_output=True, text=True, check=True)
    wall_ms = (time.perf_counter() - t0) * 1000.0
    timings = None
    for line in proc.stderr.splitlines():
        if line.strip().startswith("{"):
            timings = json.loads(line)
            break
    return {
        "compile_wall_ms": round(wall_ms, 2),
        "binary_bytes": out_path.stat().st_size,
        "timings": timings,
    }


def run_process_measured(exe: Path, env: dict[str, str]) -> tuple[float, int | None, str]:
    t0 = time.perf_counter()
    proc = subprocess.Popen(
        [str(exe)],
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        env=env,
    )
    peak_rss = None
    if os.name == "nt":
        stdout, stderr = proc.communicate(timeout=60)
        wall_ms = (time.perf_counter() - t0) * 1000.0
        peak_rss = win_peak_rss_bytes(int(proc._handle))
    else:
        while proc.poll() is None:
            rss = linux_proc_rss_bytes(proc.pid)
            if rss is not None:
                peak_rss = max(peak_rss or 0, rss)
            time.sleep(0.01)
        stdout, stderr = proc.communicate(timeout=10)
        wall_ms = (time.perf_counter() - t0) * 1000.0
    if proc.returncode != 0:
        raise RuntimeError(f"{exe.name} failed ({proc.returncode}): stdout={stdout!r} stderr={stderr!r}")
    return wall_ms, peak_rss, stdout.strip()


def percentile(sorted_vals: list[float], pct: float) -> float:
    if not sorted_vals:
        return 0.0
    idx = min(len(sorted_vals) - 1, max(0, math.ceil((pct / 100.0) * (len(sorted_vals) - 1))))
    return sorted_vals[idx]


def summarize_samples(samples_ms: list[float], rss_samples: list[int]) -> dict:
    s = sorted(samples_ms)
    return {
        "runs": len(s),
        "min_ms": round(s[0], 2),
        "median_ms": round(statistics.median(s), 2),
        "p95_ms": round(percentile(s, 95), 2),
        "max_ms": round(s[-1], 2),
        "peak_rss_bytes": max(rss_samples) if rss_samples else None,
    }


def bench_cpu_binary(exe: Path, env_overrides: dict[str, str], runs: int, expected_prefix: str) -> dict:
    env = os.environ.copy()
    env.update(env_overrides)
    # 1 warmup
    _, _, out = run_process_measured(exe, env)
    if expected_prefix not in out:
        raise RuntimeError(f"Unexpected output from {exe.name}: {out!r}")
    samples_ms = []
    rss_samples = []
    outputs = []
    for _ in range(runs):
        ms, rss, out = run_process_measured(exe, env)
        if expected_prefix not in out:
            raise RuntimeError(f"Unexpected output from {exe.name}: {out!r}")
        samples_ms.append(ms)
        outputs.append(out)
        if rss is not None:
            rss_samples.append(rss)
    res = summarize_samples(samples_ms, rss_samples)
    res["sample_output"] = outputs[-1]
    res["sample_outputs"] = outputs
    return res


def free_port() -> int:
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def wait_http_ready(port: int, timeout_s: float = 5.0) -> None:
    deadline = time.perf_counter() + timeout_s
    while time.perf_counter() < deadline:
        try:
            conn = http.client.HTTPConnection("127.0.0.1", port, timeout=1.0)
            conn.request("GET", "/health")
            resp = conn.getresponse()
            resp.read()
            conn.close()
            if resp.status == 200:
                return
        except Exception:
            time.sleep(0.05)
    raise RuntimeError(f"HTTP server on port {port} did not become ready in {timeout_s}s")


def bench_http(exe: Path, total_requests: int, concurrency: int) -> dict:
    port = free_port()
    env = os.environ.copy()
    env["PORT"] = str(port)
    proc = subprocess.Popen(
        [str(exe)],
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        env=env,
    )
    try:
        wait_http_ready(port)

        def worker(count: int) -> list[float]:
            latencies = []
            conn = http.client.HTTPConnection("127.0.0.1", port, timeout=5.0)
            for _ in range(count):
                t0 = time.perf_counter()
                conn.request("GET", "/health")
                resp = conn.getresponse()
                body = resp.read()
                dt_ms = (time.perf_counter() - t0) * 1000.0
                if resp.status != 200 or b"ok" not in body:
                    raise RuntimeError(f"Unexpected HTTP response: {resp.status} {body!r}")
                latencies.append(dt_ms)
            conn.close()
            return latencies

        per_worker = [total_requests // concurrency] * concurrency
        for i in range(total_requests % concurrency):
            per_worker[i] += 1

        t0 = time.perf_counter()
        all_latencies: list[float] = []
        with concurrent.futures.ThreadPoolExecutor(max_workers=concurrency) as pool:
            futs = [pool.submit(worker, n) for n in per_worker if n > 0]
            for fut in concurrent.futures.as_completed(futs):
                all_latencies.extend(fut.result())
        total_s = time.perf_counter() - t0

        peak_rss = (
            win_peak_rss_bytes(int(proc._handle))
            if os.name == "nt"
            else linux_proc_rss_bytes(proc.pid)
        )
        all_latencies.sort()
        return {
            "requests": len(all_latencies),
            "concurrency": concurrency,
            "total_ms": round(total_s * 1000.0, 2),
            "throughput_rps": round(len(all_latencies) / total_s, 1) if total_s > 0 else 0.0,
            "p50_ms": round(statistics.median(all_latencies), 3),
            "p95_ms": round(percentile(all_latencies, 95), 3),
            "p99_ms": round(percentile(all_latencies, 99), 3),
            "peak_rss_bytes": peak_rss,
        }
    finally:
        proc.terminate()
        try:
            proc.wait(timeout=3)
        except subprocess.TimeoutExpired:
            proc.kill()
            proc.wait(timeout=3)


def find_sdl3_path() -> str | None:
    env_sdl = os.environ.get("LLIR_SDL3_PATH")
    if env_sdl and Path(env_sdl).exists():
        return env_sdl
    if os.name == "nt":
        for cand in (
            Path("C:/msys64/ucrt64/bin/SDL3.dll"),
            Path("C:/msys64/mingw64/bin/SDL3.dll"),
            Path("C:/Program Files (x86)/Steam/SDL3.dll"),
        ):
            if cand.exists():
                return str(cand)
        found = shutil.which("SDL3.dll")
        if found:
            return found
    else:
        for cand in (
            "/usr/lib/x86_64-linux-gnu/libSDL3.so.0",
            "/usr/lib/x86_64-linux-gnu/libSDL3.so",
            "/usr/local/lib/libSDL3.so.0",
            "/usr/local/lib/libSDL3.so",
        ):
            if Path(cand).exists():
                return cand
    return None


def bench_desktop(exe: Path, frames: int, runs: int) -> dict:
    sdl3 = find_sdl3_path()
    if not sdl3:
        return {"skipped": "SDL3 runtime library not found"}
    env = os.environ.copy()
    env["LLIR_SDL3_PATH"] = sdl3
    env["LLIR_SDL3_HIDDEN"] = "1"
    env["LLIR_SDL3_MAX_FRAMES"] = str(frames)
    env["LLIR_SDL3_BENCH"] = "1"
    if os.name != "nt" and not env.get("SDL_VIDEODRIVER") and not env.get("DISPLAY") and not env.get("WAYLAND_DISPLAY"):
        env["SDL_VIDEODRIVER"] = "dummy"
    try:
        res = bench_cpu_binary(exe, env, runs=runs, expected_prefix=f"M5_DESKTOP_OK frames={frames}")
    except RuntimeError as exc:
        return {"skipped": f"SDL3 headless run unavailable: {exc}"}
    frame_samples = [parse_sdl_frame_stats(output, frames) for output in res["sample_outputs"]]
    renderers = [re.search(r"\[SDL3_RENDERER:([^\]]+)\]", output) for output in res["sample_outputs"]]
    drivers = [re.search(r"\[SDL3_VIDEO_DRIVER:([^\]]+)\]", output) for output in res["sample_outputs"]]
    if any(match is None for match in renderers) or any(match is None for match in drivers):
        raise ValueError("SDL3 driver and renderer identity missing from benchmark output")
    res["frame_stats"] = frame_samples
    res["frames"] = frames
    res["median_avg_frame_ms"] = round(statistics.median(s["avg_frame_ms"] for s in frame_samples), 3)
    res["effective_fps"] = round(statistics.median(s["fps"] for s in frame_samples), 1)
    res["renderer"] = renderers[-1].group(1)
    res["video_driver"] = drivers[-1].group(1)
    return res


def format_markdown(report: dict) -> str:
    lines = [
        "# M6.1 Baseline Benchmark Report",
        "",
        f"- **Platform:** `{report['platform']}` ({report['machine']})",
        f"- **Smoke mode:** `{report['smoke']}`",
        "",
        "| Workload | Compile (ms) | Binary (B) | Median (ms) | Peak RSS (MiB) | Key Metric |",
        "|---|---:|---:|---:|---:|---|",
    ]
    for name, data in report["workloads"].items():
        comp = data["build"]["compile_wall_ms"]
        size = data["build"]["binary_bytes"]
        run = data["run"]
        if "skipped" in run:
            lines.append(f"| `{name}` | {comp} | {size} | - | - | skipped: {run['skipped']} |")
            continue
        rss_mib = (
            f"{run['peak_rss_bytes'] / (1024 * 1024):.2f}"
            if run.get("peak_rss_bytes") is not None
            else "-"
        )
        if name == "http_api":
            med = f"{run['p50_ms']} (p50)"
            metric = f"{run['throughput_rps']} req/s (p95={run['p95_ms']}ms)"
        elif name == "desktop_m5":
            med = str(run["median_ms"])
            metric = (
                f"{run['median_avg_frame_ms']} ms/frame ({run['effective_fps']} fps), "
                f"{run['renderer']} / {run['video_driver']}"
            )
        elif name in ("matrix_mul_simd", "matrix_mul_opencl_candidate"):
            med = str(run["median_ms"])
            info = run["backend_info"]
            metric = (
                f"n={run['dimension']} {run['operations']} ops; "
                f"{info['backend']} (device={info['device']}, reason={info['reason']})"
            )
        else:
            med = str(run["median_ms"])
            metric = f"min={run['min_ms']}ms p95={run['p95_ms']}ms"
        lines.append(f"| `{name}` | {comp} | {size} | {med} | {rss_mib} | {metric} |")
    return "\n".join(lines) + "\n"


def main() -> int:
    parser = argparse.ArgumentParser(description="Run M6.1 reproducible benchmark suite.")
    parser.add_argument("--smoke", action="store_true", help="Run fast smoke sizes for CI verification.")
    parser.add_argument("--runs", type=int, default=None, help="Iterations per workload.")
    parser.add_argument("--json-out", type=Path, default=None, help="Optional JSON output path.")
    parser.add_argument("--md-out", type=Path, default=None, help="Optional Markdown output path.")
    args = parser.parse_args()

    runs = args.runs if args.runs is not None else (2 if args.smoke else 5)
    json_iters = "100" if args.smoke else "2000"
    json_encode_iters = os.environ.get("M6_JSON_ENCODE_ITERS", "5000" if args.smoke else "200000")
    mat_n = "24" if args.smoke else "96"
    mat_simd_n = "24" if args.smoke else os.environ.get("M6_GPU_MAT_N", "1024")
    gpu_min_ops = os.environ.get("LLIR_GPU_MATMUL_MIN_OPS", "1073741824")
    http_reqs = 200 if args.smoke else 2000
    http_conc = 4 if args.smoke else 8
    desk_frames = 30 if args.smoke else 120

    llirc = find_llirc()
    ext = ".exe" if os.name == "nt" else ""

    with tempfile.TemporaryDirectory(prefix="llir_m6_bench_") as tmp:
        tmp_dir = Path(tmp)

        json_bin = tmp_dir / f"json_parse{ext}"
        json_build = compile_llir(llirc, ROOT / "benchmarks" / "m6" / "json_parse.llir", json_bin)
        json_run = bench_cpu_binary(
            json_bin, {"M6_JSON_ITERS": json_iters}, runs=runs, expected_prefix=f"JSON_OK iters={json_iters}"
        )

        json_encode_bin = tmp_dir / f"json_encode{ext}"
        json_encode_build = compile_llir(
            llirc, ROOT / "benchmarks" / "m6" / "json_encode.llir", json_encode_bin
        )
        json_encode_run = bench_cpu_binary(
            json_encode_bin,
            {"M6_JSON_ENCODE_ITERS": json_encode_iters},
            runs=runs,
            expected_prefix=f"JSON_ENC_OK iters={json_encode_iters}",
        )

        mat_bin = tmp_dir / f"matrix_mul{ext}"
        mat_build = compile_llir(llirc, ROOT / "benchmarks" / "m6" / "matrix_mul.llir", mat_bin)
        mat_run = bench_cpu_binary(
            mat_bin, {"M6_MAT_N": mat_n}, runs=runs, expected_prefix=f"MATRIX_OK n={mat_n}"
        )

        mat_simd_bin = tmp_dir / f"matrix_mul_simd{ext}"
        mat_simd_build = compile_llir(llirc, ROOT / "benchmarks" / "m6" / "matrix_mul_simd.llir", mat_simd_bin)
        mat_simd_cpu_run = bench_cpu_binary(
            mat_simd_bin,
            {
                "M6_MAT_N": mat_simd_n,
                "LLIR_GPU_MATMUL": "cpu",
                "LLIR_GPU_MATMUL_MIN_OPS": gpu_min_ops,
                "LLIR_GPU_BENCH": "1",
            },
            runs=runs,
            expected_prefix=f"MATRIX_SIMD_OK n={mat_simd_n}",
        )
        mat_simd_cpu_run["backend_info"] = parse_matmul_backend(mat_simd_cpu_run["sample_output"])
        mat_simd_cpu_run["dimension"] = int(mat_simd_n)
        mat_simd_cpu_run["operations"] = int(mat_simd_n) ** 3
        mat_simd_run = bench_cpu_binary(
            mat_simd_bin,
            {
                "M6_MAT_N": mat_simd_n,
                "LLIR_GPU_MATMUL_MIN_OPS": gpu_min_ops,
                "LLIR_GPU_BENCH": "1",
            },
            runs=runs,
            expected_prefix=f"MATRIX_SIMD_OK n={mat_simd_n}",
        )
        mat_simd_run["backend_info"] = parse_matmul_backend(mat_simd_run["sample_output"])
        mat_simd_run["dimension"] = int(mat_simd_n)
        mat_simd_run["operations"] = int(mat_simd_n) ** 3
        mat_simd_run["opencl_offload_threshold_ops"] = int(gpu_min_ops)

        http_bin = tmp_dir / f"http_api{ext}"
        http_build = compile_llir(llirc, ROOT / "benchmarks" / "cli_http" / "http_api.llir", http_bin)
        http_run = bench_http(http_bin, total_requests=http_reqs, concurrency=http_conc)

        desk_bin = tmp_dir / f"m5_desktop{ext}"
        desk_build = compile_llir(llirc, ROOT / "examples" / "m5_desktop.llir", desk_bin)
        desk_run = bench_desktop(desk_bin, frames=desk_frames, runs=runs)

    report = {
        "schema_version": 1,
        "milestone": "M6.1",
        "platform": sys.platform,
        "machine": platform.machine(),
        "smoke": args.smoke,
        "llirc": llirc,
        "workloads": {
            "json_parse": {"build": json_build, "run": json_run},
            "json_encode": {"build": json_encode_build, "run": json_encode_run},
            "matrix_mul": {"build": mat_build, "run": mat_run},
            "matrix_mul_simd": {"build": mat_simd_build, "run": mat_simd_cpu_run},
            "matrix_mul_opencl_candidate": {"build": mat_simd_build, "run": mat_simd_run},
            "http_api": {"build": http_build, "run": http_run},
            "desktop_m5": {"build": desk_build, "run": desk_run},
        },
    }

    if args.json_out:
        args.json_out.parent.mkdir(parents=True, exist_ok=True)
        args.json_out.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    if args.md_out:
        args.md_out.parent.mkdir(parents=True, exist_ok=True)
        args.md_out.write_text(format_markdown(report), encoding="utf-8")

    print(format_markdown(report))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
