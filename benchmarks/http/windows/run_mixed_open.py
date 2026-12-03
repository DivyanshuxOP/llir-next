"""Bounded Windows open-loop benchmark with a Go load generator."""

import argparse
import json
import os
import random
import subprocess
import time
from datetime import datetime, timezone
from pathlib import Path
from urllib.request import Request, urlopen

import run as common


def parse_args():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--rates", default="1000,3000,6000", help="Comma-separated offered requests/second")
    parser.add_argument("--rounds", type=int, default=3)
    parser.add_argument("--seconds", type=float, default=5.0)
    parser.add_argument("--max-inflight", type=int, default=512, help="Maximum simultaneous requests; excess arrivals are dropped")
    parser.add_argument("--request-timeout", default="2s", help="Go duration, for example 2s")
    parser.add_argument("--drain-timeout", default="5s", help="Go duration, for example 5s")
    parser.add_argument("--server-mask", type=lambda value: int(value, 0), default=0x3)
    parser.add_argument("--client-mask", type=lambda value: int(value, 0), default=0xFC)
    parser.add_argument("--source-count", type=int, default=16)
    parser.add_argument("--llir-workers", type=int, help="LLIR blocking workers (1..64; defaults to 16)")
    parser.add_argument("--llir-only", action="store_true", help="Benchmark only LLIR IOCP on/off fixtures")
    parser.add_argument("--base-port", type=int, default=19000)
    parser.add_argument("--output", type=Path, help="New JSON output path; defaults under target/benchmarks/windows")
    args = parser.parse_args()
    try:
        args.rates = [int(item.strip()) for item in args.rates.split(",")]
    except ValueError:
        parser.error("rates must be comma-separated positive integers")
    if not args.rates or any(rate <= 0 for rate in args.rates):
        parser.error("rates must contain positive integers")
    if args.rounds < 1 or args.seconds <= 0 or args.max_inflight < 1:
        parser.error("rounds, seconds, and max-inflight must be positive")
    if not 1 <= args.source_count <= 250:
        parser.error("source-count must be from 1 through 250")
    if args.llir_workers is not None and not 1 <= args.llir_workers <= 64:
        parser.error("llir-workers must be from 1 through 64")
    if not args.server_mask or not args.client_mask or args.server_mask & args.client_mask:
        parser.error("server and client CPU masks must be non-zero and disjoint")
    cpu_count = os.cpu_count() or 0
    if args.server_mask.bit_length() > cpu_count or args.client_mask.bit_length() > cpu_count:
        parser.error(f"CPU mask references a CPU beyond os.cpu_count()={cpu_count}")
    samples = args.rounds * len(args.rates) * len(common.server_definitions())
    if args.base_port < 1024 or args.base_port + samples > 65535:
        parser.error("base-port range must remain between 1024 and 65535")
    return args


def smoke(port):
    for path, expected in (("/bench", b"ok"), ("/slow", b"slow")):
        request = Request(
            f"http://127.0.0.1:{port}{path}",
            headers={"X-Request-Id": f"smoke-{path[1:]}"},
        )
        with urlopen(request, timeout=3) as response:
            if response.status != 200 or response.headers.get("X-Request-Id") != f"smoke-{path[1:]}" or response.read() != expected:
                raise ValueError(f"smoke check failed for {path}")


def run_sample(round_idx, rate, server, port, args):
    name, command, extra_env = server
    env = os.environ.copy()
    env.update(extra_env)
    if name.startswith("LLIR") and args.llir_workers is not None:
        env["LLIR_SERVE_WORKERS"] = str(args.llir_workers)
    env.pop("LLIR_LEGACY_SERVE", None)
    server_proc = subprocess.Popen(command + [str(port)], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    client_proc = None
    try:
        common.set_server_affinity(server_proc.pid, args.server_mask)
        deadline = time.monotonic() + 8
        while time.monotonic() < deadline:
            if server_proc.poll() is not None:
                raise RuntimeError(f"{name} exited during startup")
            try:
                smoke(port)
                break
            except (OSError, ValueError):
                time.sleep(0.05)
        else:
            raise RuntimeError(f"{name} did not become ready")

        loadgen = common.BUILD_DIR / "loadgen.exe"
        client_cmd = [
            str(loadgen), "-rate", str(rate), "-seconds", str(args.seconds),
            "-timeout", args.request_timeout, "-drain-timeout", args.drain_timeout,
            "-port", str(port), "-source-count", str(args.source_count),
            "-max-inflight", str(args.max_inflight),
        ]
        client_proc = subprocess.Popen(client_cmd, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, bufsize=1)
        common.set_server_affinity(client_proc.pid, args.client_mask)
        server_cpu_before = common.process_cpu_seconds(server_proc.pid)
        client_cpu_before = common.process_cpu_seconds(client_proc.pid)
        time_wait_before = common.time_wait_count()
        output_line = client_proc.stdout.readline()
        if not output_line:
            stderr = client_proc.stderr.read()
            raise RuntimeError(f"Go load generator exited without results: {stderr.strip()}")
        score = json.loads(output_line)
        client_cpu_after = common.process_cpu_seconds(client_proc.pid)
        client_proc.stdin.write("\n")
        client_proc.stdin.flush()
        client_proc.wait(timeout=5)
        stderr = client_proc.stderr.read()
        if client_proc.returncode != 0:
            raise RuntimeError(f"Go load generator failed: {stderr.strip()}")
        server_cpu_after = common.process_cpu_seconds(server_proc.pid)
        peak_rss = common.peak_working_set_mib(server_proc.pid)
        time_wait_after = common.time_wait_count()
        duration = score["generation_elapsed_s"] + score["drain_elapsed_s"]
        score.update(
            round=round_idx + 1,
            server=name,
            server_cpu_cores=round((server_cpu_after - server_cpu_before) / max(duration, 0.001), 2),
            client_cpu_cores=round((client_cpu_after - client_cpu_before) / max(duration, 0.001), 2),
            peak_rss_mib=round(peak_rss, 2),
            time_wait_before=time_wait_before,
            time_wait_after=time_wait_after,
        )
        return score
    finally:
        if client_proc is not None and client_proc.poll() is None:
            client_proc.kill()
            client_proc.wait()
        server_proc.terminate()
        try:
            server_proc.wait(timeout=5)
        except subprocess.TimeoutExpired:
            server_proc.kill()
            server_proc.wait()


def median_or_none(values):
    values = [value for value in values if value is not None]
    return common.median(values) if values else None


def main():
    args = parse_args()
    if os.name != "nt":
        raise RuntimeError("Run this benchmark in PowerShell on Windows.")
    for _, command, _ in common.server_definitions():
        executable = Path(command[0]) if isinstance(command[0], Path) else None
        if executable is not None and not executable.exists():
            raise FileNotFoundError(f"Missing {executable}; run benchmarks/http/windows/build.ps1 first")
    loadgen = common.BUILD_DIR / "loadgen.exe"
    if not loadgen.exists():
        raise FileNotFoundError(f"Missing {loadgen}; run benchmarks/http/windows/build.ps1 first")

    timestamp = datetime.now(timezone.utc).strftime("%Y%m%dT%H%M%SZ")
    output = args.output or (common.BUILD_DIR / f"mixed-open-{timestamp}.json")
    if not output.is_absolute():
        output = common.REPO_ROOT / output
    output.parent.mkdir(parents=True, exist_ok=True)
    summary_path = output.with_name(output.stem + "-summary.json")
    if output.exists() or summary_path.exists():
        raise FileExistsError(f"Refusing to overwrite existing benchmark output: {output}")

    servers = common.server_definitions()
    if args.llir_only:
        servers = [server for server in servers if server[0].startswith("LLIR")]
    metadata = {
        "started_utc": datetime.now(timezone.utc).isoformat(),
        "platform": common.platform.platform(),
        "processor": common.platform.processor(),
        "cpu_count": os.cpu_count(),
        "workload": "open-loop 80% /bench + 20% /slow (20ms handler delay)",
        "load_generator": "Go net/http with bounded in-flight requests and persistent connections",
        "max_inflight": args.max_inflight,
        "rounds": args.rounds,
        "seconds_per_sample": args.seconds,
        "rates_rps": args.rates,
        "request_timeout": args.request_timeout,
        "drain_timeout": args.drain_timeout,
        "server_affinity_mask": hex(args.server_mask),
        "client_affinity_mask": hex(args.client_mask),
        "source_count": args.source_count,
        "llir_serve_workers": args.llir_workers or 16,
        "versions": common.runtime_versions(),
    }
    results = []
    sample_idx = 0
    for round_idx in range(args.rounds):
        for rate in args.rates:
            order = list(range(len(servers)))
            random.Random(1000 + round_idx * 31 + rate).shuffle(order)
            for server_idx in order:
                result = run_sample(round_idx, rate, servers[server_idx], args.base_port + sample_idx, args)
                sample_idx += 1
                result["rate_rps"] = rate
                results.append(result)
                output.write_text(json.dumps({"metadata": metadata, "results": results}, indent=2), encoding="utf-8")
                print(json.dumps(result), flush=True)

    summary = []
    for rate in args.rates:
        for server_name, *_ in servers:
            rows = [row for row in results if row["rate_rps"] == rate and row["server"] == server_name]
            for route in ("fast", "slow"):
                summary.append({
                    "rate_rps": rate,
                    "server": server_name,
                    "route_class": route,
                    "samples": len(rows),
                    "completed_rps_median": median_or_none([row[route]["completed_rps"] for row in rows]),
                    "latency_ms_p95_median": median_or_none([row[route]["latency_ms_p95"] for row in rows]),
                    "latency_ms_p99_median": median_or_none([row[route]["latency_ms_p99"] for row in rows]),
                    "server_cpu_cores_median": median_or_none([row["server_cpu_cores"] for row in rows]),
                    "client_cpu_cores_median": median_or_none([row["client_cpu_cores"] for row in rows]),
                    "peak_rss_mib_max": max(row["peak_rss_mib"] for row in rows),
                    "queue_dropped_median": common.median([row["queue_dropped"] for row in rows]),
                    "uncompleted_median": common.median([row["uncompleted_at_end"] for row in rows]),
                })
    summary_path.write_text(json.dumps({"metadata": metadata, "summary": summary}, indent=2), encoding="utf-8")
    print(f"Saved raw samples: {output}")
    print(f"Saved medians: {summary_path}")


if __name__ == "__main__":
    main()
