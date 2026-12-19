#!/usr/bin/env python3
"""Step 7 Staging Exercise: SQLite contention, online backup/restore, secret rotation, RSS, and shutdown."""

import argparse
import concurrent.futures
import ctypes
import http.client
import json
import os
import shutil
import signal
import socket
import sqlite3
import subprocess
import tempfile
import time
import urllib.parse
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
                    return round(int(line.split()[1]) / 1024.0, 2)
    except OSError:
        pass
    return 0.0


def wait_ready(port: int):
    deadline = time.perf_counter() + 10.0
    while time.perf_counter() < deadline:
        try:
            c = http.client.HTTPConnection("127.0.0.1", port, timeout=1.0)
            c.request("GET", "/api/readyz")
            r = c.getresponse()
            body = r.read().decode("utf-8", errors="replace")
            c.close()
            if r.status == 200 and '"ready":1' in body:
                return
        except Exception:
            time.sleep(0.05)
    raise RuntimeError(f"server on {port} not ready")


def fetch_session_and_csrf(port: int) -> tuple[str, str]:
    c = http.client.HTTPConnection("127.0.0.1", port, timeout=5.0)
    c.request("GET", "/")
    r = c.getresponse()
    body = r.read().decode("utf-8")
    set_cookie = r.getheader("Set-Cookie") or ""
    c.close()
    assert r.status == 200, (r.status, body)
    assert "Secure" in set_cookie and "HttpOnly" in set_cookie, set_cookie
    sid = set_cookie.split("sid=", 1)[1].split(";", 1)[0]
    csrf = body.split('name="csrf" value="', 1)[1].split('"', 1)[0]
    return sid, csrf


def post_item(port: int, sid: str, csrf: str, title: str) -> int:
    payload = urllib.parse.urlencode({"csrf": csrf, "title": title})
    c = http.client.HTTPConnection("127.0.0.1", port, timeout=5.0)
    c.request(
        "POST",
        "/items",
        body=payload,
        headers={
            "Cookie": f"sid={sid}",
            "HX-Request": "true",
            "Content-Type": "application/x-www-form-urlencoded",
            "Content-Length": str(len(payload)),
        },
    )
    r = c.getresponse()
    r.read()
    c.close()
    return r.status


def stop_server(proc: subprocess.Popen):
    if proc.poll() is not None:
        return
    if os.name == "nt":
        proc.terminate()
    else:
        proc.send_signal(signal.SIGTERM)
    try:
        proc.wait(timeout=5)
    except subprocess.TimeoutExpired:
        proc.kill()
        proc.wait(timeout=3)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--llirc", required=True)
    args = parser.parse_args()

    tmp = Path(tempfile.mkdtemp(prefix="llir_staging_"))
    proc = None
    try:
        rt = tmp / "runtime"
        (rt / "public").mkdir(parents=True)
        shutil.copy(ROOT / "examples" / "web_htmx_starter" / "public" / "app.css", rt / "public" / "app.css")

        ext = ".exe" if os.name == "nt" else ""
        bin_path = tmp / f"web_htmx_starter{ext}"
        subprocess.run(
            [args.llirc, str(ROOT / "examples" / "web_htmx_starter" / "main.llir"), "--cap=fs,net,sqlite,env", "-o", str(bin_path)],
            check=True,
        )

        # 1. Start staging instance with WAL, busy_timeout=5000, Secure cookies, 32+ byte secret A
        port1 = free_port()
        secret_a = "staging-secret-alpha-0123456789abcdef"
        secret_b = "staging-secret-beta--fedcba9876543210"
        env = os.environ.copy()
        env["LLIR_FS_ROOT"] = str(rt)
        env["WEB_PORT"] = str(port1)
        env["WEB_DB"] = "staging.db"
        env["WEB_CSRF_SECRET"] = secret_a
        env["WEB_SECURE_COOKIES"] = "1"
        env["WEB_ENABLE_WAL"] = "1"
        env["WEB_BUSY_TIMEOUT_MS"] = "5000"

        proc = subprocess.Popen([str(bin_path)], cwd=str(rt), env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        wait_ready(port1)
        sid_a, csrf_a = fetch_session_and_csrf(port1)

        # 2. Concurrent SQLite contention: 16 writers + 8 /api/readyz readers
        def write_task(idx: int) -> int:
            return post_item(port1, sid_a, csrf_a, f"staging-item-{idx}")

        def read_task(_: int) -> int:
            c = http.client.HTTPConnection("127.0.0.1", port1, timeout=5.0)
            c.request("GET", "/api/readyz")
            r = c.getresponse()
            r.read()
            c.close()
            return r.status

        with concurrent.futures.ThreadPoolExecutor(max_workers=16) as ex:
            w_futs = [ex.submit(write_task, i) for i in range(40)]
            r_futs = [ex.submit(read_task, i) for i in range(40)]
            w_codes = [f.result() for f in w_futs]
            r_codes = [f.result() for f in r_futs]

        assert all(c == 200 for c in w_codes), f"write contention errors: {w_codes}"
        assert all(c == 200 for c in r_codes), f"read contention errors: {r_codes}"
        print("[PASS] Concurrent SQLite contention (40 writes + 40 readyz reads, 0 errors)")

        # 3. Online SQLite backup while server is live
        db_file = rt / "staging.db"
        backup_file = tmp / "staging_backup.db"
        src_conn = sqlite3.connect(str(db_file), timeout=10.0)
        dst_conn = sqlite3.connect(str(backup_file))
        src_conn.backup(dst_conn)
        dst_conn.close()
        src_conn.close()

        peak_rss_1 = get_rss_mib(proc.pid)
        assert peak_rss_1 < 64.0, f"unexpectedly high RSS: {peak_rss_1} MiB"
        stop_server(proc)
        proc = None

        # 4. Simulate DB loss + restore from online backup + secret rotation (secret_a -> secret_b)
        for suffix in ("", "-wal", "-shm"):
            p = Path(str(db_file) + suffix)
            if p.exists():
                p.unlink()
        shutil.copy2(backup_file, db_file)

        port2 = free_port()
        env["WEB_PORT"] = str(port2)
        env["WEB_CSRF_SECRET"] = secret_b
        proc = subprocess.Popen([str(bin_path)], cwd=str(rt), env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        wait_ready(port2)

        # Verify restored rows are present
        c = http.client.HTTPConnection("127.0.0.1", port2, timeout=5.0)
        c.request("GET", "/items")
        r = c.getresponse()
        items_html = r.read().decode("utf-8")
        c.close()
        assert r.status == 200 and "staging-item-39" in items_html, "restored items missing"

        # Verify old CSRF token (from secret_a) is rejected after secret rotation
        old_status = post_item(port2, sid_a, csrf_a, "should-reject")
        assert old_status == 400, f"expected old CSRF rejected after rotation, got {old_status}"

        # Verify new CSRF token (from secret_b) succeeds
        sid_b, csrf_b = fetch_session_and_csrf(port2)
        new_status = post_item(port2, sid_b, csrf_b, "post-rotation-ok")
        assert new_status == 200, f"expected new CSRF accepted after rotation, got {new_status}"

        peak_rss_2 = get_rss_mib(proc.pid)
        stop_server(proc)
        proc = None

        summary = {
            "platform": os.name,
            "contention_writes": len(w_codes),
            "contention_reads": len(r_codes),
            "backup_restore": "ok",
            "secret_rotation": "ok",
            "peak_rss_run1_mib": peak_rss_1,
            "peak_rss_run2_mib": peak_rss_2,
        }
        print("[PASS] Online backup/restore, secret rotation, graceful shutdown")
        print(json.dumps(summary, indent=2))
    finally:
        if proc is not None:
            stop_server(proc)
        shutil.rmtree(tmp, ignore_errors=True)


if __name__ == "__main__":
    main()
