#!/usr/bin/env python3
"""Compare parser allocation costs at a Git revision with the worktree."""

from __future__ import annotations

import argparse
import os
from pathlib import Path
import re
import shutil
import statistics
import subprocess
import tempfile


METRICS = (
    "median_allocation_calls",
    "median_requested_bytes",
    "median_peak_live_bytes",
)


def copy_project(source: Path, destination: Path, parser_source: bytes) -> Path:
    syntax = destination / "llir-syntax"
    shutil.copytree(source / "crates/llir-syntax/src", syntax / "src")
    shutil.copytree(source / "crates/llir-syntax/benches", syntax / "benches")
    shutil.copy2(source / "crates/llir-syntax/Cargo.toml", syntax / "Cargo.toml")
    (syntax / "src/parser.rs").write_bytes(parser_source)
    return syntax / "Cargo.toml"


def run_benchmark(manifest: Path, cargo: str) -> dict[str, int]:
    result = subprocess.run(
        [cargo, "bench", "--quiet", "--manifest-path", str(manifest), "--bench", "parser-memory"],
        cwd=manifest.parent,
        check=True,
        capture_output=True,
        text=True,
        env={**os.environ, "CARGO_TARGET_DIR": str(manifest.parent / "target")},
    )
    output = result.stdout + result.stderr
    values = {}
    for metric in METRICS:
        match = re.search(rf"\b{metric}=(\d+)\b", output)
        if match is None:
            raise RuntimeError(f"benchmark omitted {metric}:\n{output}")
        values[metric] = int(match.group(1))
    return values


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--baseline-ref", default="HEAD", help="Git ref for baseline parser")
    parser.add_argument("--pairs", type=int, default=5, help="interleaved pairs (default: 5)")
    parser.add_argument("--git", default=os.environ.get("GIT", "git"), help="Git executable")
    parser.add_argument("--cargo", default="cargo", help="Cargo executable")
    args = parser.parse_args()
    if args.pairs < 1:
        parser.error("--pairs must be positive")

    repository = Path(__file__).resolve().parents[1]
    baseline = subprocess.run(
        [
            args.git,
            "-C",
            str(repository),
            "show",
            f"{args.baseline_ref}:crates/llir-syntax/src/parser.rs",
        ],
        capture_output=True,
        check=True,
    ).stdout
    candidate = (repository / "crates/llir-syntax/src/parser.rs").read_bytes()

    with tempfile.TemporaryDirectory(prefix="llir-parser-memory-ab-") as temporary:
        root = Path(temporary)
        projects = {
            "baseline": copy_project(repository, root / "baseline", baseline),
            "candidate": copy_project(repository, root / "candidate", candidate),
        }
        samples: dict[str, list[dict[str, int]]] = {"baseline": [], "candidate": []}
        for pair in range(args.pairs):
            order = ("baseline", "candidate") if pair % 2 == 0 else ("candidate", "baseline")
            for variant in order:
                metrics = run_benchmark(projects[variant], args.cargo)
                samples[variant].append(metrics)
                fields = " ".join(f"{key}={value}" for key, value in metrics.items())
                print(f"pair={pair + 1} {variant} {fields}")

    for metric in METRICS:
        medians = {
            variant: int(statistics.median(sample[metric] for sample in samples[variant]))
            for variant in ("baseline", "candidate")
        }
        change = (medians["candidate"] / medians["baseline"] - 1.0) * 100.0
        print(
            f"{metric}: baseline_median={medians['baseline']} "
            f"candidate_median={medians['candidate']} change_percent={change:.1f}%"
        )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
