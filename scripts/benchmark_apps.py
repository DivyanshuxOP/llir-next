"""Build and compare the LLIR and Rust apps on shared inputs."""

import argparse
import ctypes
import json
import os
from pathlib import Path
import shutil
import statistics
import subprocess
import tempfile
import time

from benchmark_m6_rust import find_llirc
from benchmark_m6 import win_peak_rss_bytes
from benchmark_provenance import collect_provenance

REPO_ROOT = Path(__file__).resolve().parents[1]

ROOT = Path(__file__).resolve().parents[1] / "benchmarks" / "app_compare"
CASES = {
    "empty_control": ([], "ok"),
    "primes": ([], "primes=2262"),
    "collatz": ([], "steps=849637"),
    "word_count": ([], "bytes=210000 words=40000"),
    "reverse_words": ([], "gamma beta alpha"),
    "sales_total": ([], "cents=1770000"),
    "unit_convert": (["100"], "whole_miles=62"),
}


def run(binary, args, cwd, expected):
    start = time.perf_counter()
    with subprocess.Popen(
        [binary, *args], cwd=cwd, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True
    ) as process:
        try:
            stdout, stderr = process.communicate(timeout=30)
        except subprocess.TimeoutExpired:
            process.kill()
            process.communicate()
            raise
        elapsed = (time.perf_counter() - start) * 1000
        if process.returncode:
            raise subprocess.CalledProcessError(process.returncode, process.args, stdout, stderr)
        if stdout.removesuffix("\n") != expected:
            raise ValueError(f"{binary.name}: expected {expected!r}, got {stdout!r}")
        cpu = peak = None
        if os.name == "nt":
            handle = int(process._handle)
            peak_bytes = win_peak_rss_bytes(handle)
            peak = peak_bytes / (1024 * 1024) if peak_bytes is not None else None
            cycles = ctypes.c_uint64()
            if ctypes.windll.kernel32.QueryProcessCycleTime(
                ctypes.c_void_p(handle), ctypes.byref(cycles)
            ):
                cpu = cycles.value / 1_000_000
        return elapsed, cpu, peak


def median_or_dash(samples, metric):
    values = [sample[metric] for sample in samples if sample[metric] is not None]
    return f"{statistics.median(values):.2f}" if values else "—"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--runs", type=int, default=9)
    parser.add_argument("--json-out", help="Optional path to write schema_version 2 JSON report")
    args = parser.parse_args()
    if args.runs < 1:
        parser.error("--runs must be positive")
    llirc = find_llirc()
    rustc = shutil.which("rustc")
    if not llirc or not rustc:
        parser.error("build llirc in release mode (or set LLIRC), and install rustc")
    suffix = ".exe" if os.name == "nt" else ""
    print("| App | LLIR wall ms | Rust wall ms | LLIR Mcycles | Rust Mcycles | LLIR peak MiB | Rust peak MiB | LLIR KiB | Rust KiB |")
    print("|---|---:|---:|---:|---:|---:|---:|---:|---:|")
    with tempfile.TemporaryDirectory(prefix="llir-apps-") as directory:
        cwd = Path(directory)
        (cwd / "words.txt").write_bytes(b"alpha beta gamma eta\n" * 10_000)
        (cwd / "phrase.txt").write_bytes(b"alpha  beta\tgamma\n")
        (cwd / "sales.txt").write_bytes(b"2,199\n3,400\n1,172\n" * 1000)
        medians = {}
        json_results = {}
        for name, (arguments, expected) in CASES.items():
            source = ROOT / name
            llir = cwd / f"{name}-llir{suffix}"
            rust = cwd / f"{name}-rust{suffix}"
            subprocess.run(
                [llirc, source / "main.llir", "--cap=fs", "-o", llir],
                check=True, stdout=subprocess.PIPE, text=True,
            )
            subprocess.run(
                [rustc, "-O", "-C", "strip=symbols", source / "main.rs", "-o", rust],
                check=True,
            )
            binaries = (llir, rust)
            for binary in binaries:
                run(binary, arguments, cwd, expected)
            times = [[], []]
            for sample in range(args.runs):
                for index in (sample % 2, 1 - sample % 2):
                    times[index].append(run(binaries[index], arguments, cwd, expected))
            llir_peaks = [s[2] for s in times[0] if s[2] is not None]
            rust_peaks = [s[2] for s in times[1] if s[2] is not None]
            medians[name] = (
                statistics.median(llir_peaks) if llir_peaks else None,
                statistics.median(rust_peaks) if rust_peaks else None,
            )
            json_results[name] = {
                "llir_samples_ms": [round(s[0], 3) for s in times[0]],
                "rust_samples_ms": [round(s[0], 3) for s in times[1]],
                "llir_peak_mib": [round(s[2], 3) for s in times[0] if s[2] is not None],
                "rust_peak_mib": [round(s[2], 3) for s in times[1] if s[2] is not None],
                "llir_bin_bytes": llir.stat().st_size,
                "rust_bin_bytes": rust.stat().st_size,
            }
            metrics = " | ".join(median_or_dash(samples, metric)
                                 for metric in range(3) for samples in times)
            print(f"| {name} | {metrics} | "
                  f"{llir.stat().st_size / 1024:.1f} | {rust.stat().st_size / 1024:.1f} |")
        if "empty_control" in medians and "word_count" in medians:
            eb, rb = medians["empty_control"]
            ew, rw = medians["word_count"]
            if eb is not None and ew is not None and rb is not None and rw is not None:
                print(f"\nword_count incremental peak MiB (minus empty_control): LLIR={ew - eb:.2f} MiB, Rust={rw - rb:.2f} MiB")
        if args.json_out:
            report = {
                "provenance": collect_provenance(
                    REPO_ROOT,
                    harness_version="benchmark_apps/2.0",
                    binary_path=Path(llirc),
                ),
                "output_valid": True,
                "errors": 0,
                "runs_per_case": args.runs,
                "results": json_results,
            }
            out_path = Path(args.json_out)
            out_path.parent.mkdir(parents=True, exist_ok=True)
            out_path.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
