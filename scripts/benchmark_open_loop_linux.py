#!/usr/bin/env python3
"""Gate 2: Linux open-loop mixed fast/work HTTP benchmark on pinned CPUs."""

from __future__ import annotations

import concurrent.futures
import datetime
import hashlib
import http.client
import json
import math
import os
import platform
import subprocess
import shutil
import socket
import statistics
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]

LLIR_SRC = r'''
(Fn hash_work ((n Int)) -> Int
    (Set h 216613)
    (Set i 0)
    (Loop
        (If (>= i 200) (Break))
        (Set h (% (+ (* h 257) (+ n i)) 1000003))
        (Set i (+ i 1)))
    (Ret h))

(Serve "127.0.0.1" __PORT__
    (Route "GET" "/fast"
        (RespHeader "X-Req-Id" (ReqHeader "X-Req-Id"))
        (Resp 200 "text/plain" "fast:ok"))
    (Route "GET" "/work"
        (Do
            (Set h (Call hash_work 42))
            (RespHeader "X-Req-Id" (ReqHeader "X-Req-Id"))
            (Resp 200 "text/plain" (Cat "work:" (Str h))))))
'''

RUST_SRC = r'''
use std::io::{Read, Write};
use std::net::TcpListener;
use std::thread;

fn hash_work(n: i64) -> i64 {
    let mut h: i64 = 216613;
    for i in 0..200 {
        h = (h * 257 + (n + i)) % 1000003;
    }
    h
}

fn handle(mut stream: std::net::TcpStream) {
    let mut buf = Vec::with_capacity(2048);
    let mut chunk = [0u8; 512];
    loop {
        if buf.len() >= 16 * 1024 {
            break;
        }
        let n = match stream.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(n) => n,
        };
        buf.extend_from_slice(&chunk[..n]);
        if buf.windows(4).any(|window| window == b"\r\n\r\n") {
            break;
        }
    }
    if buf.windows(4).any(|window| window == b"\r\n\r\n") {
        let req = std::str::from_utf8(&buf).unwrap_or("");
        let req_id = req.lines().find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.eq_ignore_ascii_case("x-req-id").then(|| value.trim().to_string())
        }).unwrap_or_default();
        let body = if req.contains("GET /work") {
            format!("work:{}", hash_work(42))
        } else {
            "fast:ok".to_string()
        };
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nX-Req-Id: {}\r\nConnection: close\r\n\r\n{}",
            body.len(), req_id,
            body
        );
        let _ = stream.write_all(resp.as_bytes());
    }
}

fn main() {
    let port: u16 = std::env::args().nth(1).unwrap().parse().unwrap();
    let listener = TcpListener::bind(("127.0.0.1", port)).unwrap();
    for stream in listener.incoming() {
        if let Ok(s) = stream {
            let _ = s.set_nodelay(true);
            thread::spawn(move || handle(s));
        }
    }
}
'''

GO_SRC = r'''package main

import (
    "fmt"
    "net/http"
    "os"
)

func hashWork(n int64) int64 {
    var h int64 = 216613
    for i := int64(0); i < 200; i++ {
        h = (h*257 + (n + i)) % 1000003
    }
    return h
}

func main() {
    port := os.Args[1]
    mux := http.NewServeMux()
    mux.HandleFunc("/fast", func(w http.ResponseWriter, r *http.Request) {
        w.Header().Set("Content-Type", "text/plain")
        w.Header().Set("X-Req-Id", r.Header.Get("X-Req-Id"))
        _, _ = w.Write([]byte("fast:ok"))
    })
    mux.HandleFunc("/work", func(w http.ResponseWriter, r *http.Request) {
        w.Header().Set("Content-Type", "text/plain")
        w.Header().Set("X-Req-Id", r.Header.Get("X-Req-Id"))
        _, _ = fmt.Fprintf(w, "work:%d", hashWork(42))
    })
    _ = http.ListenAndServe("127.0.0.1:"+port, mux)
}
'''

NODE_SRC = r'''const http = require('http');
function hashWork(n) {
  let h = 216613n;
  for (let i = 0n; i < 200n; i++) {
    h = (h * 257n + (BigInt(n) + i)) % 1000003n;
  }
  return h.toString();
}
const port = Number(process.argv[2]);
const server = http.createServer((req, res) => {
  const body = req.url && req.url.startsWith('/work') ? 'work:' + hashWork(42) : 'fast:ok';
  res.writeHead(200, {
    'Content-Type': 'text/plain',
    'Content-Length': Buffer.byteLength(body),
    'X-Req-Id': req.headers['x-req-id'] || ''
  });
  res.end(body);
});
server.listen(port, '127.0.0.1');
'''

PY_SRC = r'''import sys
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

def hash_work(n: int) -> int:
    h = 216613
    for i in range(200):
        h = (h * 257 + (n + i)) % 1000003
    return h

class H(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    def log_message(self, fmt, *args):
        pass
    def do_GET(self):
        body = (f"work:{hash_work(42)}" if self.path.startswith("/work") else "fast:ok").encode()
        self.send_response(200)
        self.send_header("Content-Type", "text/plain")
        self.send_header("Content-Length", str(len(body)))
        self.send_header("X-Req-Id", self.headers.get("X-Req-Id", ""))
        self.end_headers()
        self.wfile.write(body)

ThreadingHTTPServer(("127.0.0.1", int(sys.argv[1])), H).serve_forever()
'''


def free_port() -> int:
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def wait_ready(port: int) -> None:
    deadline = time.monotonic() + 10.0
    while time.monotonic() < deadline:
        try:
            conn = http.client.HTTPConnection("127.0.0.1", port, timeout=1.0)
            conn.request("GET", "/fast")
            resp = conn.getresponse()
            resp.read()
            conn.close()
            if resp.status == 200:
                return
        except Exception:
            time.sleep(0.05)
    raise RuntimeError(f"server on port {port} did not become ready")


def read_proc_stats(pid: int) -> tuple[float, int]:
    stat_txt = Path(f"/proc/{pid}/stat").read_text().split()
    clk_tck = os.sysconf("SC_CLK_TCK")
    cpu_sec = (int(stat_txt[13]) + int(stat_txt[14])) / clk_tck
    rss_kib = 0
    for line in Path(f"/proc/{pid}/status").read_text().splitlines():
        if line.startswith("VmHWM:"):
            rss_kib = int(line.split()[1])
            break
    return cpu_sec, rss_kib


def percentile(sorted_vals: list[float], p: float) -> float:
    if not sorted_vals:
        return 0.0
    idx = min(len(sorted_vals) - 1, max(0, math.ceil((p / 100.0) * len(sorted_vals)) - 1))
    return sorted_vals[idx]


def expected_work_body() -> str:
    value = 216613
    for i in range(200):
        value = (value * 257 + (42 + i)) % 1000003
    return f"work:{value}"


def git_provenance() -> tuple[str, str]:
    head = os.environ.get("LLIR_BENCH_GIT_HEAD")
    dirty = os.environ.get("LLIR_BENCH_GIT_DIRTY")
    if head is None:
        try:
            head = subprocess.run(
                ["git", "rev-parse", "HEAD"],
                check=True,
                capture_output=True,
                text=True,
                timeout=3,
            ).stdout.strip()
        except (OSError, subprocess.SubprocessError):
            head = "unknown"
    if dirty is None:
        try:
            status = subprocess.run(
                ["git", "status", "--porcelain"],
                check=True,
                capture_output=True,
                text=True,
                timeout=3,
            ).stdout
            dirty = "true" if status else "false"
        except (OSError, subprocess.SubprocessError):
            dirty = "unknown"
    return head, dirty


def tool_version(command: list[str]) -> str:
    try:
        result = subprocess.run(command, check=False, capture_output=True, text=True, timeout=3)
        output = (result.stdout or result.stderr).strip().splitlines()
        return output[0] if output else f"exit={result.returncode}"
    except (OSError, subprocess.SubprocessError) as exc:
        return f"unavailable: {type(exc).__name__}"


def run_open_loop_round(port: int, rate_rps: int, duration_s: float) -> dict:
    total = int(rate_rps * duration_s)
    interval = 1.0 / rate_rps
    latencies_ms: list[float] = []
    errors = 0
    dropped = 0

    def send_one(req_idx: int, scheduled_at: float) -> tuple[bool, float]:
        now = time.perf_counter()
        if now - scheduled_at > 0.25:
            return False, -1.0
        path = "/work" if (req_idx % 5 == 0) else "/fast"
        expected = expected_work_body() if (req_idx % 5 == 0) else "fast:ok"
        req_id = str(req_idx)
        t0 = time.perf_counter()
        try:
            conn = http.client.HTTPConnection("127.0.0.1", port, timeout=2.0)
            conn.request("GET", path, headers={"X-Req-Id": req_id, "Connection": "close"})
            resp = conn.getresponse()
            body = resp.read().decode("utf-8", "replace")
            response_req_id = resp.getheader("X-Req-Id")
            conn.close()
            dt_ms = (time.perf_counter() - t0) * 1000.0
            if resp.status == 200 and response_req_id == req_id and body == expected:
                return True, dt_ms
            return False, dt_ms
        except Exception:
            return False, -2.0

    start = time.perf_counter()
    futures = []
    with concurrent.futures.ThreadPoolExecutor(max_workers=32) as pool:
        for i in range(total):
            sched = start + i * interval
            now = time.perf_counter()
            if sched > now:
                time.sleep(sched - now)
            futures.append(pool.submit(send_one, i, sched))
        for fut in concurrent.futures.as_completed(futures):
            ok, dt = fut.result()
            if ok:
                latencies_ms.append(dt)
            elif dt == -1.0:
                dropped += 1
            else:
                errors += 1

    elapsed = time.perf_counter() - start
    latencies_ms.sort()
    return {
        "ok": len(latencies_ms),
        "errors": errors,
        "dropped": dropped,
        "throughput_rps": round(len(latencies_ms) / max(elapsed, 1e-6), 2),
        "p50_ms": round(percentile(latencies_ms, 50), 3),
        "p95_ms": round(percentile(latencies_ms, 95), 3),
        "p99_ms": round(percentile(latencies_ms, 99), 3),
    }


def benchmark_server(
    name: str,
    cmd: list[str],
    port: int,
    rate_rps: int,
    warmup: int,
    rounds: int,
    round_s: float,
    server_env: dict[str, str] | None = None,
) -> dict:
    full_cmd = ["taskset", "-c", "0"] + cmd
    env = os.environ.copy()
    if server_env:
        env.update(server_env)
    proc = subprocess.Popen(full_cmd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, env=env)
    try:
        wait_ready(port)
        for _ in range(warmup):
            run_open_loop_round(port, rate_rps, round_s)

        cpu_before, _ = read_proc_stats(proc.pid)
        round_rows = []
        rss_samples = []
        for _ in range(rounds):
            row = run_open_loop_round(port, rate_rps, round_s)
            _, rss_kib = read_proc_stats(proc.pid)
            rss_samples.append(rss_kib)
            round_rows.append(row)
        cpu_after, final_rss = read_proc_stats(proc.pid)
    finally:
        proc.terminate()
        try:
            proc.wait(timeout=3)
        except subprocess.TimeoutExpired:
            proc.kill()

    total_ok = sum(r["ok"] for r in round_rows)
    total_err = sum(r["errors"] for r in round_rows)
    total_drop = sum(r["dropped"] for r in round_rows)
    cpu_ms_per_req = ((cpu_after - cpu_before) * 1000.0) / max(total_ok, 1)
    return {
        "runtime": name,
        "rounds": rounds,
        "offered_rps": rate_rps,
        "ok_total": total_ok,
        "errors_total": total_err,
        "dropped_total": total_drop,
        "median_throughput_rps": round(statistics.median(r["throughput_rps"] for r in round_rows), 2),
        "median_p50_ms": round(statistics.median(r["p50_ms"] for r in round_rows), 3),
        "median_p95_ms": round(statistics.median(r["p95_ms"] for r in round_rows), 3),
        "median_p99_ms": round(statistics.median(r["p99_ms"] for r in round_rows), 3),
        "cpu_ms_per_ok_req": round(cpu_ms_per_req, 4),
        "peak_rss_kib": max(rss_samples) if rss_samples else final_rss,
        "samples": round_rows,
    }


def main() -> int:
    # Pin load generator away from server CPU 0.
    try:
        os.sched_setaffinity(0, {2, 3, 4, 5})
    except Exception:
        pass

    llirc = os.environ.get("LLIRC_BIN", "/tmp/llir_wsl_target/release/llirc")
    if not Path(llirc).exists():
        print(f"LLIRC_BIN missing: {llirc}", file=sys.stderr)
        return 1

    rate_rps = int(os.environ.get("OPEN_LOOP_RATE", "300"))
    rounds = int(os.environ.get("OPEN_LOOP_ROUNDS", "10"))
    warmup = 2
    round_s = 1.5

    results = []
    with tempfile.TemporaryDirectory(prefix="llir_openloop_") as tmp:
        td = Path(tmp)

        # 1. LLIR
        llir_port = free_port()
        llir_file = td / "srv.llir"
        llir_bin = td / "srv_llir"
        llir_file.write_text(LLIR_SRC.replace("__PORT__", str(llir_port)), encoding="utf-8")
        subprocess.run([llirc, str(llir_file), "--fast", "--cap=net", "-o", str(llir_bin)], check=True, stdout=subprocess.DEVNULL)
        results.append(benchmark_server("LLIR (--fast ServeEv)", [str(llir_bin)], llir_port, rate_rps, warmup, rounds, round_s))
        if os.environ.get("OPEN_LOOP_FASTPATH_AB") == "1":
            results.append(benchmark_server(
                "LLIR (event fast path disabled)",
                [str(llir_bin)],
                llir_port,
                rate_rps,
                warmup,
                rounds,
                round_s,
                server_env={"LLIR_EV_FAST_PATH": "0"},
            ))

        if os.environ.get("OPEN_LOOP_AB_ONLY") == "1":
            runtimes = []
        else:
            runtimes = ["rust", "go", "node", "python"]

        # 2. Rust
        if "rust" in runtimes and shutil.which("rustc"):
            rs_port = free_port()
            rs_file = td / "srv.rs"
            rs_bin = td / "srv_rs"
            rs_file.write_text(RUST_SRC, encoding="utf-8")
            subprocess.run(["rustc", "-O", str(rs_file), "-o", str(rs_bin)], check=True)
            results.append(benchmark_server("Rust (rustc -O TcpListener)", [str(rs_bin), str(rs_port)], rs_port, rate_rps, warmup, rounds, round_s))

        # 3. Go
        if "go" in runtimes and shutil.which("go"):
            go_port = free_port()
            go_file = td / "srv.go"
            go_bin = td / "srv_go"
            go_file.write_text(GO_SRC, encoding="utf-8")
            subprocess.run(["go", "build", "-o", str(go_bin), str(go_file)], check=True)
            results.append(benchmark_server("Go (net/http)", [str(go_bin), str(go_port)], go_port, rate_rps, warmup, rounds, round_s))

        # 4. Node
        if "node" in runtimes and shutil.which("node"):
            node_port = free_port()
            node_file = td / "srv.js"
            node_file.write_text(NODE_SRC, encoding="utf-8")
            results.append(benchmark_server("Node.js (http)", ["node", str(node_file), str(node_port)], node_port, rate_rps, warmup, rounds, round_s))

        # 5. Python
        if "python" in runtimes:
            py_port = free_port()
            py_file = td / "srv.py"
            py_file.write_text(PY_SRC, encoding="utf-8")
            results.append(benchmark_server("Python (ThreadingHTTPServer)", [sys.executable, str(py_file), str(py_port)], py_port, rate_rps, warmup, rounds, round_s))

    git_head, git_dirty = git_provenance()
    report = {
        "schema_version": 2,
        "harness_version": "2026-12-20.1",
        "timestamp_utc": datetime.datetime.now(datetime.timezone.utc).isoformat(),
        "kernel": platform.release(),
        "machine": platform.machine(),
        "git_head": git_head,
        "git_dirty": git_dirty,
        "llirc_sha256": hashlib.sha256(Path(llirc).read_bytes()).hexdigest(),
        "tool_versions": {
            "llirc": tool_version([llirc, "--version"]),
            "rustc": tool_version(["rustc", "--version"]),
            "go": tool_version(["go", "version"]),
            "node": tool_version(["node", "--version"]),
            "python": tool_version([sys.executable, "--version"]),
        },
        "rss_metric": "VmHWM process high-water mark from /proc/<pid>/status",
        "source_files": [
            "scripts/benchmark_open_loop_linux.py",
            "crates/llirc/src/rt/rt_net_sql.c",
            "crates/llirc/src/codegen/analysis.rs",
            "crates/llirc/src/codegen/route_trie.rs",
        ],
        "source_digest_sha256": hashlib.sha256(b"".join(
            name.encode("utf-8") + b"\0" + (ROOT / name).read_bytes()
            for name in (
                "scripts/benchmark_open_loop_linux.py",
                "crates/llirc/src/rt/rt_net_sql.c",
                "crates/llirc/src/codegen/analysis.rs",
                "crates/llirc/src/codegen/route_trie.rs",
            )
        )).hexdigest(),
        "server_cpu": "0",
        "loadgen_cpus": "2-5",
        "offered_rps": rate_rps,
        "rounds": rounds,
        "warmup": warmup,
        "round_seconds": round_s,
        "results": results,
    }
    print(json.dumps(report, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
