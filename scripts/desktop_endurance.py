"""Run packaged SDL dashboard endurance and frame pacing checks on Windows/Linux.

Windows requires psutil. Linux reads process counters from /proc.
"""
import argparse
import json
import os
from pathlib import Path
import re
import statistics
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parent.parent


def sample_process(pid):
    if os.name == "nt":
        import psutil
        try:
            proc = psutil.Process(pid)
            cpu = proc.cpu_times()
            return proc.memory_info().rss, proc.num_handles(), cpu.user + cpu.system
        except psutil.NoSuchProcess:
            return None
    base = Path("/proc") / str(pid)
    try:
        stat = (base / "stat").read_text().rsplit(")", 1)[1].split()
        return (int(stat[21]) * os.sysconf("SC_PAGE_SIZE"), len(list((base / "fd").iterdir())),
                (int(stat[11]) + int(stat[12])) / os.sysconf("SC_CLK_TCK"))
    except FileNotFoundError:
        return None


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--sdl", type=Path, required=True)
    parser.add_argument("--llirc", type=Path, default=ROOT / "target/release" / ("llirc.exe" if os.name == "nt" else "llirc"))
    parser.add_argument("--seconds", type=int, default=1800)
    parser.add_argument("--report", type=Path, required=True)
    parser.add_argument("--visible-seconds", type=int, default=10)
    args = parser.parse_args()
    if not 5 <= args.seconds <= 7200 or not 0 <= args.visible_seconds <= 60:
        parser.error("seconds must be 5..7200 and visible-seconds 0..60")
    with tempfile.TemporaryDirectory(prefix="llir-desktop-endurance-") as tmp:
        root = Path(tmp)
        exe = root / ("dashboard.exe" if os.name == "nt" else "dashboard")
        subprocess.run([str(args.llirc.resolve()), str(ROOT / "examples/sdl3_dashboard.llir"),
                        "--cap=ffi,env", "-o", str(exe)], cwd=ROOT, check=True)
        archive, install = root / "desktop.zip", root / "installed"
        package = [sys.executable, str(ROOT / "scripts/package_app.py")]
        subprocess.run(package + ["build", "--kind", "desktop", "--binary", str(exe),
                                  "--sdl", str(args.sdl.resolve()), "--output", str(archive)], check=True)
        subprocess.run(package + ["verify", str(archive)], check=True)
        subprocess.run(package + ["install", str(archive), "--prefix", str(install)], check=True)
        env = dict(os.environ, LLIR_SDL3_BENCH="1", LLIR_SDL3_FRAME_PROFILE="1",
                   LLIR_SDL3_MAX_FRAMES="0")
        env.pop("LLIR_SDL3_PATH", None)
        env.pop("SDL_RENDER_DRIVER", None)
        if os.name != "nt":
            env["LLIR_SDL3_PATH"] = str(install / "libSDL3.so.0")

        def run(seconds, visible):
            run_env = dict(env, LLIR_SDL3_DURATION_SECONDS=str(seconds),
                           LLIR_SDL3_HIDDEN="0" if visible else "1")
            proc = subprocess.Popen([str(install / exe.name)], cwd=install, env=run_env,
                                    stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
            samples = []
            started = time.monotonic()
            try:
                while proc.poll() is None:
                    sample = sample_process(proc.pid)
                    if sample is None:
                        break
                    samples.append((time.monotonic() - started, *sample))
                    if time.monotonic() - started > seconds + 60:
                        raise RuntimeError("dashboard exceeded duration")
                    time.sleep(1)
                out, err = proc.communicate(timeout=10)
            finally:
                if proc.poll() is None:
                    proc.kill()
                    proc.communicate()
            profile = re.search(r"\[SDL3_FRAME_PROFILE samples=(\d+) p95_upper_ms=([-\d.]+) p99_upper_ms=([-\d.]+)\]", out)
            renderer = re.search(r"\[SDL3_RENDERER:([^\]]+)\]", out)
            if (proc.returncode or not profile or not renderer or not samples
                    or int(profile[1]) == 0 or float(profile[2]) < 0 or float(profile[3]) < 0):
                raise RuntimeError(f"dashboard failed: {out} {err}")
            stable = [s for s in samples if s[0] >= min(30, seconds / 3)] or samples
            first = [s for s in stable if s[0] <= stable[0][0] + 30] or stable
            last = [s for s in stable if s[0] >= stable[-1][0] - 30] or stable
            buckets = {}
            for elapsed, rss, handles, _ in samples:
                buckets.setdefault(int(elapsed // 60), []).append((rss, handles))
            trend = [{"minute": minute, "rss_median_bytes": statistics.median(s[0] for s in values),
                      "handles_median": statistics.median(s[1] for s in values)}
                     for minute, values in sorted(buckets.items())]
            return {"visible": visible, "renderer": renderer[1], "elapsed_seconds": time.monotonic() - started,
                    "frame_samples": int(profile[1]), "p95_upper_ms": float(profile[2]),
                    "p99_upper_ms": float(profile[3]), "rss_peak_bytes": max(s[1] for s in samples),
                    "rss_median_change_bytes": statistics.median(s[1] for s in last) - statistics.median(s[1] for s in first),
                    "handles_median_change": statistics.median(s[2] for s in last) - statistics.median(s[2] for s in first),
                    "cpu_seconds_sampled": samples[-1][3] - samples[0][3],
                    "minute_medians": trend}

        results = {}
        if args.visible_seconds:
            results["visible_smoke"] = run(args.visible_seconds, True)
        results["endurance"] = run(args.seconds, False)
        subprocess.run(package + ["uninstall", "--prefix", str(install)], check=True)
        args.report.parent.mkdir(parents=True, exist_ok=True)
        args.report.write_text(json.dumps(results, indent=2) + "\n", encoding="utf-8")
        print(args.report, flush=True)


if __name__ == "__main__":
    main()
