#!/usr/bin/env python3
"""Exercise short-lived HTTP connections and sample server RSS/handle counts.

Start an LLIR server separately, then pass its PID and address. Uses only the
Python standard library; supports Linux /proc and Windows process APIs.
"""

from __future__ import annotations

import argparse
from concurrent.futures import ThreadPoolExecutor, as_completed
import ctypes
import os
import random
import socket
import sys
import threading
import time
from ctypes import wintypes


class ProcessSampler:
    def __init__(self, pid: int) -> None:
        self.pid = pid
        self.handle = None
        if os.name == "nt":
            kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
            psapi = ctypes.WinDLL("psapi", use_last_error=True)

            class ProcessMemoryCounters(ctypes.Structure):
                _fields_ = [
                    ("cb", wintypes.DWORD),
                    ("PageFaultCount", wintypes.DWORD),
                    ("PeakWorkingSetSize", ctypes.c_size_t),
                    ("WorkingSetSize", ctypes.c_size_t),
                    ("QuotaPeakPagedPoolUsage", ctypes.c_size_t),
                    ("QuotaPagedPoolUsage", ctypes.c_size_t),
                    ("QuotaPeakNonPagedPoolUsage", ctypes.c_size_t),
                    ("QuotaNonPagedPoolUsage", ctypes.c_size_t),
                    ("PagefileUsage", ctypes.c_size_t),
                    ("PeakPagefileUsage", ctypes.c_size_t),
                ]

            kernel32.OpenProcess.argtypes = [wintypes.DWORD, wintypes.BOOL, wintypes.DWORD]
            kernel32.OpenProcess.restype = wintypes.HANDLE
            kernel32.CloseHandle.argtypes = [wintypes.HANDLE]
            kernel32.GetProcessHandleCount.argtypes = [wintypes.HANDLE, ctypes.POINTER(wintypes.DWORD)]
            kernel32.GetProcessHandleCount.restype = wintypes.BOOL
            kernel32.GetProcessTimes.argtypes = [
                wintypes.HANDLE,
                ctypes.POINTER(wintypes.FILETIME),
                ctypes.POINTER(wintypes.FILETIME),
                ctypes.POINTER(wintypes.FILETIME),
                ctypes.POINTER(wintypes.FILETIME),
            ]
            kernel32.GetProcessTimes.restype = wintypes.BOOL
            psapi.GetProcessMemoryInfo.argtypes = [
                wintypes.HANDLE,
                ctypes.POINTER(ProcessMemoryCounters),
                wintypes.DWORD,
            ]
            psapi.GetProcessMemoryInfo.restype = wintypes.BOOL
            self.kernel32 = kernel32
            self.psapi = psapi
            self.memory_counters = ProcessMemoryCounters
            self.handle = kernel32.OpenProcess(0x0410, False, pid)  # QUERY_INFORMATION | VM_READ
            if not self.handle:
                raise OSError(ctypes.get_last_error(), f"OpenProcess({pid}) failed")

    def sample(self) -> tuple[int, int]:
        if os.name == "nt":
            counters = self.memory_counters()
            counters.cb = ctypes.sizeof(counters)
            if not self.psapi.GetProcessMemoryInfo(
                self.handle, ctypes.byref(counters), counters.cb
            ):
                raise OSError(ctypes.get_last_error(), "GetProcessMemoryInfo failed")
            handles = wintypes.DWORD()
            if not self.kernel32.GetProcessHandleCount(self.handle, ctypes.byref(handles)):
                raise OSError(ctypes.get_last_error(), "GetProcessHandleCount failed")
            return counters.WorkingSetSize, handles.value

        with open(f"/proc/{self.pid}/statm", encoding="ascii") as statm:
            resident_pages = int(statm.read().split()[1])
        rss_bytes = resident_pages * os.sysconf("SC_PAGE_SIZE")
        fd_count = len(os.listdir(f"/proc/{self.pid}/fd"))
        return rss_bytes, fd_count

    def cpu_seconds(self) -> float:
        if os.name == "nt":
            creation = wintypes.FILETIME()
            exit_time = wintypes.FILETIME()
            kernel = wintypes.FILETIME()
            user = wintypes.FILETIME()
            if not self.kernel32.GetProcessTimes(
                self.handle,
                ctypes.byref(creation),
                ctypes.byref(exit_time),
                ctypes.byref(kernel),
                ctypes.byref(user),
            ):
                raise OSError(ctypes.get_last_error(), "GetProcessTimes failed")

            def filetime_seconds(value: wintypes.FILETIME) -> float:
                ticks = (value.dwHighDateTime << 32) | value.dwLowDateTime
                return ticks / 10_000_000.0

            return filetime_seconds(kernel) + filetime_seconds(user)

        with open(f"/proc/{self.pid}/stat", encoding="ascii") as stat_file:
            stat = stat_file.read()
        fields = stat[stat.rfind(")") + 2 :].split()
        user_ticks = int(fields[11])
        system_ticks = int(fields[12])
        return (user_ticks + system_ticks) / os.sysconf("SC_CLK_TCK")

    def close(self) -> None:
        if self.handle:
            self.kernel32.CloseHandle(self.handle)
            self.handle = None


def percentile_ms(samples: list[float], percentile: float) -> float:
    if not samples:
        return 0.0
    ordered = sorted(samples)
    index = max(0, min(len(ordered) - 1, int((len(ordered) - 1) * percentile)))
    return ordered[index] * 1000.0


def request_once(host: str, port: int, timeout: float) -> float:
    started = time.perf_counter()
    with socket.create_connection((host, port), timeout=timeout) as conn:
        conn.settimeout(timeout)
        conn.sendall(b"GET / HTTP/1.1\r\nHost: llir-stress\r\nConnection: close\r\n\r\n")
        response = bytearray()
        while True:
            chunk = conn.recv(4096)
            if not chunk:
                break
            response.extend(chunk)
    elapsed = time.perf_counter() - started
    if not response.startswith(b"HTTP/1.1 200") and not response.startswith(b"HTTP/1.0 200"):
        raise RuntimeError(f"request did not return HTTP 200: {bytes(response[:160])!r}")
    return elapsed


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--pid", type=int, required=True, help="LLIR server process ID")
    parser.add_argument("--host", default="127.0.0.1")
    parser.add_argument("--port", type=int, required=True)
    run_mode = parser.add_mutually_exclusive_group()
    run_mode.add_argument("--requests", type=int, default=None)
    run_mode.add_argument(
        "--duration-seconds",
        type=float,
        default=None,
        help="run until this duration elapses; memory use stays bounded",
    )
    parser.add_argument("--warmup", type=int, default=500)
    parser.add_argument("--batch", type=int, default=250)
    parser.add_argument("--concurrency", type=int, default=1, help="parallel fresh connections (1..256)")
    parser.add_argument("--timeout", type=float, default=5.0)
    parser.add_argument("--sample-interval-seconds", type=float, default=1.0)
    parser.add_argument("--report-interval-seconds", type=float, default=30.0)
    parser.add_argument("--max-latency-samples", type=int, default=100_000)
    parser.add_argument(
        "--max-rss-growth-mib",
        type=float,
        default=None,
        help="optional fail threshold for end RSS minus post-warmup RSS",
    )
    parser.add_argument(
        "--max-handle-growth",
        type=int,
        default=None,
        help="optional fail threshold for end handle/FD count minus post-warmup count",
    )
    args = parser.parse_args()
    if (
        (args.requests is not None and args.requests < 1)
        or args.warmup < 0
        or args.batch < 1
        or not 1 <= args.concurrency <= 256
        or args.timeout <= 0
        or (args.duration_seconds is not None and args.duration_seconds <= 0)
        or args.sample_interval_seconds <= 0
        or args.report_interval_seconds <= 0
        or args.max_latency_samples < 1
    ):
        parser.error(
            "requests/duration/batch/intervals/sample cap must be positive, warmup nonnegative, "
            "concurrency 1..256, timeout positive"
        )

    sampler = ProcessSampler(args.pid)
    latencies: list[float] = []
    latency_rng = random.Random(0x4C4C4952)
    completed_latency_samples = 0
    peak_rss = 0
    peak_handles = 0
    try:
        initial_rss, initial_handles = sampler.sample()
        peak_rss = initial_rss
        peak_handles = initial_handles
        print(f"initial rss_mib={initial_rss / 1048576:.2f} handles_or_fds={initial_handles}", flush=True)

        for _ in range(args.warmup):
            request_once(args.host, args.port, args.timeout)
        baseline_rss, baseline_handles = sampler.sample()
        peak_rss = baseline_rss
        peak_handles = baseline_handles
        print(
            f"post_warmup requests={args.warmup} rss_mib={baseline_rss / 1048576:.2f} "
            f"handles_or_fds={baseline_handles}", flush=True
        )
        baseline_cpu = sampler.cpu_seconds()

        def record_resources(rss: int, handles: int) -> None:
            nonlocal peak_rss, peak_handles
            peak_rss = max(peak_rss, rss)
            peak_handles = max(peak_handles, handles)

        monitor_stop = threading.Event()
        monitor_errors: list[OSError] = []

        def monitor_resources() -> None:
            while not monitor_stop.wait(args.sample_interval_seconds):
                try:
                    rss, handles = sampler.sample()
                    record_resources(rss, handles)
                except OSError as exc:
                    monitor_errors.append(exc)
                    return

        monitor_thread = threading.Thread(target=monitor_resources, name="llir-rss-sampler")
        monitor_thread.start()
        completed = 0
        run_started = time.perf_counter()
        request_limit = args.requests if args.requests is not None else 5000
        deadline = (
            run_started + args.duration_seconds
            if args.duration_seconds is not None
            else None
        )
        last_report = run_started
        try:
            with ThreadPoolExecutor(max_workers=args.concurrency) as executor:
                while (
                    (deadline is not None and time.perf_counter() < deadline)
                    or (deadline is None and completed < request_limit)
                ):
                    count = (
                        args.batch
                        if deadline is not None
                        else min(args.batch, request_limit - completed)
                    )
                    if args.concurrency == 1:
                        batch_latencies = []
                        for _ in range(count):
                            if deadline is not None and time.perf_counter() >= deadline:
                                break
                            batch_latencies.append(request_once(args.host, args.port, args.timeout))
                    else:
                        futures = [
                            executor.submit(request_once, args.host, args.port, args.timeout)
                            for _ in range(count)
                        ]
                        batch_latencies = [future.result() for future in as_completed(futures)]
                    if not batch_latencies:
                        break
                    for latency in batch_latencies:
                        completed_latency_samples += 1
                        if len(latencies) < args.max_latency_samples:
                            latencies.append(latency)
                        else:
                            replacement = latency_rng.randrange(completed_latency_samples)
                            if replacement < args.max_latency_samples:
                                latencies[replacement] = latency
                    completed += len(batch_latencies)
                    rss, handles = sampler.sample()
                    record_resources(rss, handles)
                    now = time.perf_counter()
                    if now - last_report >= args.report_interval_seconds:
                        print(
                            f"elapsed_seconds={now - run_started:.1f} requests={completed} "
                            f"rss_mib={rss / 1048576:.2f} handles_or_fds={handles}", flush=True
                        )
                        last_report = now
        finally:
            monitor_stop.set()
            monitor_thread.join()
        if monitor_errors:
            raise monitor_errors[0]

        final_rss, final_handles = sampler.sample()
        record_resources(final_rss, final_handles)
        final_cpu = sampler.cpu_seconds()
        rss_growth_mib = (final_rss - baseline_rss) / 1048576
        handle_growth = final_handles - baseline_handles
        elapsed = time.perf_counter() - run_started
        cpu_seconds = max(0.0, final_cpu - baseline_cpu)
        print(
            f"summary requests={completed} duration_seconds={elapsed:.1f} concurrency={args.concurrency} "
            f"requests_per_sec={completed / elapsed:.1f} "
            f"latency_observations={completed_latency_samples} latency_samples={len(latencies)} "
            f"latency_sample_limit={args.max_latency_samples} "
            f"cpu_seconds={cpu_seconds:.3f} cpu_pct_of_one_core={cpu_seconds / elapsed * 100.0:.1f} "
            f"p50_ms={percentile_ms(latencies, .50):.3f} "
            f"p95_ms={percentile_ms(latencies, .95):.3f} "
            f"p99_ms={percentile_ms(latencies, .99):.3f} "
            f"rss_growth_mib={rss_growth_mib:+.2f} "
            f"handle_or_fd_growth={handle_growth:+d} "
            f"peak_post_warmup_rss_mib={peak_rss / 1048576:.2f} "
            f"peak_handles_or_fds={peak_handles}", flush=True
        )
        failed = (
            args.max_rss_growth_mib is not None and rss_growth_mib > args.max_rss_growth_mib
        ) or (
            args.max_handle_growth is not None and handle_growth > args.max_handle_growth
        )
        return 1 if failed else 0
    finally:
        sampler.close()


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except (OSError, RuntimeError) as exc:
        print(f"stress_http_churn: {exc}", file=sys.stderr)
        raise SystemExit(2)
