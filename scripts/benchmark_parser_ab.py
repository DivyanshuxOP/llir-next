#!/usr/bin/env python3
"""Compare the parser at a Git revision with the current worktree parser."""

from __future__ import annotations

import argparse
import os
from pathlib import Path
import re
import shutil
import statistics
import subprocess
import tempfile


def copy_benchmark_project(source: Path, destination: Path, parser_source: bytes) -> Path:
    syntax = destination / "llir-syntax"
    shutil.copytree(source / "crates/llir-syntax/src", syntax / "src")
    shutil.copytree(source / "crates/llir-syntax/benches", syntax / "benches")
    shutil.copy2(source / "crates/llir-syntax/Cargo.toml", syntax / "Cargo.toml")
    (syntax / "src/parser.rs").write_bytes(parser_source)
    return syntax


def run_benchmark(manifest: Path, cargo: str) -> float:
    result = subprocess.run(
        [cargo, "bench", "--quiet", "--manifest-path", str(manifest), "--bench", "parser-throughput"],
        cwd=manifest.parent,
        check=True,
        capture_output=True,
        text=True,
        env={**os.environ, "CARGO_TARGET_DIR": str(manifest.parent / "target")},
    )
    output = result.stdout + result.stderr
    match = re.search(r"median_ms=([0-9.]+)", output)
    if match is None:
        raise RuntimeError(f"benchmark did not report a median:\n{output}")
    return float(match.group(1))


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--baseline-ref", default="HEAD", help="Git ref for baseline parser (default: HEAD)")
    parser.add_argument("--pairs", type=int, default=5, help="interleaved baseline/candidate pairs")
    parser.add_argument("--git", default=os.environ.get("GIT", "git"), help="Git executable")
    parser.add_argument("--cargo", default="cargo", help="Cargo executable")
    args = parser.parse_args()
    if args.pairs < 1:
        parser.error("--pairs must be positive")

    repository = Path(__file__).resolve().parents[1]
    baseline = subprocess.run(
        [args.git, "-C", str(repository), "show", f"{args.baseline_ref}:crates/llir-syntax/src/parser.rs"],
        check=True,
        capture_output=True,
    ).stdout
    candidate = (repository / "crates/llir-syntax/src/parser.rs").read_bytes()

    with tempfile.TemporaryDirectory(prefix="llir-parser-ab-") as temporary:
        root = Path(temporary)
        projects = {
            "baseline": copy_benchmark_project(repository, root / "baseline", baseline),
            "candidate": copy_benchmark_project(repository, root / "candidate", candidate),
        }
        samples: dict[str, list[float]] = {"baseline": [], "candidate": []}
        for pair in range(args.pairs):
            order = ("baseline", "candidate") if pair % 2 == 0 else ("candidate", "baseline")
            for variant in order:
                median = run_benchmark(projects[variant] / "Cargo.toml", args.cargo)
                samples[variant].append(median)
                print(f"pair={pair + 1} {variant} median_ms={median:.3f}")

    baseline_median = statistics.median(samples["baseline"])
    candidate_median = statistics.median(samples["candidate"])
    change = (candidate_median / baseline_median - 1.0) * 100.0
    print(f"baseline_pair_medians_ms={samples['baseline']}")
    print(f"candidate_pair_medians_ms={samples['candidate']}")
    print(f"baseline_median_ms={baseline_median:.3f}")
    print(f"candidate_median_ms={candidate_median:.3f}")
    print(f"candidate_change_percent={change:.1f}%")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
