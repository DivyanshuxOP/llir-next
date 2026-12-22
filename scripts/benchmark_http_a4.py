#!/usr/bin/env python3
"""Phase A4 HTTP/network threshold sweep against benchmarks/cli_http/http_api.llir."""

import concurrent.futures
import ctypes
import http.client
import os
import shutil
import socket
import statistics
import subprocess
import tempfile
import time
from pathlib import Path

from benchmark_m6 import win_peak_rss_bytes
from benchmark_m6_rust import find_llirc

ROOT = Path(__file__).resolve().parent.parent
SRC = ROOT / "benchmarks" / "cli_http" / "http_api.llir"
RUST_SRC = ROOT / "benchmarks" / "cli_http" / "http_api.rs"


def free_port() -> int:
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def wait_ready(port: int) -> None:
    deadline = time.perf_counter() + 5.0
    while time.perf_counter() < deadline:
        try:
            c = http.client.HTTPConnection("127.0.0.1", port, timeout=1.0)
            c.request("GET", "/health")
            r = c.getresponse()
            r.read()
            c.close()
            if r.status == 200:
                return
        except Exception:
            time.sleep(0.03)
    raise RuntimeError("server did not start")


def pct(vals: list[float], p: float) -> float:
    if not vals:
        return 0.0
    s = sorted(vals)
    idx = min(len(s) - 1, max(0, int(round((p / 100.0) * (len(s) - 1)))))
    return s[idx]


def run_trial(bin_path: Path, label: str, extra_env: dict[str, str], total_reqs: int = 800, conns: int = 8) -> None:
    port = free_port()
    env = os.environ.copy()
    for k in ("LLIR_SERVE_WORKERS", "LLIR_QUEUE_CAP", "LLIR_MAX_CONNS", "LLIR_KEEPALIVE_TIMEOUT_MS", "LLIR_EV_FAST_PATH"):
        env.pop(k, None)
    env["PORT"] = str(port)
    env.update(extra_env)

    proc = subprocess.Popen([str(bin_path)], env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    try:
        wait_ready(port)
        per_worker = total_reqs // conns

        def worker() -> tuple[list[float], int]:
            lats = []
            errs = 0
            conn = http.client.HTTPConnection("127.0.0.1", port, timeout=5.0)
            for i in range(per_worker):
                path = "/health" if i % 2 == 0 else "/echo"
                t0 = time.perf_counter()
                try:
                    conn.request("GET", path)
                    r = conn.getresponse()
                    r.read()
                    if r.status != 200:
                        errs += 1
                    lats.append((time.perf_counter() - t0) * 1000.0)
                except Exception:
                    errs += 1
                    conn.close()
                    conn = http.client.HTTPConnection("127.0.0.1", port, timeout=5.0)
            conn.close()
            return lats, errs

        t_start = time.perf_counter()
        all_lats = []
        total_errs = 0
        with concurrent.futures.ThreadPoolExecutor(max_workers=conns) as ex:
            for lats, errs in ex.map(lambda _: worker(), range(conns)):
                all_lats.extend(lats)
                total_errs += errs
        elapsed_s = time.perf_counter() - t_start

        peak_mib = None
        mcycles = None
        if os.name == "nt":
            h = int(proc._handle)
            pb = win_peak_rss_bytes(h)
            peak_mib = pb / (1024 * 1024) if pb is not None else None
            cyc = ctypes.c_uint64()
            if ctypes.windll.kernel32.QueryProcessCycleTime(ctypes.c_void_p(h), ctypes.byref(cyc)):
                mcycles = cyc.value / 1_000_000.0

        rps = len(all_lats) / max(elapsed_s, 1e-6)
        pm_str = f"{peak_mib:.2f}" if peak_mib is not None else "—"
        mc_str = f"{mcycles:.2f}" if mcycles is not None else "—"
        print(
            f"| {label} | {rps:.0f} | {pct(all_lats, 50):.2f} | {pct(all_lats, 95):.2f} | "
            f"{pct(all_lats, 99):.2f} | {mc_str} | {pm_str} | {total_errs} |"
        )
    finally:
        proc.terminate()
        try:
            proc.wait(timeout=3)
        except subprocess.TimeoutExpired:
            proc.kill()
            proc.wait()


def main() -> None:
    llirc = find_llirc()
    if not llirc:
        raise RuntimeError("llirc not found")
    rustc = shutil.which("rustc")
    with tempfile.TemporaryDirectory(prefix="llir-a4-") as td:
        exe = Path(td) / ("http_api.exe" if os.name == "nt" else "http_api")
        subprocess.run([llirc, str(SRC), "--cap=net,env", "-o", str(exe)], check=True, stdout=subprocess.PIPE, text=True)

        print("| Config | req/s | p50 ms | p95 ms | p99 ms | Mcycles | Peak MiB | Errors |")
        print("|---|---:|---:|---:|---:|---:|---:|---:|")
        if rustc:
            rexe = Path(td) / ("http_api_rust.exe" if os.name == "nt" else "http_api_rust")
            subprocess.run([rustc, "-O", "-C", "strip=symbols", str(RUST_SRC), "-o", str(rexe)], check=True)
            run_trial(rexe, "rust (-O)", {})
        trials = [
            ("default", {}),
            ("workers=1", {"LLIR_SERVE_WORKERS": "1"}),
            ("workers=2", {"LLIR_SERVE_WORKERS": "2"}),
            ("workers=4", {"LLIR_SERVE_WORKERS": "4"}),
            ("max_conns=32", {"LLIR_MAX_CONNS": "32"}),
            ("keepalive=2000ms", {"LLIR_KEEPALIVE_TIMEOUT_MS": "2000"}),
            ("fast_path=0", {"LLIR_EV_FAST_PATH": "0"}),
            ("fast_path=1", {"LLIR_EV_FAST_PATH": "1"}),
        ]
        for label, env_map in trials:
            run_trial(exe, label, env_map)


if __name__ == "__main__":
    main()
