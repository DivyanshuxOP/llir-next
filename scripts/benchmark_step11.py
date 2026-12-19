#!/usr/bin/env python3
"""Step 11: 5-round interleaved benchmarks for Web (JSON, form scaling, static) and Discord Gateway."""

import argparse
import concurrent.futures
import ctypes
import http.client
import json
import os
import platform
import shutil
import socket
import statistics
import subprocess
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


def free_port() -> int:
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def get_rss_mib(pid: int) -> float:
    if os.name == "nt":
        class PROCESS_MEMORY_COUNTERS(ctypes.Structure):
            _fields_ = [
                ("cb", ctypes.c_uint32),
                ("PageFaultCount", ctypes.c_uint32),
                ("PeakWorkingSetSize", ctypes.c_size_t),
                ("WorkingSetSize", ctypes.c_size_t),
                ("QuotaPeakPagedPoolUsage", ctypes.c_size_t),
                ("QuotaPagedPoolUsage", ctypes.c_size_t),
                ("QuotaPeakNonPagedPoolUsage", ctypes.c_size_t),
                ("QuotaNonPagedPoolUsage", ctypes.c_size_t),
                ("PagefileUsage", ctypes.c_size_t),
                ("PeakPagefileUsage", ctypes.c_size_t),
            ]
        k32 = ctypes.windll.kernel32
        psapi = ctypes.windll.psapi
        h = k32.OpenProcess(0x0400 | 0x0010, False, pid)
        if not h:
            return 0.0
        try:
            pmc = PROCESS_MEMORY_COUNTERS()
            pmc.cb = ctypes.sizeof(pmc)
            if psapi.GetProcessMemoryInfo(h, ctypes.byref(pmc), pmc.cb):
                return round(pmc.PeakWorkingSetSize / (1024 * 1024), 2)
        finally:
            k32.CloseHandle(h)
        return 0.0
    try:
        with open(f"/proc/{pid}/status", "r", encoding="utf-8") as f:
            for line in f:
                if line.startswith("VmHWM:"):
                    kb = int(line.split()[1])
                    return round(kb / 1024.0, 2)
    except OSError:
        pass
    return 0.0


def wait_ready(port: int, path: str = "/api/health"):
    deadline = time.perf_counter() + 10.0
    while time.perf_counter() < deadline:
        try:
            c = http.client.HTTPConnection("127.0.0.1", port, timeout=1.0)
            c.request("GET", path)
            r = c.getresponse()
            r.read()
            c.close()
            if r.status == 200:
                return
        except Exception:
            time.sleep(0.05)
    raise RuntimeError(f"server on {port} not ready")


def pct(vals: list[float], p: float) -> float:
    if not vals:
        return 0.0
    s = sorted(vals)
    idx = min(len(s) - 1, max(0, int((p / 100.0) * len(s))))
    return round(s[idx], 3)


def bench_http_round(port: int, path: str, total_reqs: int = 800, concurrency: int = 8):
    per_worker = total_reqs // concurrency

    def worker(_):
        lats = []
        errs = 0
        conn = http.client.HTTPConnection("127.0.0.1", port, timeout=5.0)
        for _ in range(per_worker):
            t0 = time.perf_counter()
            try:
                conn.request("GET", path, headers={"Connection": "keep-alive"})
                resp = conn.getresponse()
                resp.read()
                if resp.status != 200:
                    errs += 1
            except Exception:
                errs += 1
                try:
                    conn.close()
                except Exception:
                    pass
                conn = http.client.HTTPConnection("127.0.0.1", port, timeout=5.0)
            lats.append((time.perf_counter() - t0) * 1000.0)
        conn.close()
        return lats, errs

    t_start = time.perf_counter()
    all_lats = []
    total_errs = 0
    with concurrent.futures.ThreadPoolExecutor(max_workers=concurrency) as ex:
        for lats, errs in ex.map(worker, range(concurrency)):
            all_lats.extend(lats)
            total_errs += errs
    dt = time.perf_counter() - t_start
    return {
        "rps": round(len(all_lats) / dt, 1),
        "p50_ms": pct(all_lats, 50),
        "p95_ms": pct(all_lats, 95),
        "p99_ms": pct(all_lats, 99),
        "errors": total_errs,
    }


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--llirc", required=True)
    parser.add_argument("--rounds", type=int, default=5)
    parser.add_argument("--out", required=True)
    args = parser.parse_args()

    tmp = Path(tempfile.mkdtemp(prefix="llir_step11_"))
    results = {
        "platform": platform.platform(),
        "os": os.name,
        "cpu_count": os.cpu_count(),
        "rounds": args.rounds,
        "matched_json_5rounds": {},
        "sqlite_readyz_5rounds": {},
        "static_assets_5rounds": {},
        "form_scaling_5rounds": {},
        "discord_gateway_5rounds": {},
    }

    procs = []
    try:
        # Build LLIR web_htmx_starter
        rt_dir = tmp / "runtime"
        assets_dir = rt_dir / "public" / "assets"
        assets_dir.mkdir(parents=True)
        (assets_dir / "app-4k.css").write_text("body{margin:0}\n" * 290, encoding="utf-8")
        (assets_dir / "blob-1m.bin").write_bytes(b"X" * (1024 * 1024))

        ext = ".exe" if os.name == "nt" else ""
        llir_bin = tmp / f"web_htmx_starter{ext}"
        subprocess.run(
            [args.llirc, str(ROOT / "examples" / "web_htmx_starter" / "main.llir"), "--cap=fs,net,sqlite", "-o", str(llir_bin)],
            check=True,
        )

        # Build form-scaling & discord-gateway microbenchmarks
        form_src = tmp / "form_bench.llir"
        form_bin = tmp / f"form_bench{ext}"
        form_src.write_text(
            '(Import "std/web/form.llir")\n'
            '(Import "std/env.llir")\n'
            '(Fn run () -> Result\n'
            '    (Set sz (Call env_int_or "FORM_BYTES" 1024))\n'
            '    (Set chunk "abcdef%20%C3%A91234")\n'
            '    (Set payload "")\n'
            '    (While (< (+ (Len payload) 20) sz) (Set payload (Cat payload chunk)))\n'
            '    (Set raw (Cat "k=" payload))\n'
            '    (For r 0 20\n'
            '        (Set res (Try (Call web_form_parse raw "application/x-www-form-urlencoded"))))\n'
            '    (Ret (Ok 1)))\n'
            '(Set r_out (Call run))\n'
            '(If (Not (IsOk r_out)) (Ret 1))\n'
            '(P "FORM_BENCH_OK\\n")\n'
            '(Ret 0)\n',
            encoding="utf-8",
        )
        subprocess.run([args.llirc, str(form_src), "--cap=net", "-o", str(form_bin)], check=True)

        gw_src = tmp / "gw_bench.llir"
        gw_bin = tmp / f"gw_bench{ext}"
        gw_src.write_text(
            '(Import "std/discord.llir")\n'
            '(Fn run () -> Int\n'
            '    (Set st (Call discord_gateway_state_new "tok" 4609 "wss://gw.test"))\n'
            '    (Call discord_gateway_step st 1000 "{\\"op\\":10,\\"d\\":{\\"heartbeat_interval\\":40000}}")\n'
            '    (Call discord_gateway_step st 1010 "{\\"op\\":0,\\"s\\":1,\\"t\\":\\"READY\\",\\"d\\":{\\"session_id\\":\\"s1\\",\\"resume_gateway_url\\":\\"wss://r\\"}}")\n'
            '    (Set frame "{\\"op\\":0,\\"s\\":2,\\"t\\":\\"MESSAGE_CREATE\\",\\"d\\":{\\"id\\":\\"1\\",\\"channel_id\\":\\"2\\",\\"content\\":\\"hi\\"}}")\n'
            '    (For i 0 10000\n'
            '        (Call discord_gateway_step st (+ 2000 i) frame))\n'
            '    (Ret 0))\n'
            '(Set rc (Call run))\n'
            '(P "GW_BENCH_OK\\n")\n'
            '(Ret rc)\n',
            encoding="utf-8",
        )
        subprocess.run([args.llirc, str(gw_src), "--cap=net", "-o", str(gw_bin)], check=True)

        # Build minimal LLIR pure-JSON server (no SQLite) for matched comparison
        llir_json_src = tmp / "llir_json.llir"
        llir_json_bin = tmp / f"llir_json{ext}"
        llir_json_src.write_text(
            '(Import "std/env.llir")\n'
            '(Set p (Call env_int_or "PORT" 18080))\n'
            '(Serve "127.0.0.1" p\n'
            '    (Route "GET" "/json"\n'
            '        (Resp 200 "application/json" "{\\"ok\\":1,\\"msg\\":\\"hello\\"}")))\n',
            encoding="utf-8",
        )
        subprocess.run([args.llirc, str(llir_json_src), "--cap=net", "-o", str(llir_json_bin)], check=True)

        # Build matched Rust (rustc -O) HTTP/1.1 keep-alive server
        rustc_path = shutil.which("rustc")
        rust_bin = None
        if rustc_path:
            rust_src = tmp / "rust_srv.rs"
            rust_bin = tmp / f"rust_srv{ext}"
            rust_src.write_text(
                'use std::io::{Read, Write};\n'
                'use std::net::TcpListener;\n'
                'use std::thread;\n'
                'fn main() {\n'
                '    let port = std::env::var("PORT").unwrap();\n'
                '    let listener = TcpListener::bind(format!("127.0.0.1:{port}")).unwrap();\n'
                '    for stream in listener.incoming().flatten() {\n'
                '        thread::spawn(move || {\n'
                '            let mut s = stream;\n'
                '            let mut buf = [0u8; 2048];\n'
                '            let resp = b"HTTP/1.1 200 OK\\r\\nContent-Type: application/json\\r\\nContent-Length: 22\\r\\nConnection: keep-alive\\r\\n\\r\\n{\\"ok\\":1,\\"msg\\":\\"hello\\"}";\n'
                '            while let Ok(n) = s.read(&mut buf) {\n'
                '                if n == 0 { break; }\n'
                '                if s.write_all(resp).is_err() { break; }\n'
                '            }\n'
                '        });\n'
                '    }\n'
                '}\n',
                encoding="utf-8",
            )
            subprocess.run([rustc_path, "-O", str(rust_src), "-o", str(rust_bin)], check=True)

        # Start LLIR SQLite server (/api/readyz + /static/*)
        llir_port = free_port()
        env = os.environ.copy()
        env["LLIR_FS_ROOT"] = str(rt_dir)
        env["WEB_PORT"] = str(llir_port)
        env["WEB_DB"] = "bench.db"
        env["WEB_CSRF_SECRET"] = "0123456789abcdef0123456789abcdef"
        env["WEB_SECURE_COOKIES"] = "1"
        llir_proc = subprocess.Popen([str(llir_bin)], cwd=str(rt_dir), env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        procs.append(llir_proc)
        wait_ready(llir_port, "/api/readyz")

        # Start matched LLIR pure-JSON server
        lj_port = free_port()
        lj_env = os.environ.copy()
        lj_env["PORT"] = str(lj_port)
        lj_proc = subprocess.Popen([str(llir_json_bin)], env=lj_env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        procs.append(lj_proc)
        wait_ready(lj_port, "/json")

        # Start matched Rust server
        rust_port = None
        rust_proc = None
        if rust_bin:
            rust_port = free_port()
            r_env = os.environ.copy()
            r_env["PORT"] = str(rust_port)
            rust_proc = subprocess.Popen([str(rust_bin)], env=r_env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            procs.append(rust_proc)
            wait_ready(rust_port, "/json")

        # Start Node HTTP server (if available)
        node_path = shutil.which("node")
        node_port = None
        node_proc = None
        if node_path:
            node_port = free_port()
            node_js = tmp / "srv.js"
            node_js.write_text(
                f'const http = require("http");\n'
                f'const srv = http.createServer((req, res) => {{\n'
                f'  res.writeHead(200, {{"Content-Type": "application/json"}});\n'
                f'  res.end(\'{{"ok":1,"msg":"hello"}}\');\n'
                f'}});\n'
                f'srv.listen({node_port}, "127.0.0.1");\n',
                encoding="utf-8",
            )
            node_proc = subprocess.Popen([node_path, str(node_js)], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            procs.append(node_proc)
            wait_ready(node_port, "/json")

        # Start Python stdlib HTTP server
        py_port = free_port()
        py_srv = tmp / "srv.py"
        py_srv.write_text(
            "from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer\n"
            "class H(BaseHTTPRequestHandler):\n"
            "    protocol_version = 'HTTP/1.1'\n"
            "    def log_message(self, *a): pass\n"
            "    def do_GET(self):\n"
            "        b = b'{\"ok\":1,\"msg\":\"hello\"}'\n"
            "        self.send_response(200)\n"
            "        self.send_header('Content-Type', 'application/json')\n"
            "        self.send_header('Content-Length', str(len(b)))\n"
            "        self.end_headers()\n"
            "        self.wfile.write(b)\n"
            f"ThreadingHTTPServer(('127.0.0.1', {py_port}), H).serve_forever()\n",
            encoding="utf-8",
        )
        py_proc = subprocess.Popen([shutil.which("python3") or shutil.which("python"), str(py_srv)], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        procs.append(py_proc)
        wait_ready(py_port, "/json")

        # Warmup
        bench_http_round(lj_port, "/json", 200, 4)
        if rust_port:
            bench_http_round(rust_port, "/json", 200, 4)
        if node_port:
            bench_http_round(node_port, "/json", 200, 4)
        bench_http_round(py_port, "/json", 200, 4)
        bench_http_round(llir_port, "/api/readyz", 200, 4)

        # 1. 5 interleaved rounds of matched pure-JSON endpoint (/json)
        targets = [("llir_json", lj_port, lj_proc)]
        if rust_port:
            targets.append(("rust_std_net", rust_port, rust_proc))
        if node_port:
            targets.append(("node_http", node_port, node_proc))
        targets.append(("python_stdlib", py_port, py_proc))

        rounds_by_target = {k: [] for k, _, _ in targets}
        for _ in range(args.rounds):
            for name, port, _ in targets:
                rounds_by_target[name].append(bench_http_round(port, "/json", 800, 8))

        for name, _, proc in targets:
            rs = rounds_by_target[name]
            results["matched_json_5rounds"][name] = {
                "median_rps": round(statistics.median(x["rps"] for x in rs), 1),
                "median_p50_ms": round(statistics.median(x["p50_ms"] for x in rs), 3),
                "median_p95_ms": round(statistics.median(x["p95_ms"] for x in rs), 3),
                "median_p99_ms": round(statistics.median(x["p99_ms"] for x in rs), 3),
                "total_errors": sum(x["errors"] for x in rs),
                "peak_rss_mib": get_rss_mib(proc.pid),
            }

        # 1b. LLIR SQLite readiness route (/api/readyz) separately
        rz_rs = [bench_http_round(llir_port, "/api/readyz", 800, 8) for _ in range(args.rounds)]
        results["sqlite_readyz_5rounds"] = {
            "median_rps": round(statistics.median(x["rps"] for x in rz_rs), 1),
            "median_p50_ms": round(statistics.median(x["p50_ms"] for x in rz_rs), 3),
            "median_p95_ms": round(statistics.median(x["p95_ms"] for x in rz_rs), 3),
            "median_p99_ms": round(statistics.median(x["p99_ms"] for x in rz_rs), 3),
            "total_errors": sum(x["errors"] for x in rz_rs),
            "peak_rss_mib": get_rss_mib(llir_proc.pid),
        }

        # 2. Static assets (4 KiB CSS and 1 MiB binary, 5 rounds)
        for label, path, nreq in [("css_4k", "/static/assets/app-4k.css", 600), ("bin_1m", "/static/assets/blob-1m.bin", 120)]:
            rs = [bench_http_round(llir_port, path, nreq, 4) for _ in range(args.rounds)]
            results["static_assets_5rounds"][label] = {
                "median_rps": round(statistics.median(x["rps"] for x in rs), 1),
                "median_p50_ms": round(statistics.median(x["p50_ms"] for x in rs), 3),
                "median_p95_ms": round(statistics.median(x["p95_ms"] for x in rs), 3),
                "total_errors": sum(x["errors"] for x in rs),
                "peak_rss_mib": get_rss_mib(llir_proc.pid),
            }

        # 3. Form decode scaling (1 KiB, 16 KiB, 64 KiB, 5 rounds, 20 parses/process)
        for sz in (1024, 16384, 65536):
            times = []
            for _ in range(args.rounds):
                fenv = os.environ.copy()
                fenv["FORM_BYTES"] = str(sz)
                t0 = time.perf_counter()
                subprocess.run([str(form_bin)], env=fenv, check=True, stdout=subprocess.DEVNULL)
                times.append((time.perf_counter() - t0) * 1000.0)
            results["form_scaling_5rounds"][f"{sz}B"] = {
                "median_total_ms": round(statistics.median(times), 2),
                "p95_total_ms": pct(times, 95),
            }

        # 4. Discord Gateway 10,000-frame dispatch (5 rounds)
        gw_times = []
        for _ in range(args.rounds):
            t0 = time.perf_counter()
            subprocess.run([str(gw_bin)], check=True, stdout=subprocess.DEVNULL)
            gw_times.append((time.perf_counter() - t0) * 1000.0)
        med_ms = statistics.median(gw_times)
        results["discord_gateway_5rounds"] = {
            "frames_per_run": 10000,
            "median_ms": round(med_ms, 2),
            "events_per_sec": round(10000.0 / (med_ms / 1000.0), 1),
        }

        out_path = Path(args.out)
        out_path.parent.mkdir(parents=True, exist_ok=True)
        out_path.write_text(json.dumps(results, indent=2), encoding="utf-8")
        print(json.dumps(results, indent=2))
    finally:
        for p in procs:
            if p.poll() is None:
                p.terminate()
                try:
                    p.wait(timeout=3)
                except subprocess.TimeoutExpired:
                    p.kill()
        shutil.rmtree(tmp, ignore_errors=True)


if __name__ == "__main__":
    main()
