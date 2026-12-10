#!/usr/bin/env python3
import concurrent.futures
import http.client
import json
import os
import platform
import shutil
import socket
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
FIXTURES = ROOT / "benchmarks" / "cli_http"


def find_llirc() -> str | None:
    env_bin = os.environ.get("LLIRC")
    if env_bin and Path(env_bin).exists():
        return env_bin
    exe = "llirc.exe" if os.name == "nt" else "llirc"
    rel = ROOT / "target" / "release" / exe
    if rel.exists():
        return str(rel)
    return shutil.which("llirc")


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
    raise RuntimeError(f"Server on port {port} did not become ready in {timeout_s}s")


def bench_cli(name: str, cmd: list[str], src_path: Path, bin_path: Path | None, runs: int = 10) -> dict:
    for _ in range(2):
        subprocess.run(cmd, check=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    samples_ms = []
    out_val = ""
    for _ in range(runs):
        t0 = time.perf_counter()
        res = subprocess.run(cmd, check=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        samples_ms.append((time.perf_counter() - t0) * 1000.0)
        out_val = res.stdout.decode().strip()
    return {
        "lang": name,
        "output": out_val,
        "source_bytes": src_path.stat().st_size,
        "binary_bytes": bin_path.stat().st_size if bin_path and bin_path.exists() else None,
        "median_ms": round(statistics.median(samples_ms), 2),
        "min_ms": round(min(samples_ms), 2),
        "max_ms": round(max(samples_ms), 2),
    }


def bench_http(name: str, cmd: list[str], src_path: Path, bin_path: Path | None, requests: int = 2000) -> dict:
    port = free_port()
    env = os.environ.copy()
    env["PORT"] = str(port)
    proc = subprocess.Popen(cmd, env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        wait_http_ready(port)
        conn = http.client.HTTPConnection("127.0.0.1", port, timeout=5.0)
        for _ in range(200):
            conn.request("GET", "/health")
            conn.getresponse().read()
        lat_us = []
        t_start = time.perf_counter()
        for i in range(requests):
            path = "/health" if (i & 1) == 0 else "/echo"
            t0 = time.perf_counter()
            conn.request("GET", path)
            resp = conn.getresponse()
            resp.read()
            if resp.status != 200:
                raise RuntimeError(f"{name} returned status {resp.status}")
            lat_us.append((time.perf_counter() - t0) * 1_000_000.0)
        elapsed_s = time.perf_counter() - t_start
        conn.close()
        lat_sorted = sorted(lat_us)
        p50 = lat_sorted[len(lat_sorted) // 2]
        p95 = lat_sorted[int(len(lat_sorted) * 0.95)]
        return {
            "lang": name,
            "source_bytes": src_path.stat().st_size,
            "binary_bytes": bin_path.stat().st_size if bin_path and bin_path.exists() else None,
            "requests": requests,
            "rps": round(requests / elapsed_s, 1),
            "p50_us": round(p50, 1),
            "p95_us": round(p95, 1),
        }
    finally:
        proc.terminate()
        try:
            proc.wait(timeout=3)
        except subprocess.TimeoutExpired:
            proc.kill()


def bench_http_concurrent(
    name: str,
    cmd: list[str],
    threads: int = 16,
    reqs_per_thread: int = 500,
) -> dict:
    port = free_port()
    env = os.environ.copy()
    env["PORT"] = str(port)
    proc = subprocess.Popen(cmd, env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        wait_http_ready(port)

        def worker() -> list[float]:
            conn = http.client.HTTPConnection("127.0.0.1", port, timeout=5.0)
            for _ in range(25):
                conn.request("GET", "/health")
                conn.getresponse().read()
            lats = []
            for i in range(reqs_per_thread):
                path = "/health" if (i & 1) == 0 else "/echo"
                t0 = time.perf_counter()
                conn.request("GET", path)
                resp = conn.getresponse()
                resp.read()
                if resp.status != 200:
                    raise RuntimeError(f"{name} returned status {resp.status}")
                lats.append((time.perf_counter() - t0) * 1_000_000.0)
            conn.close()
            return lats

        t_start = time.perf_counter()
        all_lats: list[float] = []
        with concurrent.futures.ThreadPoolExecutor(max_workers=threads) as pool:
            for res in pool.map(lambda _: worker(), range(threads)):
                all_lats.extend(res)
        elapsed_s = time.perf_counter() - t_start
        all_lats.sort()
        total = threads * reqs_per_thread
        return {
            "lang": name,
            "threads": threads,
            "requests": total,
            "rps": round(total / elapsed_s, 1),
            "p50_us": round(all_lats[len(all_lats) // 2], 1),
            "p95_us": round(all_lats[int(len(all_lats) * 0.95)], 1),
        }
    finally:
        proc.terminate()
        try:
            proc.wait(timeout=3)
        except subprocess.TimeoutExpired:
            proc.kill()


def main() -> int:
    llirc = find_llirc()
    rustc = shutil.which("rustc")
    node = shutil.which("node")
    py = sys.executable

    results = {
        "platform": platform.platform(),
        "cli": [],
        "http": [],
        "http_concurrent": [],
    }

    with tempfile.TemporaryDirectory(prefix="llir_bench_") as tmp:
        tmp_dir = Path(tmp)
        ext = ".exe" if os.name == "nt" else ""

        # Compile binaries
        llir_cli_bin = tmp_dir / f"cli_sum_llir{ext}"
        llir_http_bin = tmp_dir / f"http_api_llir{ext}"
        rust_cli_bin = tmp_dir / f"cli_sum_rs{ext}"
        rust_http_bin = tmp_dir / f"http_api_rs{ext}"

        if llirc:
            subprocess.run([llirc, str(FIXTURES / "cli_sum.llir"), "-o", str(llir_cli_bin)], check=True)
            subprocess.run([llirc, str(FIXTURES / "http_api.llir"), "-o", str(llir_http_bin)], check=True)
            results["cli"].append(bench_cli("llir", [str(llir_cli_bin)], FIXTURES / "cli_sum.llir", llir_cli_bin))
            results["http"].append(bench_http("llir", [str(llir_http_bin)], FIXTURES / "http_api.llir", llir_http_bin))
            results["http_concurrent"].append(bench_http_concurrent("llir", [str(llir_http_bin)]))

        if rustc:
            subprocess.run([rustc, "-O", str(FIXTURES / "cli_sum.rs"), "-o", str(rust_cli_bin)], check=True)
            subprocess.run([rustc, "-O", str(FIXTURES / "http_api.rs"), "-o", str(rust_http_bin)], check=True)
            results["cli"].append(bench_cli("rust", [str(rust_cli_bin)], FIXTURES / "cli_sum.rs", rust_cli_bin))
            results["http"].append(bench_http("rust", [str(rust_http_bin)], FIXTURES / "http_api.rs", rust_http_bin))
            results["http_concurrent"].append(bench_http_concurrent("rust", [str(rust_http_bin)]))

        if node:
            results["cli"].append(bench_cli("node", [node, str(FIXTURES / "cli_sum.js")], FIXTURES / "cli_sum.js", None))
            results["http"].append(bench_http("node", [node, str(FIXTURES / "http_api.js")], FIXTURES / "http_api.js", None))
            results["http_concurrent"].append(bench_http_concurrent("node", [node, str(FIXTURES / "http_api.js")]))

        results["cli"].append(bench_cli("python", [py, str(FIXTURES / "cli_sum.py")], FIXTURES / "cli_sum.py", None))
        results["http"].append(bench_http("python", [py, str(FIXTURES / "http_api.py")], FIXTURES / "http_api.py", None))
        results["http_concurrent"].append(bench_http_concurrent("python", [py, str(FIXTURES / "http_api.py")]))

    out_json = ROOT / "docs" / "performance" / "cli-http-benchmark-2026-12-08.json"
    out_json.write_text(json.dumps(results, indent=2), encoding="utf-8")
    print(json.dumps(results, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
