"""Bounded open-loop load for the isolated issue-tracker TLS staging endpoint.

Requires a trusted staging certificate. Uses synthetic issue titles and creates
database rows. Run only against disposable staging.
"""
import argparse
import concurrent.futures
import http.client
import json
import re
import ssl
import threading
import time
from urllib.parse import urlencode, urlsplit


STATIC_BODY = b"/* LLIR issue tracker staging fixture */\nbody { color: #243247; background: #fff; }\n"
STATIC_PATH = "/static/style.css"


def valid_read(path, body):
    if not body or len(body) > 1048576:
        return False
    if path == STATIC_PATH:
        return body in (STATIC_BODY, STATIC_BODY.replace(b"\n", b"\r\n"))
    if path == "/metrics":
        return bool(re.search(rb"^issue_tracker_total [0-9]+\r?$", body, re.M))
    try:
        data = json.loads(body)
    except (ValueError, RecursionError):
        return False
    if not isinstance(data, dict) or data.get("ok") != 1:
        return False
    if path == "/api/healthz":
        return data.get("db") == "ok" and data.get("service") == "llir-issue-tracker"
    issues = data.get("issues")
    return isinstance(issues, list) and data.get("count") == len(issues) <= 50


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--url", required=True)
    parser.add_argument("--ca", help="trusted staging CA bundle (HTTPS only)")
    parser.add_argument("--rate", type=int, default=100)
    parser.add_argument("--seconds", type=int, default=30)
    parser.add_argument("--direct-http", action="store_true", help="allow direct loopback backend diagnostics")
    args = parser.parse_args()
    url = urlsplit(args.url)
    if url.hostname not in ("localhost", "127.0.0.1") or url.scheme != ("http" if args.direct_http else "https"):
        parser.error("use loopback HTTPS or explicitly select loopback HTTP diagnostics")
    if not 1 <= args.rate <= 150 or not 1 <= args.seconds <= 1800:
        parser.error("rate must be 1..150 and duration 1..1800 seconds")
    context = None if args.direct_http else ssl.create_default_context(cafile=args.ca)
    local = threading.local()
    connections = set()
    connection_lock = threading.Lock()

    def request(method, path, body=None, headers=None):
        conn = getattr(local, "connection", None)
        if conn is None:
            conn = (http.client.HTTPConnection(url.hostname, url.port, timeout=5) if args.direct_http else
                    http.client.HTTPSConnection(url.hostname, url.port, context=context, timeout=5))
            local.connection = conn
            with connection_lock:
                connections.add(conn)
        try:
            conn.request(method, path, body=body, headers=headers or {})
            response = conn.getresponse()
            body = response.read(1048577)
            if len(body) > 1048576:
                conn.close()
                with connection_lock:
                    connections.discard(conn)
                local.connection = None
            return response.status, dict(response.getheaders()), body
        except (OSError, http.client.HTTPException):
            conn.close()
            with connection_lock:
                connections.discard(conn)
            local.connection = None
            raise

    status, headers, page = request("GET", "/")
    cookie = headers.get("Set-Cookie", headers.get("set-cookie", "")).split(";", 1)[0]
    token = re.search(rb'name="csrf" value="([^"]+)"', page)
    if status != 200 or not cookie or not token:
        raise RuntimeError("could not establish staging CSRF session")

    def sample(i, scheduled):
        start = time.monotonic()
        try:
            mode = i % 10
            path = "/issues"
            if mode < 2:
                body = urlencode({"csrf": token.group(1).decode(), "title": f"probe {i}"})
                code, _, reply = request("POST", "/issues", body,
                                      {"Cookie": cookie, "Content-Type": "application/x-www-form-urlencoded"})
                valid = code == 302 and len(reply) <= 1048576
            else:
                path = ("/api/issues" if mode < 4 else "/api/healthz" if mode < 6
                        else "/metrics" if mode < 8 else STATIC_PATH)
                code, _, body = request("GET", path)
                valid = code == 200 and valid_read(path, body)
            return (time.monotonic() - scheduled) * 1000, valid, (start - scheduled) * 1000, path
        except (OSError, http.client.HTTPException):
            return (time.monotonic() - scheduled) * 1000, False, (start - scheduled) * 1000, path

    results = []
    pending = {}
    dropped = 0
    drop_examples = []
    begin = time.monotonic()
    cpu_begin = time.process_time()
    next_progress = 60
    with concurrent.futures.ThreadPoolExecutor(max_workers=16) as pool:
        for i in range(args.rate * args.seconds):
            scheduled = begin + i / args.rate
            delay = scheduled - time.monotonic()
            if delay > 0:
                time.sleep(delay)
            done = {f for f in pending if f.done()}
            results.extend(f.result() for f in done)
            for future in done:
                del pending[future]
            if len(pending) >= 16:
                dropped += 1
                if len(drop_examples) < 100:
                    now = time.monotonic()
                    drop_examples.append({
                        "scheduled_seconds": round(scheduled - begin, 6),
                        "generator_late_ms": round((now - scheduled) * 1000, 3),
                        "oldest_in_flight_ms": round((now - min(pending.values())) * 1000, 3),
                        "in_flight": len(pending),
                    })
            else:
                pending[pool.submit(sample, i, scheduled)] = scheduled
            elapsed = time.monotonic() - begin
            if elapsed >= next_progress:
                print(json.dumps({"event": "load_progress", "seconds": round(elapsed, 2),
                                  "scheduled": i + 1, "completed_so_far": len(results),
                                  "dropped_so_far": dropped}), flush=True)
                next_progress += 60
        results.extend(f.result() for f in pending)
    for conn in connections:
        conn.close()
    lat = sorted(x[0] for x in results)
    lag = sorted(x[2] for x in results)
    service = sorted(x[0] - x[2] for x in results)
    def quantile(values, p):
        return values[int((len(values) - 1) * p)] if values else None
    def percentile(p):
        return lat[min(len(lat) - 1, int((len(lat) - 1) * p))] if lat else None
    errors = sum(not x[1] for x in results)
    routes = {}
    for path in sorted({x[3] for x in results}):
        subset = [x for x in results if x[3] == path]
        routes[path] = dict(completed=len(subset), errors=sum(not x[1] for x in subset),
                            request_p99_ms=quantile(sorted(x[0] - x[2] for x in subset), .99))
    print(json.dumps({"offered": args.rate * args.seconds, "completed": len(results),
                      "errors": errors, "dropped": dropped, "routes": routes,
                      "drop_examples": drop_examples,
                      "p50_ms": percentile(.50), "p95_ms": percentile(.95),
                      "p99_ms": percentile(.99), "route_mix": "20% writes, 20% API, 20% health, 20% metrics, 20% static",
                      "scheduler_lag_p99_ms": quantile(lag, .99),
                      "request_p99_ms": quantile(service, .99),
                      "generator_cpu_seconds": time.process_time() - cpu_begin,
                      "scope": "issue tracker direct loopback HTTP" if args.direct_http else "issue tracker loopback TLS"}, indent=2))
    return int(bool(errors or dropped))


if __name__ == "__main__":
    raise SystemExit(main())
