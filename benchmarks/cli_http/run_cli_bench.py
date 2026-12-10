#!/usr/bin/env python3
"""M0 CLI Benchmark Runner: compares LLIR, Rust, Node, and Python on cli_sum."""

import argparse
import os
import platform
import shutil
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path

EXPECTED_OUTPUT = "149995000"


def find_llirc(repo_root: Path) -> str | None:
    exe = "llirc.exe" if platform.system() == "Windows" else "llirc"
    candidates = [
        repo_root / "target" / "release" / exe,
        Path.home() / ".local" / "bin" / exe,
        shutil.which("llirc"),
    ]
    for cand in candidates:
        if cand and Path(cand).is_file():
            return str(cand)
    return None


def bench_cmd(cmd: list[str], warmup: int, runs: int) -> tuple[float, float]:
    for _ in range(warmup):
        res = subprocess.run(cmd, capture_output=True, text=True, check=True)
        if res.stdout.strip() != EXPECTED_OUTPUT:
            raise RuntimeError(f"Unexpected output from {cmd}: {res.stdout!r}")
    samples_ms: list[float] = []
    for _ in range(runs):
        t0 = time.perf_counter()
        res = subprocess.run(cmd, capture_output=True, text=True, check=True)
        dt_ms = (time.perf_counter() - t0) * 1000.0
        if res.stdout.strip() != EXPECTED_OUTPUT:
            raise RuntimeError(f"Unexpected output from {cmd}: {res.stdout!r}")
        samples_ms.append(dt_ms)
    samples_ms.sort()
    median = statistics.median(samples_ms)
    p95_idx = min(len(samples_ms) - 1, int(0.95 * (len(samples_ms) - 1)))
    return median, samples_ms[p95_idx]


def main() -> int:
    parser = argparse.ArgumentParser(description="Run M0 CLI benchmark (cli_sum)")
    parser.add_argument("--warmup", type=int, default=3)
    parser.add_argument("--runs", type=int, default=20)
    args = parser.parse_args()

    here = Path(__file__).resolve().parent
    repo_root = here.parent.parent
    ext = ".exe" if platform.system() == "Windows" else ""

    rows: list[dict[str, str]] = []
    with tempfile.TemporaryDirectory(prefix="llir_m0_cli_") as tmp_str:
        tmp = Path(tmp_str)

        llirc = find_llirc(repo_root)
        llir_src = here / "cli_sum.llir"
        if llirc and llir_src.is_file():
            out_bin = tmp / f"cli_sum_llir{ext}"
            t0 = time.perf_counter()
            subprocess.run([llirc, str(llir_src), "-o", str(out_bin)], check=True)
            compile_ms = (time.perf_counter() - t0) * 1000.0
            med_ms, p95_ms = bench_cmd([str(out_bin)], args.warmup, args.runs)
            rows.append(
                {
                    "lang": "LLIR",
                    "src_bytes": str(llir_src.stat().st_size),
                    "compile_ms": f"{compile_ms:.1f}",
                    "bin_bytes": str(out_bin.stat().st_size),
                    "med_ms": f"{med_ms:.2f}",
                    "p95_ms": f"{p95_ms:.2f}",
                }
            )

        rustc = shutil.which("rustc")
        rs_src = here / "cli_sum.rs"
        if rustc and rs_src.is_file():
            out_bin = tmp / f"cli_sum_rs{ext}"
            t0 = time.perf_counter()
            subprocess.run([rustc, "-O", str(rs_src), "-o", str(out_bin)], check=True)
            compile_ms = (time.perf_counter() - t0) * 1000.0
            med_ms, p95_ms = bench_cmd([str(out_bin)], args.warmup, args.runs)
            rows.append(
                {
                    "lang": "Rust (-O)",
                    "src_bytes": str(rs_src.stat().st_size),
                    "compile_ms": f"{compile_ms:.1f}",
                    "bin_bytes": str(out_bin.stat().st_size),
                    "med_ms": f"{med_ms:.2f}",
                    "p95_ms": f"{p95_ms:.2f}",
                }
            )

        go_bin = shutil.which("go")
        go_src = here / "cli_sum.go"
        if go_bin and go_src.is_file():
            out_bin = tmp / f"cli_sum_go{ext}"
            t0 = time.perf_counter()
            subprocess.run([go_bin, "build", "-o", str(out_bin), str(go_src)], check=True)
            compile_ms = (time.perf_counter() - t0) * 1000.0
            med_ms, p95_ms = bench_cmd([str(out_bin)], args.warmup, args.runs)
            rows.append(
                {
                    "lang": "Go",
                    "src_bytes": str(go_src.stat().st_size),
                    "compile_ms": f"{compile_ms:.1f}",
                    "bin_bytes": str(out_bin.stat().st_size),
                    "med_ms": f"{med_ms:.2f}",
                    "p95_ms": f"{p95_ms:.2f}",
                }
            )

        node = shutil.which("node")
        js_src = here / "cli_sum.js"
        if node and js_src.is_file():
            med_ms, p95_ms = bench_cmd([node, str(js_src)], args.warmup, args.runs)
            rows.append(
                {
                    "lang": "Node.js",
                    "src_bytes": str(js_src.stat().st_size),
                    "compile_ms": "-",
                    "bin_bytes": "-",
                    "med_ms": f"{med_ms:.2f}",
                    "p95_ms": f"{p95_ms:.2f}",
                }
            )

        py_src = here / "cli_sum.py"
        if py_src.is_file():
            med_ms, p95_ms = bench_cmd([sys.executable, str(py_src)], args.warmup, args.runs)
            rows.append(
                {
                    "lang": "Python",
                    "src_bytes": str(py_src.stat().st_size),
                    "compile_ms": "-",
                    "bin_bytes": "-",
                    "med_ms": f"{med_ms:.2f}",
                    "p95_ms": f"{p95_ms:.2f}",
                }
            )

    print(f"Platform: {platform.system()} {platform.machine()} (runs={args.runs}, warmup={args.warmup})")
    print("| Target | Source Bytes | Compile (ms) | Binary Bytes | Median Run (ms) | p95 Run (ms) |")
    print("|---|---:|---:|---:|---:|---:|")
    for r in rows:
        print(
            f"| {r['lang']} | {r['src_bytes']} | {r['compile_ms']} | {r['bin_bytes']} | {r['med_ms']} | {r['p95_ms']} |"
        )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
