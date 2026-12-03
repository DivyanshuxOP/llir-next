"""Matched closed-loop Windows HTTP comparison for LLIR, Rust, Go, and Node."""

import argparse
import asyncio
import ctypes
import json
import os
import platform
import random
import re
import subprocess
import sys
import time
import urllib.request
from datetime import datetime, timezone
from pathlib import Path


SCRIPT_DIR = Path(__file__).resolve().parent
REPO_ROOT = SCRIPT_DIR.parents[2]
FIXTURES = SCRIPT_DIR / "fixtures"
BUILD_DIR = REPO_ROOT / "target" / "benchmarks" / "windows"
DB_PLACEHOLDER = BUILD_DIR / "bench.db"
CASES = [
    ("bench_ka", "GET", "/bench", 0),
    ("json_ka", "GET", "/json", 0),
    ("echo_4k_ka", "POST", "/echo", 4096),
]


def server_definitions():
    return [
        ("LLIR IOCP on", [BUILD_DIR / "llir.exe", DB_PLACEHOLDER], {"LLIR_WIN_IOCP": "1", "LLIR_EV_FAST_PATH": "1"}),
        ("LLIR IOCP off", [BUILD_DIR / "llir.exe", DB_PLACEHOLDER], {"LLIR_WIN_IOCP": "0", "LLIR_EV_FAST_PATH": "1"}),
        ("Rust custom pool", [BUILD_DIR / "rust.exe", DB_PLACEHOLDER], {}),
        ("Go net/http", [BUILD_DIR / "go.exe", DB_PLACEHOLDER], {}),
        ("Node node:http", ["node", str(FIXTURES / "server.js"), DB_PLACEHOLDER], {}),
    ]


kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
psapi = ctypes.WinDLL("psapi", use_last_error=True)


class FILETIME(ctypes.Structure):
    _fields_ = [("dwLowDateTime", ctypes.c_uint32), ("dwHighDateTime", ctypes.c_uint32)]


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


kernel32.GetCurrentProcess.restype = ctypes.c_void_p
kernel32.SetProcessAffinityMask.argtypes = [ctypes.c_void_p, ctypes.c_size_t]
kernel32.SetProcessAffinityMask.restype = ctypes.c_int
kernel32.OpenProcess.argtypes = [ctypes.c_ulong, ctypes.c_int, ctypes.c_ulong]
kernel32.OpenProcess.restype = ctypes.c_void_p
kernel32.GetProcessTimes.argtypes = [
    ctypes.c_void_p,
    ctypes.POINTER(FILETIME),
    ctypes.POINTER(FILETIME),
    ctypes.POINTER(FILETIME),
    ctypes.POINTER(FILETIME),
]
kernel32.GetProcessTimes.restype = ctypes.c_int
kernel32.CloseHandle.argtypes = [ctypes.c_void_p]
psapi.GetProcessMemoryInfo.argtypes = [ctypes.c_void_p, ctypes.POINTER(PROCESS_MEMORY_COUNTERS), ctypes.c_uint32]
psapi.GetProcessMemoryInfo.restype = ctypes.c_int


def filetime_seconds(value):
    ticks = (value.dwHighDateTime << 32) | value.dwLowDateTime
    return ticks / 10_000_000.0


def process_cpu_seconds(pid=None):
    if pid is None:
        handle = kernel32.GetCurrentProcess()
        close_handle = False
    else:
        handle = kernel32.OpenProcess(0x1000, False, pid)  # PROCESS_QUERY_LIMITED_INFORMATION
        close_handle = True
    if not handle:
        raise OSError(ctypes.get_last_error(), f"OpenProcess failed for pid {pid}")
    try:
        created, exited, kernel, user = FILETIME(), FILETIME(), FILETIME(), FILETIME()
        if not kernel32.GetProcessTimes(handle, ctypes.byref(created), ctypes.byref(exited), ctypes.byref(kernel), ctypes.byref(user)):
            raise OSError(ctypes.get_last_error(), f"GetProcessTimes failed for pid {pid}")
        return filetime_seconds(kernel) + filetime_seconds(user)
    finally:
        if close_handle:
            kernel32.CloseHandle(handle)


def peak_working_set_mib(pid):
    handle = kernel32.OpenProcess(0x1000, False, pid)
    if not handle:
        raise OSError(ctypes.get_last_error(), f"OpenProcess failed for pid {pid}")
    try:
        counters = PROCESS_MEMORY_COUNTERS()
        counters.cb = ctypes.sizeof(counters)
        if not psapi.GetProcessMemoryInfo(handle, ctypes.byref(counters), counters.cb):
            raise OSError(ctypes.get_last_error(), f"GetProcessMemoryInfo failed for pid {pid}")
        return counters.PeakWorkingSetSize / (1024.0 * 1024.0)
    finally:
        kernel32.CloseHandle(handle)


def set_server_affinity(pid, mask):
    handle = kernel32.OpenProcess(0x0200, False, pid)  # PROCESS_SET_INFORMATION
    if not handle:
        raise OSError(ctypes.get_last_error(), f"OpenProcess failed for pid {pid}")
    try:
        if not kernel32.SetProcessAffinityMask(handle, mask):
            raise OSError(ctypes.get_last_error(), f"SetProcessAffinityMask failed for pid {pid}")
    finally:
        kernel32.CloseHandle(handle)


def time_wait_count():
    result = subprocess.run(["netstat", "-an"], check=True, capture_output=True, text=True, errors="replace")
    return sum(bool(re.search(r"\bTIME_WAIT\b", line, re.IGNORECASE)) for line in result.stdout.splitlines())


def command_version(command):
    try:
        result = subprocess.run(command, check=True, capture_output=True, text=True, errors="replace", timeout=10)
        return (result.stdout or result.stderr).strip().splitlines()[0]
    except (OSError, subprocess.SubprocessError, IndexError):
        return "unavailable"


def runtime_versions():
    llirc = REPO_ROOT / "target" / "release" / "llirc.exe"
    rustc = command_version(["rustc", "--version"])
    node = command_version(["node", "--version"])
    go = command_version(["go", "version"])
    if go == "unavailable":
        go = command_version(["wsl.exe", "-e", "bash", "-lc", "go version"])
    return {
        "llirc": command_version([str(llirc), "--version"]) if llirc.exists() else "missing; run build.ps1",
        "rustc": rustc,
        "go": go,
        "node": node,
        "python": platform.python_version(),
    }


def smoke(port):
    def request(path, method="GET", body=None):
        req = urllib.request.Request(
            f"http://127.0.0.1:{port}{path}",
            data=body,
            method=method,
            headers={"X-Request-Id": "compare-id"},
        )
        with urllib.request.urlopen(req, timeout=3) as response:
            assert response.status == 200, (path, response.status)
            assert response.headers.get("X-Request-Id") == "compare-id", path
            return response.read()

    assert request("/bench") == b"ok"
    assert json.loads(request("/json")) == {"ok": 1, "n": 42, "items": ["alpha", "beta", "gamma"]}
    body = b"x" * 4096
    assert request("/echo", "POST", body) == body


def expected_body(path):
    if path == "/bench":
        return b"ok"
    if path == "/json":
        return {"ok": 1, "n": 42, "items": ["alpha", "beta", "gamma"]}
    return b"x" * 4096


def make_request(method, path, body_len):
    body = b"x" * body_len
    headers = (
        f"{method} {path} HTTP/1.1\r\nHost: localhost\r\n"
        f"X-Request-Id: compare-id\r\nContent-Length: {body_len}\r\n"
        "Connection: keep-alive\r\n\r\n"
    ).encode("ascii")
    return headers + body


async def read_response(reader, path):
    header = await reader.readuntil(b"\r\n\r\n")
    lines = header[:-4].split(b"\r\n")
    status = int(lines[0].split()[1])
    fields = {}
    for line in lines[1:]:
        if b":" in line:
            key, value = line.split(b":", 1)
            fields[key.strip().lower()] = value.strip()
    if status != 200 or fields.get(b"x-request-id") != b"compare-id":
        raise ValueError(f"bad response status/id: {status}/{fields.get(b'x-request-id')}")
    body = await reader.readexactly(int(fields[b"content-length"]))
    expected = expected_body(path)
    if path == "/json":
        if json.loads(body) != expected:
            raise ValueError("JSON response body mismatch")
    elif body != expected:
        raise ValueError(f"response body mismatch for {path}")
    return fields.get(b"connection", b"").lower() == b"close"


async def score(port, method, path, body_len, clients, source_count, seconds):
    request = make_request(method, path, body_len)
    stop_at = asyncio.Event()
    latencies = []
    errors = {"connect": 0, "exchange": 0}
    sources = [f"127.0.0.{i}" for i in range(2, 2 + source_count)]

    async def client(index):
        reader = writer = None
        try:
            while not stop_at.is_set():
                try:
                    if writer is None:
                        reader, writer = await asyncio.wait_for(
                            asyncio.open_connection(
                                "127.0.0.1", port,
                                local_addr=(sources[index % len(sources)], 0),
                            ),
                            1.0,
                        )
                    started = time.perf_counter()
                    writer.write(request)
                    await writer.drain()
                    server_close = await asyncio.wait_for(read_response(reader, path), 1.0)
                    latencies.append((time.perf_counter() - started) * 1000.0)
                    if server_close:
                        writer.close()
                        try:
                            await writer.wait_closed()
                        except OSError:
                            pass
                        reader = writer = None
                except asyncio.CancelledError:
                    raise
                except (OSError, asyncio.TimeoutError, ValueError, KeyError, asyncio.IncompleteReadError):
                    errors["exchange" if writer is not None else "connect"] += 1
                    if writer is not None:
                        writer.close()
                        try:
                            await writer.wait_closed()
                        except OSError:
                            pass
                    reader = writer = None
                    await asyncio.sleep(0)
        finally:
            if writer is not None:
                writer.close()
                try:
                    await writer.wait_closed()
                except OSError:
                    pass

    tasks = [asyncio.create_task(client(i)) for i in range(clients)]
    await asyncio.sleep(0.25)
    started = time.perf_counter()
    deadline = started + seconds
    while time.perf_counter() < deadline:
        await asyncio.sleep(min(0.01, deadline - time.perf_counter()))
    stop_at.set()
    await asyncio.gather(*tasks)
    elapsed = time.perf_counter() - started
    latencies.sort()

    def percentile(p):
        if not latencies:
            return None
        return round(latencies[min(len(latencies) - 1, int((len(latencies) - 1) * p))], 3)

    return {
        "rps": round(len(latencies) / elapsed, 1),
        "n": len(latencies),
        "p50_ms": percentile(0.50),
        "p95_ms": percentile(0.95),
        "p99_ms": percentile(0.99),
        "errors": errors,
        "elapsed_s": round(elapsed, 3),
    }


async def run_sample(run_idx, case, server, port, args):
    name, command, extra_env = server
    env = os.environ.copy()
    env.update(extra_env)
    env.pop("LLIR_LEGACY_SERVE", None)
    process = subprocess.Popen(command + [str(port)], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        set_server_affinity(process.pid, args.server_mask)
        deadline = time.monotonic() + 8
        while time.monotonic() < deadline:
            if process.poll() is not None:
                raise RuntimeError(f"{name} exited during startup")
            try:
                smoke(port)
                break
            except (OSError, AssertionError, ValueError, json.JSONDecodeError):
                time.sleep(0.05)
        else:
            raise RuntimeError(f"{name} did not become ready")

        case_name, method, path, body_len = case
        server_cpu_before = process_cpu_seconds(process.pid)
        client_cpu_before = process_cpu_seconds()
        tw_before = time_wait_count()
        timing = await score(port, method, path, body_len, args.clients, args.source_count, args.seconds)
        client_cpu_after = process_cpu_seconds()
        server_cpu_after = process_cpu_seconds(process.pid)
        peak_rss = peak_working_set_mib(process.pid)
        tw_after = time_wait_count()
        timing.update(
            run=run_idx + 1,
            case=case_name,
            server=name,
            cpu_cores=round((server_cpu_after - server_cpu_before) / timing["elapsed_s"], 2),
            client_cpu_cores=round((client_cpu_after - client_cpu_before) / timing["elapsed_s"], 2),
            peak_rss_mib=round(peak_rss, 2),
            time_wait_before=tw_before,
            time_wait_after=tw_after,
        )
        return timing
    finally:
        process.terminate()
        try:
            process.wait(timeout=5)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait()


def parse_args():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--rounds", type=int, default=5)
    parser.add_argument("--seconds", type=float, default=2.0)
    parser.add_argument("--clients", type=int, default=32)
    parser.add_argument("--source-count", type=int, default=16)
    parser.add_argument("--server-mask", type=lambda s: int(s, 0), default=0x3)
    parser.add_argument("--client-mask", type=lambda s: int(s, 0), default=0xC)
    parser.add_argument("--base-port", type=int, default=18200)
    parser.add_argument("--retries", type=int, default=1, help="Retries after a sample with client errors")
    parser.add_argument("--output", type=Path, help="New JSON output path; defaults to target/benchmarks/windows/")
    args = parser.parse_args()
    if args.rounds < 1 or args.seconds <= 0 or args.clients < 1:
        parser.error("rounds, seconds, and clients must be positive")
    if not 1 <= args.source_count <= 250:
        parser.error("source-count must be from 1 through 250")
    if args.retries < 0:
        parser.error("retries cannot be negative")
    if not args.server_mask or not args.client_mask or args.server_mask & args.client_mask:
        parser.error("server and client CPU masks must be non-zero and disjoint")
    cpu_count = os.cpu_count() or 0
    if args.server_mask.bit_length() > cpu_count or args.client_mask.bit_length() > cpu_count:
        parser.error(f"CPU mask references a CPU beyond os.cpu_count()={cpu_count}")
    samples = args.rounds * len(CASES) * len(server_definitions())
    if args.base_port < 1024 or args.base_port + samples > 65535:
        parser.error("base-port range must remain between 1024 and 65535")
    return args


def median(values):
    ordered = sorted(values)
    return ordered[len(ordered) // 2]


async def main():
    args = parse_args()
    if os.name != "nt":
        raise RuntimeError("This benchmark uses Windows IOCP and Windows process affinity; run it in PowerShell on Windows.")
    for _, command, _ in server_definitions():
        executable = Path(command[0]) if isinstance(command[0], Path) else None
        if executable is not None and not executable.exists():
            raise FileNotFoundError(f"Missing {executable}; run benchmarks/http/windows/build.ps1 first")
    if not kernel32.SetProcessAffinityMask(kernel32.GetCurrentProcess(), args.client_mask):
        raise OSError(ctypes.get_last_error(), "Could not set client CPU affinity")

    versions = runtime_versions()
    timestamp = datetime.now(timezone.utc).strftime("%Y%m%dT%H%M%SZ")
    output = args.output or (BUILD_DIR / f"results-{timestamp}.json")
    if not output.is_absolute():
        output = REPO_ROOT / output
    output.parent.mkdir(parents=True, exist_ok=True)
    if output.exists():
        raise FileExistsError(f"Refusing to mix with existing results: {output}")
    summary_path = output.with_name(output.stem + "-summary.json")
    if summary_path.exists():
        raise FileExistsError(f"Summary path already exists: {summary_path}")

    servers = server_definitions()
    metadata = {
        "started_utc": datetime.now(timezone.utc).isoformat(),
        "platform": platform.platform(),
        "processor": platform.processor(),
        "cpu_count": os.cpu_count(),
        "client_model": "closed-loop asyncio; one request in flight per task",
        "rounds": args.rounds,
        "seconds_per_sample": args.seconds,
        "client_tasks": args.clients,
        "source_addresses": [f"127.0.0.{i}" for i in range(2, 2 + args.source_count)],
        "server_affinity_mask": hex(args.server_mask),
        "client_affinity_mask": hex(args.client_mask),
        "base_port": args.base_port,
        "versions": versions,
    }
    results = []
    sample_idx = 0
    for run_idx in range(args.rounds):
        for case_idx, case in enumerate(CASES):
            order = [0, 1] if (run_idx + case_idx) % 2 == 0 else [1, 0]
            competitors = [2, 3, 4]
            random.Random(100 + run_idx * 7 + case_idx).shuffle(competitors)
            order.extend(competitors)
            for server_idx in order:
                last_result = None
                for attempt in range(args.retries + 1):
                    port = args.base_port + sample_idx
                    result = await run_sample(run_idx, case, servers[server_idx], port, args)
                    sample_idx += 1
                    errors = sum(result["errors"].values())
                    if errors == 0:
                        result["retry_count"] = attempt
                        result["failed_attempts"] = last_result
                        results.append(result)
                        print(json.dumps(result), flush=True)
                        break
                    last_result = {"errors": result["errors"], "port": port}
                    print(f"Retrying {result['server']} {result['case']}: client errors {result['errors']}", flush=True)
                else:
                    raise RuntimeError(f"No clean sample for {servers[server_idx][0]} {case[0]} after {args.retries + 1} attempts")
                payload = {"metadata": metadata, "results": results}
                output.write_text(json.dumps(payload, indent=2), encoding="utf-8")

    summary = []
    for case_name, *_ in CASES:
        for server_name, *_ in servers:
            rows = [r for r in results if r["case"] == case_name and r["server"] == server_name]
            summary.append({
                "case": case_name,
                "server": server_name,
                "samples": len(rows),
                "rps_median": round(median([r["rps"] for r in rows]), 1),
                "p95_ms_median": round(median([r["p95_ms"] for r in rows]), 3),
                "p99_ms_median": round(median([r["p99_ms"] for r in rows]), 3),
                "server_cpu_cores_median": round(median([r["cpu_cores"] for r in rows]), 2),
                "client_cpu_cores_median": round(median([r["client_cpu_cores"] for r in rows]), 2),
                "peak_rss_mib_max": max(r["peak_rss_mib"] for r in rows),
            })
    summary_path.write_text(json.dumps({"metadata": metadata, "summary": summary}, indent=2), encoding="utf-8")
    print(f"Saved raw samples: {output}")
    print(f"Saved medians: {summary_path}")


if __name__ == "__main__":
    asyncio.run(main())
