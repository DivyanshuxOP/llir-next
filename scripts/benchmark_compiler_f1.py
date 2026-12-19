#!/usr/bin/env python3
"""F1 Compiler Measurement Harness: fixtures (1 KiB, 100 KiB, 1 MiB, near-limit),
parse/codegen/cache/link phase timings, peak RSS, counts, raw samples, and spread."""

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

from benchmark_provenance import collect_provenance

REPO_ROOT = Path(__file__).resolve().parents[1]


def run_cmd(cmd, env=None, cwd=None):
    t0 = time.perf_counter()
    res = subprocess.run(cmd, env=env, cwd=cwd, capture_output=True, text=True)
    dt_ms = (time.perf_counter() - t0) * 1000.0
    return res.returncode, res.stdout, res.stderr, dt_ms


def tool_version(cmd):
    try:
        res = subprocess.run(cmd, capture_output=True, text=True, timeout=10)
        line = (res.stdout or res.stderr).strip().splitlines()
        return line[0] if line else "unknown"
    except Exception:
        return "unavailable"


def make_fixtures(root: Path):
    fixtures = {}

    # 1. ~1 KiB real program
    real_1k = []
    real_1k.append("(Fn fib ((n Int)) -> Int (If (<= n 1) (Ret n)) (Ret (+ (Call fib (- n 1)) (Call fib (- n 2)))))")
    real_1k.append("(Fn sum_sq ((k Int)) -> Int (Set acc 0) (Set i 0) (While (< i k) (Do (Set acc (+ acc (* i i))) (Set i (+ i 1)))) (Ret acc))")
    for idx in range(10):
        real_1k.append(f"(Set r{idx} (Call sum_sq {idx + 5}))")
    real_1k.append("(P (Call fib 10)) (Ret 0)")
    p1k = root / "f1_1k_real.llir"
    p1k.write_text("\n".join(real_1k) + "\n", encoding="utf-8")
    fixtures["1k_real"] = p1k

    # 2. ~100 KiB string-heavy fixture
    lines_100k = ['(Set acc 0)']
    payload = "alpha_beta_gamma_delta_0123456789_" * 2
    i = 0
    while sum(len(x) + 1 for x in lines_100k) < 100 * 1024:
        lines_100k.append(f'(Set s{i} "{payload}{i}")')
        lines_100k.append(f'(Set acc (+ acc (Len s{i})))')
        i += 1
    lines_100k.append("(P acc) (Ret 0)")
    p100k = root / "f1_100k_strings.llir"
    p100k.write_text("\n".join(lines_100k) + "\n", encoding="utf-8")
    fixtures["100k_strings"] = p100k

    # 3. ~1 MiB generated short forms (staying under MAX_TOKEN_COUNT=262144)
    lines_1m = ["(Set total 0)"]
    i = 0
    while sum(len(x) + 1 for x in lines_1m) < 1024 * 1024:
        lines_1m.append(f'(Set total (+ total (Len "payload_item_{i:06d}_abcdefghijkl")))')
        i += 1
    lines_1m.append("(P total) (Ret 0)")
    p1m = root / "f1_1m_short_forms.llir"
    p1m.write_text("\n".join(lines_1m) + "\n", encoding="utf-8")
    fixtures["1m_short_forms"] = p1m

    # 4. Imports tree (relative + std/strings.llir)
    (root / "imp_leaf.llir").write_text("(Fn leaf_add ((a Int) (b Int)) -> Int (Ret (+ a b)))\n", encoding="utf-8")
    (root / "imp_mid.llir").write_text('(Import "imp_leaf.llir")\n(Fn mid_mul ((a Int) (b Int)) -> Int (Ret (* (Call leaf_add a b) 2)))\n', encoding="utf-8")
    pimp = root / "f1_imports.llir"
    pimp.write_text('(Import "std/strings.llir")\n(Import "imp_mid.llir")\n(P (Call mid_mul 3 4))\n(Ret 0)\n', encoding="utf-8")
    fixtures["imports_tree"] = pimp

    # 5. Near-limit (~15 MiB valid, ~15k tokens) & over-limit (>16 MiB)
    big_str = "A" * 4000
    chunk = f'(Set x (+ x (Len "{big_str}")))\n'
    p_near = root / "f1_near_limit_ok.llir"
    with p_near.open("w", encoding="utf-8") as f:
        f.write("(Set x 0)\n")
        written = 10
        while written + len(chunk) < 15 * 1024 * 1024:
            f.write(chunk)
            written += len(chunk)
        f.write("(P x) (Ret 0)\n")
    fixtures["near_limit_ok"] = p_near

    p_over = root / "f1_over_limit_err.llir"
    with p_over.open("w", encoding="utf-8") as f:
        f.write("(Set x 0)\n")
        written = 10
        while written < 16 * 1024 * 1024 + 4096:
            f.write(chunk)
            written += len(chunk)
        f.write("(Ret 0)\n")
    fixtures["over_limit_err"] = p_over

    return fixtures


def parse_timings_stderr(stderr: str):
    for line in stderr.splitlines():
        line = line.strip()
        if line.startswith("{") and '"schema_version"' in line:
            return json.loads(line)
    return None


def summarize(samples):
    s = sorted(samples)
    return {
        "samples": [round(x, 3) for x in samples],
        "median": round(statistics.median(s), 3),
        "min": round(s[0], 3),
        "max": round(s[-1], 3),
    }


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--llirc", default="target/release/llirc.exe" if os.name == "nt" else "target/release/llirc")
    ap.add_argument("--samples", type=int, default=5)
    ap.add_argument("--out", default="docs/performance/f1-compiler-baseline.json")
    args = ap.parse_args()

    llirc = str(Path(args.llirc).resolve())
    cc = "clang" if os.name == "nt" else "gcc"
    report = {
        "platform": platform.platform(),
        "toolchains": {
            "llirc": tool_version([llirc, "--version"]),
            "rustc": tool_version(["rustc", "--version"]),
            "c_compiler": tool_version([cc, "--version"]),
        },
        "check_fixtures": {},
        "compile_cache": {},
    }

    with tempfile.TemporaryDirectory(prefix="llir_f1_comp_") as tmp:
        root = Path(tmp)
        fixtures = make_fixtures(root)

        for name, path in fixtures.items():
            if name == "over_limit_err":
                rc, _, err, wall_ms = run_cmd([llirc, "check", str(path), "--diagnostics=json"], cwd=root)
                report["check_fixtures"][name] = {
                    "expected_failure_rc": rc,
                    "wall_ms": round(wall_ms, 3),
                    "rejected": rc != 0,
                    "size_bytes": path.stat().st_size,
                }
                continue

            # Warmup
            run_cmd([llirc, "check", str(path), "--timings=json"], cwd=root)
            wall_samples, lex_ms, parse_ms, codegen_ms, rss_vals = [], [], [], [], []
            last_counts = {}
            for _ in range(args.samples):
                rc, _, err, wall_ms = run_cmd([llirc, "check", str(path), "--timings=json"], cwd=root)
                if rc != 0:
                    raise RuntimeError(f"check failed on {name}: {err}")
                t = parse_timings_stderr(err)
                wall_samples.append(wall_ms)
                lex_ms.append(t["phases_ns"]["lex"] / 1e6)
                parse_ms.append(t["phases_ns"]["parse"] / 1e6)
                codegen_ms.append(t["phases_ns"]["codegen"] / 1e6)
                if t.get("peak_rss_bytes") is not None:
                    rss_vals.append(t["peak_rss_bytes"])
                last_counts = t["counts"]

            report["check_fixtures"][name] = {
                "size_bytes": path.stat().st_size,
                "counts": last_counts,
                "wall_ms": summarize(wall_samples),
                "lex_ms": summarize(lex_ms),
                "parse_ms": summarize(parse_ms),
                "codegen_ms": summarize(codegen_ms),
                "peak_rss_bytes": summarize(rss_vals) if rss_vals else None,
            }

        # Cold vs Warm runtime cache on 1k_real
        cold_samples, warm_samples = [], []
        out_bin = root / ("prog.exe" if os.name == "nt" else "prog")
        for idx in range(args.samples):
            cache_dir = root / f"cache_{idx}"
            env = os.environ.copy()
            env["LLIR_CACHE_DIR"] = str(cache_dir)
            rc, _, err, _ = run_cmd([llirc, str(fixtures["1k_real"]), "-o", str(out_bin), "--timings=json"], env=env, cwd=root)
            if rc != 0:
                raise RuntimeError(f"cold compile failed: {err}")
            t_cold = parse_timings_stderr(err)
            cold_samples.append(t_cold["total_ns"] / 1e6)

            rc, _, err, _ = run_cmd([llirc, str(fixtures["1k_real"]), "-o", str(out_bin), "--timings=json"], env=env, cwd=root)
            if rc != 0:
                raise RuntimeError(f"warm compile failed: {err}")
            t_warm = parse_timings_stderr(err)
            warm_samples.append(t_warm["total_ns"] / 1e6)
            shutil.rmtree(cache_dir, ignore_errors=True)

        report["compile_cache"]["1k_real"] = {
            "cold_total_ms": summarize(cold_samples),
            "warm_total_ms": summarize(warm_samples),
        }

    report["provenance"] = collect_provenance(
        REPO_ROOT,
        harness_version="benchmark_compiler_f1/2.0",
        binary_path=Path(llirc),
    )
    report["output_valid"] = all(
        v.get("rejected", True) for k, v in report["check_fixtures"].items() if k == "over_limit_err"
    )
    report["errors"] = 0 if report["output_valid"] else 1
    report["fixtures"] = report["check_fixtures"]

    out_path = Path(args.out)
    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_path.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(report, indent=2))


if __name__ == "__main__":
    main()
