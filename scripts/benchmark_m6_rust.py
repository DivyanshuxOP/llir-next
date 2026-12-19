#!/usr/bin/env python3
"""Paired end-to-end LLIR/Rust benchmark for the M6 CPU matrix workload."""

import argparse
import json
import os
import platform
import shutil
import statistics
import subprocess
import tempfile
import time
from pathlib import Path

from benchmark_m6 import win_peak_rss_bytes

ROOT = Path(__file__).resolve().parent.parent
LLIR_FIXTURE = ROOT / "benchmarks" / "m6" / "matrix_mul_simd.llir"
RUST_FIXTURE = ROOT / "benchmarks" / "m6" / "matrix_mul_simd.rs"


def find_llirc() -> str | None:
    configured = os.environ.get("LLIRC")
    if configured and Path(configured).exists():
        return configured
    executable = "llirc.exe" if os.name == "nt" else "llirc"
    release = ROOT / "target" / "release" / executable
    if release.exists():
        return str(release)
    return shutil.which("llirc")


def run_sample(
    executable: Path, env: dict[str, str], n: int
) -> tuple[float, str, int | None]:
    started = time.perf_counter()
    with subprocess.Popen(
        [str(executable)], env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True
    ) as proc:
        stdout, stderr = proc.communicate()
        elapsed_ms = (time.perf_counter() - started) * 1000.0
        if proc.returncode:
            raise subprocess.CalledProcessError(proc.returncode, proc.args, stdout, stderr)
        peak = win_peak_rss_bytes(int(proc._handle)) if os.name == "nt" else None
    expected_prefix = f"MATRIX_SIMD_OK n={n} sum="
    output_lines = stdout.strip().splitlines()
    result_line = output_lines[-1] if output_lines else ""
    if not result_line.startswith(expected_prefix):
        raise RuntimeError(
            f"{executable.name} returned an unexpected result: "
            f"stdout={stdout!r}, stderr={stderr!r}"
        )
    return elapsed_ms, result_line, peak


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--runs", type=int, default=7, help="Paired samples per size")
    parser.add_argument("--sizes", type=int, nargs="+", default=[512, 1024])
    parser.add_argument("--json-out", type=Path)
    parser.add_argument(
        "--rust-native", action="store_true", help="Include a Rust build tuned for the host CPU"
    )
    args = parser.parse_args()
    if args.runs < 5:
        parser.error("--runs must be at least 5 for paired comparisons")
    if any(size < 1 for size in args.sizes):
        parser.error("matrix sizes must be positive")

    llirc = find_llirc()
    rustc = shutil.which("rustc")
    if not llirc:
        raise SystemExit("llirc not found; set LLIRC or build the release compiler")
    if not rustc:
        raise SystemExit("rustc not found")

    suffix = ".exe" if os.name == "nt" else ""
    report = {
        "platform": platform.platform(),
        "llirc": llirc,
        "llir_c_flags": "compiler default (-O2)",
        "rust_flags": "rustc -O",
        "sample_method": "one warmup then rotating process-level samples",
        "runs_per_size": args.runs,
        "workload": "GPUMatMul with CPU backend, input conversion and result reduction included",
        "results": {},
    }

    with tempfile.TemporaryDirectory(prefix="llir_m6_rust_bench_") as temp_dir:
        temp = Path(temp_dir)
        llir_bin = temp / f"matrix_mul_llir{suffix}"
        rust_bin = temp / f"matrix_mul_rust{suffix}"
        subprocess.run([llirc, str(LLIR_FIXTURE), "-o", str(llir_bin)], check=True)
        subprocess.run([rustc, "-O", str(RUST_FIXTURE), "-o", str(rust_bin)], check=True)
        binaries = {"llir": llir_bin, "rust": rust_bin}
        if args.rust_native:
            native_bin = temp / f"matrix_mul_rust_native{suffix}"
            subprocess.run(
                [rustc, "-O", "-C", "target-cpu=native", str(RUST_FIXTURE), "-o", str(native_bin)],
                check=True,
            )
            binaries["rust_native"] = native_bin
            report["rust_native_flags"] = "rustc -O -C target-cpu=native"

        for n in args.sizes:
            env = os.environ.copy()
            env.update(
                {
                    "M6_MAT_N": str(n),
                    "LLIR_GPU_MATMUL": "cpu",
                    "LLIR_GPU_BENCH": "0",
                }
            )
            names = list(binaries)
            expected = run_sample(llir_bin, env, n)[1]
            samples = {name: [] for name in names}
            rss_samples = {name: [] for name in names}
            for name in names[1:]:
                if run_sample(binaries[name], env, n)[1] != expected:
                    raise RuntimeError(f"{name} warmup result mismatch at n={n}")
            for sample in range(args.runs):
                offset = sample % len(names)
                order = names[offset:] + names[:offset]
                for name in order:
                    elapsed, result, peak = run_sample(binaries[name], env, n)
                    if result != expected:
                        raise RuntimeError(f"{name} result mismatch at n={n}: {result!r}")
                    samples[name].append(elapsed)
                    if peak is not None:
                        rss_samples[name].append(peak)

            medians = {name: statistics.median(values) for name, values in samples.items()}
            report["results"][str(n)] = {
                name: {
                    "median_ms": round(statistics.median(values), 2),
                    "min_ms": round(min(values), 2),
                    "max_ms": round(max(values), 2),
                    "samples_ms": [round(value, 2) for value in values],
                }
                for name, values in samples.items()
            }
            for name, values in rss_samples.items():
                if values:
                    report["results"][str(n)][name]["median_peak_rss_mib"] = round(
                        statistics.median(values) / (1024 * 1024), 2
                    )
            report["results"][str(n)]["llir_to_rust_time_ratio"] = round(
                medians["llir"] / medians["rust"], 3
            )
            if args.rust_native:
                report["results"][str(n)]["llir_to_rust_native_time_ratio"] = round(
                    medians["llir"] / medians["rust_native"], 3
                )
            report["results"][str(n)]["output"] = expected

    rendered = json.dumps(report, indent=2)
    if args.json_out:
        args.json_out.write_text(rendered + "\n", encoding="utf-8")
    print(rendered)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
