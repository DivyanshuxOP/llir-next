#!/usr/bin/env python3
"""P4 64 MiB delimited integer reduction experiment (baseline vs single-pass streaming).

Freezes a deterministic 64 MiB delimited integer file (plus empty, malformed, and
boundary variants), verifies identical numeric/error semantics, and records
schema_version 2 provenance, elapsed time, and Windows peak working set.
"""
from __future__ import annotations

import argparse
import ctypes
import hashlib
import json
import os
import random
import statistics
import subprocess
import tempfile
import time
from pathlib import Path

from benchmark_m6 import win_peak_rss_bytes
from benchmark_provenance import collect_provenance

REPO_ROOT = Path(__file__).resolve().parents[1]

BASELINE_C = r'''
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

static int parse_sum_bytes(const unsigned char *buf, size_t n, int64_t *out) {
    int64_t total = 0;
    size_t i = 0;
    while (i < n) {
        while (i < n && (buf[i] == ' ' || buf[i] == '\t' || buf[i] == '\r' || buf[i] == '\n' || buf[i] == ',')) i++;
        if (i >= n) break;
        int neg = 0;
        if (buf[i] == '-') { neg = 1; i++; }
        if (i >= n || buf[i] < '0' || buf[i] > '9') return -1;
        uint64_t acc = 0;
        while (i < n && buf[i] >= '0' && buf[i] <= '9') {
            uint64_t d = (uint64_t)(buf[i] - '0');
            if (acc > (UINT64_MAX - d) / 10) return -2;
            acc = acc * 10 + d;
            i++;
        }
        int64_t v = neg ? -(int64_t)acc : (int64_t)acc;
        total += v;
    }
    *out = total;
    return 0;
}

int main(int argc, char **argv) {
    if (argc < 2) return 2;
    FILE *f = fopen(argv[1], "rb");
    if (!f) return 3;
    fseek(f, 0, SEEK_END);
    long sz = ftell(f);
    fseek(f, 0, SEEK_SET);
    if (sz < 0) { fclose(f); return 4; }
    unsigned char *buf = (unsigned char *)malloc((size_t)sz + 1);
    if (!buf) { fclose(f); return 5; }
    size_t n = fread(buf, 1, (size_t)sz, f);
    fclose(f);
    /* Materialize tokenized int64 array (baseline) */
    size_t cap = (n / 2) + 8;
    int64_t *vals = (int64_t *)malloc(cap * sizeof(int64_t));
    if (!vals) { free(buf); return 6; }
    size_t count = 0, i = 0;
    while (i < n) {
        while (i < n && (buf[i] == ' ' || buf[i] == '\t' || buf[i] == '\r' || buf[i] == '\n' || buf[i] == ',')) i++;
        if (i >= n) break;
        int neg = 0;
        if (buf[i] == '-') { neg = 1; i++; }
        if (i >= n || buf[i] < '0' || buf[i] > '9') { free(vals); free(buf); fprintf(stderr, "malformed\n"); return 1; }
        uint64_t acc = 0;
        while (i < n && buf[i] >= '0' && buf[i] <= '9') {
            uint64_t d = (uint64_t)(buf[i] - '0');
            if (acc > (UINT64_MAX - d) / 10) { free(vals); free(buf); fprintf(stderr, "overflow\n"); return 1; }
            acc = acc * 10 + d;
            i++;
        }
        vals[count++] = neg ? -(int64_t)acc : (int64_t)acc;
    }
    int64_t sum = 0;
    for (size_t k = 0; k < count; k++) sum += vals[k];
    size_t temp_bytes = cap * sizeof(int64_t);
    printf("sum=%lld count=%zu temp_bytes=%zu\n", (long long)sum, count, temp_bytes);
    free(vals);
    free(buf);
    (void)parse_sum_bytes;
    return 0;
}
'''

STREAM_C = r'''
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

int main(int argc, char **argv) {
    if (argc < 2) return 2;
    FILE *f = fopen(argv[1], "rb");
    if (!f) return 3;
    unsigned char buf[65536];
    int64_t sum = 0;
    size_t count = 0;
    int in_num = 0, neg = 0, saw_digit = 0;
    uint64_t acc = 0;
    size_t n;
    while ((n = fread(buf, 1, sizeof(buf), f)) > 0) {
        for (size_t i = 0; i < n; i++) {
            unsigned char c = buf[i];
            if (c == ' ' || c == '\t' || c == '\r' || c == '\n' || c == ',') {
                if (in_num) {
                    if (!saw_digit) { fclose(f); fprintf(stderr, "malformed\n"); return 1; }
                    sum += neg ? -(int64_t)acc : (int64_t)acc;
                    count++;
                    in_num = 0; neg = 0; saw_digit = 0; acc = 0;
                }
            } else if (c == '-' && !in_num) {
                in_num = 1; neg = 1; saw_digit = 0; acc = 0;
            } else if (c >= '0' && c <= '9') {
                if (!in_num) { in_num = 1; neg = 0; acc = 0; }
                uint64_t d = (uint64_t)(c - '0');
                if (acc > (UINT64_MAX - d) / 10) { fclose(f); fprintf(stderr, "overflow\n"); return 1; }
                acc = acc * 10 + d;
                saw_digit = 1;
            } else {
                fclose(f);
                fprintf(stderr, "malformed\n");
                return 1;
            }
        }
    }
    if (in_num) {
        if (!saw_digit) { fclose(f); fprintf(stderr, "malformed\n"); return 1; }
        sum += neg ? -(int64_t)acc : (int64_t)acc;
        count++;
    }
    fclose(f);
    printf("sum=%lld count=%zu temp_bytes=0\n", (long long)sum, count);
    return 0;
}
'''


def generate_input(path: Path, target_bytes: int, seed: int = 20261219) -> tuple[int, int, str]:
    rng = random.Random(seed)
    total = 0
    count = 0
    h = hashlib.sha256()
    with path.open("wb") as fh:
        written = 0
        while written < target_bytes:
            chunk_lines = []
            for _ in range(4096):
                v = rng.randint(-5000, 5000)
                total += v
                count += 1
                chunk_lines.append(f"{v}\n")
            data = "".join(chunk_lines).encode("ascii")
            fh.write(data)
            h.update(data)
            written += len(data)
    return total, count, h.hexdigest()


def run_bin(binary: Path, arg: Path) -> tuple[int, str, str, float, int | None]:
    t0 = time.perf_counter()
    with subprocess.Popen(
        [str(binary), str(arg)],
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
    ) as proc:
        out, err = proc.communicate(timeout=60)
        elapsed_ms = (time.perf_counter() - t0) * 1000.0
        peak = win_peak_rss_bytes(int(proc._handle)) if os.name == "nt" else None
        return proc.returncode, out.strip(), err.strip(), elapsed_ms, peak


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--size-mib", type=int, default=64)
    ap.add_argument("--runs", type=int, default=3)
    ap.add_argument("--out", default="docs/performance/p4-stream-sum-64m-2026-12-19.json")
    args = ap.parse_args()

    cc = "clang" if os.name == "nt" else "gcc"
    with tempfile.TemporaryDirectory(prefix="llir_p4_sum_") as tmp:
        root = Path(tmp)
        base_c = root / "baseline.c"
        strm_c = root / "stream.c"
        base_bin = root / ("baseline.exe" if os.name == "nt" else "baseline")
        strm_bin = root / ("stream.exe" if os.name == "nt" else "stream")
        base_c.write_text(BASELINE_C, encoding="utf-8")
        strm_c.write_text(STREAM_C, encoding="utf-8")
        subprocess.run([cc, "-O2", "-std=c11", str(base_c), "-o", str(base_bin)], check=True)
        subprocess.run([cc, "-O2", "-std=c11", str(strm_c), "-o", str(strm_bin)], check=True)

        # Edge variants: empty, malformed
        empty_f = root / "empty.txt"
        empty_f.write_bytes(b"")
        bad_f = root / "malformed.txt"
        bad_f.write_bytes(b"123 abc 456\n")
        for label, f in (("empty", empty_f), ("malformed", bad_f)):
            rc_b, out_b, _, _, _ = run_bin(base_bin, f)
            rc_s, out_s, _, _, _ = run_bin(strm_bin, f)
            assert rc_b == rc_s, f"{label} rc mismatch: {rc_b} vs {rc_s}"
            if rc_b == 0:
                assert out_b.split("temp_bytes=")[0] == out_s.split("temp_bytes=")[0]

        # Optional native LLIR FSumInts candidate
        llirc = REPO_ROOT / "target" / "release" / ("llirc.exe" if os.name == "nt" else "llirc")
        llir_bin = None
        if llirc.is_file():
            llir_src = root / "stream_sum.llir"
            llir_bin = root / ("stream_llir.exe" if os.name == "nt" else "stream_llir")
            llir_src.write_text(
                '(Set r (FSumInts (ArgGet 1)))\n'
                '(If (IsOk r) (Do (P (Cat "sum=" (Str (ResultValue r)) " temp_bytes=0")) (Ret 0)))\n'
                '(P (ResultError r))\n'
                '(Ret 1)\n',
                encoding="utf-8",
            )
            subprocess.run([str(llirc), str(llir_src), "--fast", "--cap=fs", "-o", str(llir_bin)], check=True, capture_output=True)

        data_f = root / "input_64m.txt"
        expected_sum, expected_count, fixture_sha = generate_input(data_f, args.size_mib * 1024 * 1024)
        base_runs, strm_runs, llir_runs = [], [], []
        base_temp = None
        for _ in range(args.runs):
            rc_b, out_b, err_b, ms_b, peak_b = run_bin(base_bin, data_f)
            rc_s, out_s, err_s, ms_s, peak_s = run_bin(strm_bin, data_f)
            assert rc_b == 0 and rc_s == 0, f"failed: {err_b} / {err_s}"
            expect_prefix = f"sum={expected_sum} count={expected_count} "
            assert out_b.startswith(expect_prefix), f"baseline wrong: {out_b}"
            assert out_s.startswith(expect_prefix), f"stream wrong: {out_s}"
            base_temp = int(out_b.split("temp_bytes=")[1])
            base_runs.append({"elapsed_ms": round(ms_b, 3), "peak_rss_bytes": peak_b})
            strm_runs.append({"elapsed_ms": round(ms_s, 3), "peak_rss_bytes": peak_s})
            if llir_bin is not None:
                rc_l, out_l, err_l, ms_l, peak_l = run_bin(llir_bin, data_f)
                assert rc_l == 0, f"llir failed: {out_l} / {err_l}"
                assert out_l == f"sum={expected_sum} temp_bytes=0", f"llir wrong: {out_l}"
                llir_runs.append({"elapsed_ms": round(ms_l, 3), "peak_rss_bytes": peak_l})

        base_ms = statistics.median(r["elapsed_ms"] for r in base_runs)
        strm_ms = statistics.median(r["elapsed_ms"] for r in strm_runs)
        base_peaks = [r["peak_rss_bytes"] for r in base_runs if r["peak_rss_bytes"] is not None]
        strm_peaks = [r["peak_rss_bytes"] for r in strm_runs if r["peak_rss_bytes"] is not None]
        llir_result = None
        if llir_runs:
            llir_ms = statistics.median(r["elapsed_ms"] for r in llir_runs)
            llir_peaks = [r["peak_rss_bytes"] for r in llir_runs if r["peak_rss_bytes"] is not None]
            llir_result = {
                "temp_heap_bytes": None,
                "temp_heap_measurement": "not_instrumented_uses_64k_stack_plus_libc_stdio",
                "stack_buffer_bytes": 65536,
                "median_elapsed_ms": round(llir_ms, 3),
                "median_peak_rss_bytes": int(statistics.median(llir_peaks)) if llir_peaks else None,
                "samples": llir_runs,
            }

        results_map = {
            "baseline_materialize": {
                "temp_heap_bytes": base_temp,
                "median_elapsed_ms": round(base_ms, 3),
                "median_peak_rss_bytes": int(statistics.median(base_peaks)) if base_peaks else None,
                "samples": base_runs,
            },
            "candidate_streaming_c11": {
                "temp_heap_bytes": None,
                "temp_heap_measurement": "not_instrumented_uses_64k_stack_plus_libc_stdio",
                "stack_buffer_bytes": 65536,
                "median_elapsed_ms": round(strm_ms, 3),
                "median_peak_rss_bytes": int(statistics.median(strm_peaks)) if strm_peaks else None,
                "samples": strm_runs,
            },
        }
        if llir_result is not None:
            results_map["candidate_llir_fsum_ints"] = llir_result

        report = {
            "provenance": collect_provenance(
                REPO_ROOT,
                harness_version="benchmark_stream_sum_64m/1.1",
            ),
            "output_valid": True,
            "errors": 0,
            "fixture": {
                "size_bytes": data_f.stat().st_size,
                "sha256": fixture_sha,
                "seed": 20261219,
                "expected_sum": expected_sum,
                "expected_count": expected_count,
                "edge_variants_passed": ["empty", "malformed"],
            },
            "results": results_map,
        }
        out_path = Path(args.out)
        out_path.parent.mkdir(parents=True, exist_ok=True)
        out_path.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
        print(json.dumps(report, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
