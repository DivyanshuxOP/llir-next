#!/usr/bin/env python3
"""Interleave two llirc builds over the compiler corpus and compare phase medians."""

from __future__ import annotations

import argparse
import json
import statistics
import tempfile
from pathlib import Path

from benchmark_compiler import make_workloads, run_sample


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--baseline", required=True, type=Path, help="baseline llirc executable")
    parser.add_argument("--candidate", required=True, type=Path, help="candidate llirc executable")
    parser.add_argument("--pairs", type=int, default=5, help="interleaved pairs per workload")
    parser.add_argument("--warmups", type=int, default=1, help="warmups per executable")
    parser.add_argument("--include-examples", action="store_true")
    args = parser.parse_args()
    if args.pairs < 1 or args.warmups < 0:
        parser.error("--pairs must be positive and --warmups non-negative")
    for compiler in (args.baseline, args.candidate):
        if not compiler.is_file():
            parser.error(f"compiler does not exist: {compiler}")

    repository = Path(__file__).resolve().parents[1]
    results = {}
    with tempfile.TemporaryDirectory(prefix="llir-compiler-ab-") as temporary:
        workloads = make_workloads(
            Path(temporary), repository, include_examples=args.include_examples
        )
        compilers = {"baseline": args.baseline.resolve(), "candidate": args.candidate.resolve()}
        for name, source in workloads.items():
            for index in range(args.warmups):
                order = ("baseline", "candidate") if index % 2 == 0 else ("candidate", "baseline")
                for variant in order:
                    run_sample(compilers[variant], source, "check")

            samples = {"baseline": [], "candidate": []}
            for pair in range(args.pairs):
                order = ("baseline", "candidate") if pair % 2 == 0 else ("candidate", "baseline")
                for variant in order:
                    record, _ = run_sample(compilers[variant], source, "check")
                    samples[variant].append(record["phases_ns"])

            phase_names = samples["baseline"][0].keys()
            phase_summary = {}
            for phase in phase_names:
                medians = {
                    variant: int(statistics.median(sample[phase] for sample in samples[variant]))
                    for variant in ("baseline", "candidate")
                }
                change = (
                    (medians["candidate"] / medians["baseline"] - 1.0) * 100.0
                    if medians["baseline"]
                    else 0.0
                )
                phase_summary[phase] = {
                    "baseline_median_ns": medians["baseline"],
                    "candidate_median_ns": medians["candidate"],
                    "change_percent": round(change, 1),
                    "baseline_samples_ns": [sample[phase] for sample in samples["baseline"]],
                    "candidate_samples_ns": [sample[phase] for sample in samples["candidate"]],
                }
            results[name] = phase_summary

    print(json.dumps({"pairs": args.pairs, "workloads": results}, indent=2, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
