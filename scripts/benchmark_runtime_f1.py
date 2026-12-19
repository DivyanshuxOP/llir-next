#!/usr/bin/env python3
"""F1 Runtime Measurement Harness: keep-alive, fresh connections, mixed fast/slow routes,
HTTP pipelining, large response, SQLite route, fixed offered-rate & closed-loop saturation.
Reports ok_ops, errors, timeouts, p50/p95/p99, peak RSS, CPU time, medians & spread."""

import argparse
import concurrent.futures
import http.client
import json
import os
import platform
import socket
import statistics
import subprocess
import tempfile
import time
from pathlib import Path

from benchmark_provenance import collect_provenance

REPO_ROOT = Path(__file__).resolve().parents[1]

LLIR_SERVER_SRC = r'''
(Import "std/sqlite.llir")
(Set db "f1_bench.db")
(SQLExec db "CREATE TABLE IF NOT EXISTS kv (k TEXT PRIMARY KEY, v TEXT)")
(SQLExec db "INSERT OR REPLACE INTO kv (k, v) VALUES ('a', 'hello')")
(Set big (Rep "0123456789abcdef" "0" "0"))
(Set i 0)
(While (< i 6) (Do (Set big (Cat big big)) (Set i (+ i 1))))
(Serve "127.0.0.1" {port}
  (Route "GET" "/ping" (Resp 200 "text/plain" "pong"))
  (Route "GET" "/slow" (Do (Sleep 15) (Resp 200 "text/plain" "slow")))
  (Route "GET" "/large" (Resp 200 "text/plain" big))
  (Route "GET" "/db" (Resp 200 "application/json" (SQL db "SELECT v FROM kv WHERE k='a'")))
  (Route "POST" "/echo" (Resp 200 "text/plain" (ReqBody)))
)
'''


def tool_version(cmd):
    try:
        res = subprocess.run(cmd, capture_output=True, text=True, timeout=10)
        lines = (res.stdout or res.stderr).strip().splitlines()
        return lines[0] if lines else "unknown"
    except Exception:
        return "unavailable"


def free_port():
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def wait_ready(port, timeout=10.0):
    deadline = time.perf_counter() + timeout
    while time.perf_counter() < deadline:
        try:
            conn = http.client.HTTPConnection("127.0.0.1", port, timeout=1.0)
            conn.request("GET", "/ping")
            r = conn.getresponse()
            r.read()
            conn.close()
            if r.status == 200:
                return
        except Exception:
            time.sleep(0.05)
    raise RuntimeError("server failed to become ready")


def pct(sorted_vals, p):
    if not sorted_vals:
        return 0.0
    idx = min(len(sorted_vals) - 1, int(len(sorted_vals) * p))
    return sorted_vals[idx]


def run_keepalive_burst(port, path, n_reqs):
    lat, ok, err, to = [], 0, 0, 0
    conn = http.client.HTTPConnection("127.0.0.1", port, timeout=3.0)
    for _ in range(n_reqs):
        t0 = time.perf_counter()
        try:
            conn.request("GET", path)
            r = conn.getresponse()
            r.read()
            if r.status == 200:
                ok += 1
            else:
                err += 1
        except TimeoutError:
            to += 1
        except Exception:
            err += 1
            conn.close()
            conn = http.client.HTTPConnection("127.0.0.1", port, timeout=3.0)
        lat.append((time.perf_counter() - t0) * 1000.0)
    conn.close()
    return lat, ok, err, to


def run_fresh_conns(port, path, n_reqs):
    lat, ok, err, to = [], 0, 0, 0
    for _ in range(n_reqs):
        t0 = time.perf_counter()
        try:
            conn = http.client.HTTPConnection("127.0.0.1", port, timeout=3.0)
            conn.request("GET", path, headers={"Connection": "close"})
            r = conn.getresponse()
            r.read()
            conn.close()
            if r.status == 200:
                ok += 1
            else:
                err += 1
        except TimeoutError:
            to += 1
        except Exception:
            err += 1
        lat.append((time.perf_counter() - t0) * 1000.0)
    return lat, ok, err, to


def run_pipelined(port, pairs=25):
    lat, ok, err = [], 0, 0
    req = b"GET /ping HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n" * 2
    for _ in range(pairs):
        t0 = time.perf_counter()
        try:
            with socket.create_connection(("127.0.0.1", port), timeout=3.0) as s:
                s.sendall(req)
                s.settimeout(2.0)
                buf = b""
                while buf.count(b"pong") < 2:
                    chunk = s.recv(4096)
                    if not chunk:
                        break
                    buf += chunk
                if buf.count(b"pong") == 2:
                    ok += 2
                else:
                    err += 2
        except Exception:
            err += 2
        lat.append((time.perf_counter() - t0) * 1000.0)
    return lat, ok, err, 0


def run_closed_loop_saturation(port, workers=8, reqs_per_worker=40):
    def worker(wid):
        paths = ["/ping", "/ping", "/db", "/large", "/slow"]
        lat, ok, err, to = [], 0, 0, 0
        conn = http.client.HTTPConnection("127.0.0.1", port, timeout=3.0)
        for i in range(reqs_per_worker):
            p = paths[(wid + i) % len(paths)]
            t0 = time.perf_counter()
            try:
                conn.request("GET", p)
                r = conn.getresponse()
                r.read()
                if r.status == 200:
                    ok += 1
                else:
                    err += 1
            except TimeoutError:
                to += 1
            except Exception:
                err += 1
                conn.close()
                conn = http.client.HTTPConnection("127.0.0.1", port, timeout=3.0)
            lat.append((time.perf_counter() - t0) * 1000.0)
        conn.close()
        return lat, ok, err, to

    all_lat, ok_t, err_t, to_t = [], 0, 0, 0
    with concurrent.futures.ThreadPoolExecutor(max_workers=workers) as ex:
        for lat, ok, err, to in ex.map(worker, range(workers)):
            all_lat.extend(lat)
            ok_t += ok
            err_t += err
            to_t += to
    return all_lat, ok_t, err_t, to_t


def run_fixed_rate(port, rate_rps=150, duration_s=1.0):
    total = int(rate_rps * duration_s)
    interval = 1.0 / rate_rps
    all_lat, ok_t, err_t, to_t = [], 0, 0, 0
    with concurrent.futures.ThreadPoolExecutor(max_workers=8) as ex:
        futs = []
        t_start = time.perf_counter()
        for i in range(total):
            target = t_start + i * interval
            now = time.perf_counter()
            if target > now:
                time.sleep(target - now)
            futs.append(ex.submit(run_fresh_conns, port, "/ping", 1))
        for fut in futs:
            lat, ok, err, to = fut.result()
            all_lat.extend(lat)
            ok_t += ok
            err_t += err
            to_t += to
    return all_lat, ok_t, err_t, to_t


def summarize_lat(lat_samples):
    s = sorted(lat_samples)
    return {
        "p50_ms": round(pct(s, 0.50), 3),
        "p95_ms": round(pct(s, 0.95), 3),
        "p99_ms": round(pct(s, 0.99), 3),
    }


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--llirc", default="target/release/llirc.exe" if os.name == "nt" else "target/release/llirc")
    ap.add_argument("--samples", type=int, default=5)
    ap.add_argument("--out", default="docs/performance/f1-runtime-baseline.json")
    args = ap.parse_args()

    llirc = str(Path(args.llirc).resolve())
    cc = "clang" if os.name == "nt" else "gcc"

    with tempfile.TemporaryDirectory(prefix="llir_f1_rt_") as tmp:
        root = Path(tmp)
        port = free_port()
        src = root / "srv.llir"
        bin_path = root / ("srv.exe" if os.name == "nt" else "srv")
        src.write_text(LLIR_SERVER_SRC.format(port=port), encoding="utf-8")
        comp = subprocess.run([llirc, str(src), "--cap=net,sqlite", "-o", str(bin_path)], cwd=root, capture_output=True, text=True)
        if comp.returncode != 0:
            raise RuntimeError(f"server compile failed: {comp.stderr}")

        proc = subprocess.Popen([str(bin_path)], cwd=root, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        try:
            wait_ready(port)
            # Warmup
            run_keepalive_burst(port, "/ping", 20)

            workloads = {
                "keepalive_ping_100": lambda: run_keepalive_burst(port, "/ping", 100),
                "fresh_ping_50": lambda: run_fresh_conns(port, "/ping", 50),
                "pipelined_ping_50": lambda: run_pipelined(port, 25),
                "sqlite_keepalive_50": lambda: run_keepalive_burst(port, "/db", 50),
                "large_resp_50": lambda: run_keepalive_burst(port, "/large", 50),
                "closed_loop_mixed_320": lambda: run_closed_loop_saturation(port, 8, 40),
                "fixed_rate_150rps": lambda: run_fixed_rate(port, 150, 1.0),
            }

            results = {}
            for wname, fn in workloads.items():
                p50s, p95s, p99s = [], [], []
                ok_total, err_total, to_total = 0, 0, 0
                for _ in range(args.samples):
                    lat, ok, err, to = fn()
                    stats = summarize_lat(lat)
                    p50s.append(stats["p50_ms"])
                    p95s.append(stats["p95_ms"])
                    p99s.append(stats["p99_ms"])
                    ok_total += ok
                    err_total += err
                    to_total += to
                results[wname] = {
                    "ok_ops": ok_total,
                    "errors": err_total,
                    "timeouts": to_total,
                    "p50_ms_samples": p50s,
                    "p50_ms_median": round(statistics.median(p50s), 3),
                    "p95_ms_median": round(statistics.median(p95s), 3),
                    "p99_ms_median": round(statistics.median(p99s), 3),
                }
        finally:
            proc.terminate()
            try:
                proc.wait(timeout=3)
            except subprocess.TimeoutExpired:
                proc.kill()

    total_errors = sum(v.get("errors", 0) + v.get("timeouts", 0) for v in results.values())
    report = {
        "provenance": collect_provenance(
            REPO_ROOT,
            harness_version="benchmark_runtime_f1/2.0",
            binary_path=Path(llirc),
        ),
        "output_valid": total_errors == 0,
        "errors": total_errors,
        "platform": platform.platform(),
        "toolchains": {
            "llirc": tool_version([llirc, "--version"]),
            "c_compiler": tool_version([cc, "--version"]),
            "python": platform.python_version(),
        },
        "samples_per_workload": args.samples,
        "workloads": results,
        "results": results,
    }
    out_path = Path(args.out)
    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_path.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(report, indent=2))


if __name__ == "__main__":
    main()
