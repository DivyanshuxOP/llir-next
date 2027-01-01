"""Compare issue tracker metrics on ephemeral, equally seeded loopback servers."""
import argparse
import http.client
import json
import os
from pathlib import Path
import socket
import sqlite3
import statistics
import subprocess
import tempfile
import time


def measure(binary, rows):
    with tempfile.TemporaryDirectory() as directory:
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            port = sock.getsockname()[1]
        env = dict(os.environ, WEB_PORT=str(port), WEB_HOST="127.0.0.1", WEB_ENV="dev",
                   LLIR_FS_ROOT=directory, WEB_DB="issues.db", LLIR_SERVE_WORKERS="2")
        process = subprocess.Popen([binary.resolve()], cwd=directory, env=env,
                                   stdout=subprocess.DEVNULL)
        try:
            def metric(expected):
                conn = http.client.HTTPConnection("127.0.0.1", port, timeout=5)
                try:
                    conn.request("GET", "/metrics", headers={"Connection": "close"})
                    response = conn.getresponse()
                    body = response.read(4096).decode()
                    if response.status != 200 or f"issue_tracker_total {expected}" not in body.splitlines():
                        raise RuntimeError((response.status, body))
                finally:
                    conn.close()

            deadline = time.monotonic() + 10
            while True:
                try:
                    metric(0)
                    break
                except ConnectionRefusedError:
                    if process.poll() is not None or time.monotonic() > deadline:
                        raise
                    time.sleep(.05)
            db = sqlite3.connect(Path(directory) / "issues.db")
            try:
                db.executemany("INSERT INTO issues(title) VALUES (?)", (("issue",) for _ in range(rows)))
                db.commit()
            finally:
                db.close()
            for _ in range(3):
                metric(rows)
            samples = []
            for _ in range(50):
                start = time.perf_counter()
                metric(rows)
                samples.append((time.perf_counter() - start) * 1000)
            return dict(binary=binary.name, rows=rows, count=len(samples),
                        median_ms=statistics.median(samples), p95_ms=sorted(samples)[47])
        finally:
            process.terminate()
            try:
                process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binaries", nargs="+", type=Path)
    args = parser.parse_args()
    failed = False
    for size in (1, 1000, 10000):
        for path in args.binaries:
            try:
                result = measure(path, size)
            except (RuntimeError, OSError, http.client.HTTPException) as exc:
                result = dict(binary=path.name, rows=size, error=str(exc))
                failed = True
            print(json.dumps(result), flush=True)
    raise SystemExit(int(failed))
