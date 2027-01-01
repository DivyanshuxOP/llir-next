"""Disposable loopback TLS staging drill. Run beside a compiled issue_tracker binary.

Requires nginx, openssl and Python on Linux. Never changes system nginx config.
"""
import json
import argparse
from contextlib import nullcontext
import hashlib
from http.server import BaseHTTPRequestHandler, HTTPServer
from itertools import zip_longest
import os
from pathlib import Path
import secrets
import shutil
import signal
import socket
import sqlite3
import ssl
import subprocess
import sys
import tempfile
import threading
import time
import urllib.error
import urllib.request

if __package__:
    from .a3_stage_alert import DeliveryError, timed_deliver as deliver, endpoint
else:
    from a3_stage_alert import DeliveryError, timed_deliver as deliver, endpoint


def free_port():
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return sock.getsockname()[1]


def stop(process):
    if process and process.poll() is None:
        process.terminate()
        try:
            process.wait(timeout=8)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait()


class ProcessTimings:
    """Sample Linux process totals during a bounded staging load."""

    def __init__(self, processes):
        self.processes = processes
        self.samples = {name: [] for name in processes}
        self.done = threading.Event()
        self.thread = threading.Thread(target=self.sample, daemon=True)

    def sample(self):
        while True:
            for name, process in self.processes.items():
                try:
                    base = Path(f"/proc/{process.pid}")
                    stat = (base / "stat").read_text().rsplit(")", 1)[1].split()
                    ticks = int(stat[11]) + int(stat[12])
                    rss = int(stat[21]) * os.sysconf("SC_PAGE_SIZE")
                    self.samples[name].append((time.monotonic(), ticks, rss))
                except (OSError, ValueError, IndexError):
                    pass
            if self.done.wait(0.25):
                break

    def __enter__(self):
        self.thread.start()
        return self

    def __exit__(self, *exc):
        self.done.set()
        self.thread.join()
        for name, samples in self.samples.items():
            if len(samples) < 2:
                continue
            seconds = samples[-1][0] - samples[0][0]
            cpu = (samples[-1][1] - samples[0][1]) / os.sysconf("SC_CLK_TCK")
            print(json.dumps({"process": name, "sample_seconds": seconds,
                              "cpu_seconds": cpu, "one_core_cpu_percent": 100 * cpu / seconds,
                              "peak_sampled_rss_mib": max(s[2] for s in samples) / 1048576}), flush=True)


def verify_local_alert():
    received = []

    class Receiver(BaseHTTPRequestHandler):
        def do_POST(self):
            received.append(self.rfile.read(int(self.headers["Content-Length"])))
            self.send_response(204)
            self.end_headers()

        def log_message(self, *args):
            pass

    with HTTPServer(("127.0.0.1", 0), Receiver) as server:
        thread = threading.Thread(target=server.handle_request, daemon=True)
        thread.start()
        payload = b'{"alert":"staging-unavailable"}'
        request = urllib.request.Request(
            f"http://127.0.0.1:{server.server_port}/alert", data=payload, method="POST"
        )
        with urllib.request.urlopen(request, timeout=3) as response:
            if response.status != 204:
                raise RuntimeError("local alert delivery failed")
        thread.join(timeout=3)
        if received != [payload]:
            raise RuntimeError("local alert was not received")


def verify_issue_counter(db):
    """Check the optional materialized counter against the underlying rows."""
    count = db.execute("SELECT COUNT(*) FROM issues").fetchone()[0]
    exists = db.execute("SELECT 1 FROM sqlite_master WHERE type='table' AND name='issue_meta'").fetchone()
    if exists:
        row = db.execute("SELECT value FROM issue_meta WHERE key='total'").fetchone()
        if row != (count,):
            raise RuntimeError("issue counter differs from actual issue count")
    return count


def verify_metrics(proxy, context, count):
    with urllib.request.urlopen(f"https://localhost:{proxy}/metrics", context=context, timeout=3) as response:
        payload = response.read(65536)
        if response.status != 200:
            raise RuntimeError("metrics status is not 200")
    samples = [line for line in payload.splitlines() if line.startswith(b"issue_tracker_total")]
    if samples != [f"issue_tracker_total {count}".encode()]:
        raise RuntimeError("metrics total differs from actual issue count")


def isolate_webhook_environment(enabled):
    """Resolve the endpoint in the parent and remove child-process credentials."""
    try:
        return endpoint() if enabled else None
    finally:
        os.environ.pop("A3_STAGE_WEBHOOK_URL", None)
        os.environ.pop("A3_STAGE_WEBHOOK_FILE", None)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--load-seconds", type=int, default=0)
    parser.add_argument("--diagnostics", action="store_true", help="report private proxy timing samples")
    parser.add_argument("--steady-seconds", type=int)
    parser.add_argument("--peak-seconds", type=int)
    parser.add_argument("--direct-seconds", type=int, help="limit direct comparison phases")
    parser.add_argument("--seed-issues", type=int, default=0)
    parser.add_argument("--rollback-binary", type=Path)
    parser.add_argument("--alert-format", choices=("generic", "discord"))
    parser.add_argument("--reuse-worker-reads", action="store_true")
    parser.add_argument("--reuse-worker-writes", action="store_true")
    parser.add_argument("--upstream-keepalive", action="store_true")
    parser.add_argument("--backend-timing", action="store_true", help="summarize LLIR request logs for a diagnostic run")
    args = parser.parse_args()
    steady = args.load_seconds if args.steady_seconds is None else args.steady_seconds
    peak = args.load_seconds if args.peak_seconds is None else args.peak_seconds
    if any(not 0 <= n <= 1800 for n in (steady, peak, args.direct_seconds or 0)):
        parser.error("load duration must be 0..1800 seconds")
    if not 0 <= args.seed_issues <= 100000:
        parser.error("seed count must be 0..100000")
    binary = Path("issue_tracker").resolve()
    rollback = args.rollback_binary.resolve() if args.rollback_binary else binary
    if not binary.is_file() or not rollback.is_file():
        raise SystemExit("compile the issue tracker and any rollback binary first")
    candidate_digest = hashlib.sha256(binary.read_bytes()).hexdigest()
    rollback_digest = hashlib.sha256(rollback.read_bytes()).hexdigest()
    incident_id = "a3-" + secrets.token_hex(8)
    try:
        webhook_url = isolate_webhook_environment(bool(args.alert_format))
    except DeliveryError as error:
        parser.error(str(error))
    def interrupt(*_args):
        raise KeyboardInterrupt()
    signal.signal(signal.SIGTERM, interrupt)
    print(json.dumps({"event": "start", "incident_id": incident_id, "candidate_sha256": candidate_digest,
                      "rollback_sha256": rollback_digest, "seed_issues": args.seed_issues,
                      "worker_read_reuse": args.reuse_worker_reads,
                      "worker_write_reuse": args.reuse_worker_writes,
                      "upstream_keepalive": args.upstream_keepalive}), flush=True)
    with tempfile.TemporaryDirectory(prefix="llir-tls-", dir=Path.cwd()) as tmp:
        root = Path(tmp)
        if (Path.cwd() / "public").is_dir():
            shutil.copytree(Path.cwd() / "public", root / "public")
        backend, proxy = free_port(), free_port()
        while proxy == backend:
            proxy = free_port()
        cert, key = root / "cert.pem", root / "key.pem"
        subprocess.run(["openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes",
                        "-keyout", str(key), "-out", str(cert), "-days", "1",
                        "-subj", "/CN=localhost", "-addext", "subjectAltName=DNS:localhost"],
                       check=True, capture_output=True)
        config = root / "nginx.conf"
        access = root / "access.log"
        logging = (f"log_format timings '$request_time $upstream_response_time $uri';\n"
                   f"  access_log {access} timings;") if args.diagnostics else "access_log off;"
        upstream = (f"upstream stage_backend {{ server 127.0.0.1:{backend}; keepalive 16; }}"
                    if args.upstream_keepalive else "")
        proxy_target = "stage_backend" if upstream else f"127.0.0.1:{backend}"
        proxy_protocol = 'proxy_http_version 1.1; proxy_set_header Connection "";' if upstream else ""
        config.write_text(f"""
pid {root}/nginx.pid;
error_log {root}/nginx.log;
events {{ worker_connections 128; }}
http {{
  {logging}
  {upstream}
  client_body_temp_path {root}/client_temp;
  proxy_temp_path {root}/proxy_temp;
  fastcgi_temp_path {root}/fastcgi_temp;
  uwsgi_temp_path {root}/uwsgi_temp;
  scgi_temp_path {root}/scgi_temp;
  server {{
    listen 127.0.0.1:{proxy} ssl;
    ssl_certificate {cert};
    ssl_certificate_key {key};
    location / {{
      proxy_set_header Host localhost;
      proxy_set_header X-Forwarded-Proto https;
      proxy_set_header X-Forwarded-For $remote_addr;
      {proxy_protocol}
      proxy_pass http://{proxy_target};
    }}
  }}
}}
""", encoding="utf-8")
        env = dict(os.environ, WEB_HOST="127.0.0.1", WEB_PORT=str(backend),
                   WEB_ENV="production", WEB_CSRF_SECRET=secrets.token_hex(32),
                   WEB_SECURE_COOKIES="1", WEB_DB="issues.db", LLIR_FS_ROOT=str(root))
        env.pop("LLIR_SQL_REUSE_READ_DB", None)
        env.pop("LLIR_SQL_REUSE_WRITE_DB", None)
        env.pop("WEB_ENABLE_WAL", None)
        env["LLIR_ACCESS_LOG"] = "1" if args.backend_timing else "0"
        def start_server(executable, database):
            server_env = dict(env, WEB_DB=database)
            if args.reuse_worker_reads:
                server_env["LLIR_SQL_REUSE_READ_DB"] = str(root / database)
            if args.reuse_worker_writes:
                server_env["LLIR_SQL_REUSE_WRITE_DB"] = str(root / database)
            return subprocess.Popen([str(executable)], cwd=root, env=server_env, stdout=log, stderr=log)
        context = ssl.create_default_context(cafile=str(cert))
        url = f"https://localhost:{proxy}/api/healthz"
        server = nginx = None
        with (root / "server.log").open("wb") as log:
            try:
                server = start_server(binary, "issues.db")
                nginx = subprocess.Popen(["nginx", "-p", str(root) + "/", "-c", str(config),
                                          "-g", "daemon off; master_process off;"],
                                         stdout=log, stderr=log)
                deadline = time.monotonic() + 15
                while True:
                    try:
                        with urllib.request.urlopen(url, context=context, timeout=2) as response:
                            body = response.read(65536)
                            if response.status != 200:
                                raise RuntimeError("health status not 200")
                        break
                    except (OSError, urllib.error.URLError):
                        if time.monotonic() > deadline or server.poll() is not None or nginx.poll() is not None:
                            raise RuntimeError("staging failed: " + (root / "server.log").read_text(errors="replace"))
                        time.sleep(0.1)
                # The default trust store must reject the temporary self-signed certificate.
                try:
                    urllib.request.urlopen(url, context=ssl.create_default_context(), timeout=2)
                except urllib.error.URLError as error:
                    if not isinstance(error.reason, ssl.SSLCertVerificationError):
                        raise
                else:
                    raise RuntimeError("untrusted certificate unexpectedly accepted")
                if args.seed_issues:
                    with sqlite3.connect(root / "issues.db", timeout=15) as db:
                        db.executemany("INSERT INTO issues(title) VALUES (?)",
                                       ((f"seeded issue {i}",) for i in range(args.seed_issues)))
                load_failures = []
                if steady or peak:
                    harness = Path(__file__).with_name("staging_mixed_load.py").resolve()
                    for rate, duration in ((100, steady), (150, peak)):
                        if not duration:
                            continue
                        phases = [("tls_proxy", [f"https://localhost:{proxy}", "--ca", str(cert)], duration)]
                        if args.diagnostics:
                            direct = duration if args.direct_seconds is None else args.direct_seconds
                            if direct:
                                phases.insert(0, ("direct_http", [f"http://127.0.0.1:{backend}", "--direct-http"], direct))
                            offset = access.stat().st_size
                        for phase, endpoint, seconds in phases:
                            print(json.dumps({"phase": phase, "rate": rate, "duration_seconds": seconds}), flush=True)
                            backend_offset = (root / "server.log").stat().st_size
                            monitor = (ProcessTimings({"llir_server": server, "nginx": nginx})
                                       if args.diagnostics else nullcontext())
                            with monitor:
                                result = subprocess.run([sys.executable, str(harness), "--url", *endpoint,
                                                         "--rate", str(rate), "--seconds", str(seconds)],
                                                        timeout=seconds + 30)
                            if result.returncode:
                                load_failures.append({"phase": phase, "rate": rate, "exit": result.returncode})
                            if args.backend_timing:
                                timings = {}
                                with (root / "server.log").open("rb") as backend_log:
                                    backend_log.seek(backend_offset)
                                    for line in backend_log:
                                        if not line.startswith(b"{"):
                                            continue
                                        try:
                                            request = json.loads(line)
                                        except ValueError:
                                            continue
                                        route, ms = request.get("path"), request.get("latency_ms")
                                        if isinstance(route, str) and isinstance(ms, int):
                                            timings.setdefault(route, []).append(ms)
                                for route, values in sorted(timings.items()):
                                    values.sort()
                                    print(json.dumps({"timing": "llir_handler", "rate": rate, "route": route,
                                                      "samples": len(values), "max_ms": values[-1],
                                                      "p99_ms": values[int((len(values)-1)*.99)]}), flush=True)
                        if not args.diagnostics:
                            continue
                        with access.open("rb") as log_file:
                            log_file.seek(offset)
                            rows = [line.decode().split() for line in log_file]
                        for column, name in enumerate(("proxy_request", "upstream_response")):
                            eligible = [row for row in rows if len(row) == 3 and row[column] != "-"]
                            values = sorted(float(row[column]) * 1000 for row in eligible)
                            if values:
                                print(json.dumps({"timing": name, "rate": rate, "samples": len(values),
                                                  "p50_ms": values[(len(values)-1)//2],
                                                  "p95_ms": values[int((len(values)-1)*.95)],
                                                  "p99_ms": values[int((len(values)-1)*.99)],
                                                  "max_ms": values[-1]}), flush=True)
                                for route in ("/issues", "/api/issues", "/api/healthz", "/metrics", "/static/style.css"):
                                    route_values = sorted(float(row[column]) * 1000 for row in eligible if row[2] == route)
                                    if route_values:
                                        print(json.dumps({"timing": name, "rate": rate, "route": route,
                                                          "samples": len(route_values),
                                                          "p99_ms": route_values[int((len(route_values)-1)*.99)],
                                                          "max_ms": route_values[-1]}), flush=True)
                backup = root / "backup.db"
                snapshot_at = time.monotonic()
                with sqlite3.connect(root / "issues.db") as source, sqlite3.connect(backup) as dest:
                    source.backup(dest)
                outage_at = time.monotonic()
                stop(server)
                try:
                    urllib.request.urlopen(url, context=context, timeout=2)
                except urllib.error.HTTPError as error:
                    if error.code != 502:
                        raise
                else:
                    raise RuntimeError("proxy unexpectedly healthy after service stop")
                print(json.dumps({"event": "outage_verified", "proxy_status": 502}), flush=True)
                verify_local_alert()
                receipts = []
                alert_failures = []
                def alert(state):
                    if not args.alert_format:
                        return
                    try:
                        receipts.append(deliver(incident_id, state, discord=args.alert_format == "discord",
                                                url=webhook_url))
                        print(json.dumps({"event": "alert_accepted", **receipts[-1]}), flush=True)
                    except DeliveryError as error:
                        alert_failures.append(state)
                        print(json.dumps({"event": "alert_error", "state": state, "error": str(error)}), flush=True)
                alert("firing")
                restore = root / "restored.db"
                with sqlite3.connect(backup) as source, sqlite3.connect(restore) as dest:
                    source.backup(dest)
                    integrity = dest.execute("PRAGMA integrity_check").fetchone()[0]
                    issue_count = verify_issue_counter(source)
                    restored_count = verify_issue_counter(dest)
                if integrity != "ok":
                    raise RuntimeError("restore integrity check failed")
                with sqlite3.connect(root / "issues.db") as source, sqlite3.connect(restore) as dest:
                    # The disposable load clients have drained. Compare the application data
                    # in order without materializing both tables in the harness.
                    query = "SELECT id, title, status FROM issues ORDER BY id"
                    if issue_count != restored_count or any(
                        a != b for a, b in zip_longest(source.execute(query), dest.execute(query))
                    ):
                        raise RuntimeError("restored issue rows differ from the original")
                # Restart against the restored database, preserving the original for rollback.
                server = start_server(binary, "restored.db")
                deadline = time.monotonic() + 15
                while True:
                    try:
                        with urllib.request.urlopen(url, context=context, timeout=2) as response:
                            if response.status == 200:
                                break
                    except (OSError, urllib.error.URLError):
                        if time.monotonic() > deadline:
                            raise
                        time.sleep(0.1)
                restore_seconds = time.monotonic() - outage_at
                verify_metrics(proxy, context, restored_count)
                with sqlite3.connect(root / "issues.db") as original:
                    original_count = verify_issue_counter(original)
                if original_count != restored_count:
                    raise RuntimeError("original and restored issue counts differ")
                rollback_at = time.monotonic()
                stop(server)
                server = start_server(rollback, "issues.db")
                deadline = time.monotonic() + 15
                while True:
                    try:
                        with urllib.request.urlopen(url, context=context, timeout=2) as response:
                            if response.status == 200:
                                break
                    except (OSError, urllib.error.URLError):
                        if time.monotonic() > deadline:
                            raise
                        time.sleep(0.1)
                rollback_seconds = time.monotonic() - rollback_at
                verify_metrics(proxy, context, original_count)
                css = root / "public" / "style.css"
                if css.is_file():
                    with urllib.request.urlopen(f"https://localhost:{proxy}/static/style.css", context=context,
                                                timeout=3) as response:
                        payload = response.read(65536)
                    if payload != css.read_bytes():
                        raise RuntimeError("rollback verification failed at /static/style.css")
                alert("resolved")
                print(json.dumps({"tls_verified": True, "untrusted_rejected": True,
                                  "backup_integrity": integrity, "restore_restart": True,
                                  "restored_issue_count": restored_count,
                                  "backup_age_seconds": outage_at - snapshot_at,
                                  "restore_seconds": restore_seconds, "rollback_seconds": rollback_seconds,
                                  "rollback_distinct_binary": candidate_digest != rollback_digest,
                                  "alert_delivered": len(receipts) == 2, "alert_failures": alert_failures,
                                  "local_alert": True, "rollback_restart": True,
                                  "health_bytes": len(body), "scope": "loopback only",
                                  "load_failures": load_failures}))
                if load_failures or alert_failures:
                    raise SystemExit(1)
            finally:
                stop(nginx)
                stop(server)


if __name__ == "__main__":
    main()
