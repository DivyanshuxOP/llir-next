#!/usr/bin/env python3
"""Repeat LLIR check workloads and summarize compiler phase timing JSON."""

import argparse
import json
import os
import platform
import shutil
import statistics
import subprocess
import sys
import tempfile
from pathlib import Path


def percentile(values, fraction):
    ordered = sorted(values)
    index = max(0, min(len(ordered) - 1, int((len(ordered) * fraction) + 0.999999) - 1))
    return ordered[index]


def write_source(path, text):
    path.write_bytes(text.encode("utf-8"))


def make_workloads(root, repository, include_examples=False):
    workloads = {}

    write_source(root / "small.llir", "(Ret 0)\n")
    workloads["small"] = root / "small.llir"

    for name, count in (("medium", 256), ("large", 2048)):
        lines = [f"(Set value_{index:05d} {index})" for index in range(count)]
        lines.append("(Ret 0)")
        path = root / f"{name}.llir"
        write_source(path, "\n".join(lines) + "\n")
        workloads[name] = path

    float_lines = [
        f"(Set float_value_{index:05d} {index}.125)" for index in range(2048)
    ]
    float_lines.append("(Ret 0)")
    float_path = root / "float_literals.llir"
    write_source(float_path, "\n".join(float_lines) + "\n")
    workloads["float_literals"] = float_path

    arithmetic_ops = ("+", "-", "*", "/", "%")
    arithmetic_lines = ["(Set accumulator 0)"]
    for index in range(2048):
        op = arithmetic_ops[index % len(arithmetic_ops)]
        arithmetic_lines.append(f"(Set accumulator ({op} accumulator 1))")
    arithmetic_lines.append("(Ret 0)")
    arithmetic_path = root / "integer_arithmetic.llir"
    write_source(arithmetic_path, "\n".join(arithmetic_lines) + "\n")
    workloads["integer_arithmetic"] = arithmetic_path

    nested_arithmetic_lines = ["(Do", "(Set accumulator 0)"]
    for index in range(2048):
        op = arithmetic_ops[index % len(arithmetic_ops)]
        nested_arithmetic_lines.append(f"(Set accumulator ({op} accumulator 1))")
    nested_arithmetic_lines.extend((")", "(Ret 0)"))
    nested_arithmetic_path = root / "integer_arithmetic_nested.llir"
    write_source(nested_arithmetic_path, "\n".join(nested_arithmetic_lines) + "\n")
    workloads["integer_arithmetic_nested"] = nested_arithmetic_path

    float_arithmetic_ops = ("+", "-", "*", "/")
    float_arithmetic_lines = ["(Set float_accumulator 0.125)"]
    for index in range(2048):
        op = float_arithmetic_ops[index % len(float_arithmetic_ops)]
        float_arithmetic_lines.append(
            f"(Set float_accumulator ({op} float_accumulator 1.125))"
        )
    float_arithmetic_lines.append("(Ret 0)")
    float_arithmetic_path = root / "float_arithmetic.llir"
    write_source(float_arithmetic_path, "\n".join(float_arithmetic_lines) + "\n")
    workloads["float_arithmetic"] = float_arithmetic_path

    imports = root / "imports"
    imports.mkdir()
    import_lines = []
    for module_index in range(8):
        module_name = f"module_{module_index}.llir"
        module_lines = [
            f"(Set module_{module_index}_value_{index:04d} {index})"
            for index in range(128)
        ]
        write_source(imports / module_name, "\n".join(module_lines) + "\n")
        import_lines.append(f'(Import "{module_name}")')
    import_lines.append("(Ret 0)")
    import_path = imports / "root.llir"
    write_source(import_path, "\n".join(import_lines) + "\n")
    workloads["imports"] = import_path

    if include_examples:
        for name in ("script_demo", "web_server", "webhook_relay", "sqlite_dashboard"):
            path = root / f"example_{name}.llir"
            shutil.copyfile(repository / "examples" / f"{name}.llir", path)
            workloads[f"example_{name}"] = path

    return workloads


def git_metadata(repository):
    try:
        revision = subprocess.run(
            ["git", "-C", str(repository), "rev-parse", "HEAD"],
            capture_output=True,
            text=True,
            check=True,
        ).stdout.strip()
        status = subprocess.run(
            ["git", "-C", str(repository), "status", "--porcelain"],
            capture_output=True,
            text=True,
            check=True,
        ).stdout
        return {"source_revision": revision, "working_tree_dirty": bool(status)}
    except (OSError, subprocess.SubprocessError):
        return {"source_revision": None, "working_tree_dirty": None}


def run_sample(llirc, source, mode, output_path=None):
    if mode == "compile":
        command = [str(llirc), str(source), "-o", str(output_path), "--timings=json"]
    else:
        command = [str(llirc), "check", str(source), "--timings=json"]
    result = subprocess.run(
        command,
        capture_output=True,
        text=True,
        check=False,
    )
    if result.returncode != 0:
        raise RuntimeError(
            f"llirc check failed for {source}:\nstdout:\n{result.stdout}\nstderr:\n{result.stderr}"
        )
    try:
        record = json.loads(result.stderr)
    except json.JSONDecodeError as error:
        raise RuntimeError(f"invalid timing JSON for {source}: {result.stderr!r}") from error
    if record.get("schema_version") != 1 or record.get("status") != "ok":
        raise RuntimeError(f"unsupported timing record for {source}: {record!r}")
    output_bytes = output_path.stat().st_size if mode == "compile" else None
    return record, output_bytes


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--llirc", required=True, type=Path, help="path to a built llirc executable")
    parser.add_argument("--runs", type=int, default=5, help="measured runs per workload (default: 5)")
    parser.add_argument("--warmups", type=int, default=1, help="discarded warmup runs per workload (default: 1)")
    parser.add_argument("--mode", choices=("check", "compile"), default="check", help="check only or compile/link (default: check)")
    parser.add_argument("--include-examples", action="store_true", help="add representative script, HTTP, relay, and SQLite examples")
    parser.add_argument("--output", type=Path, help="write full metadata and raw samples as JSON")
    args = parser.parse_args()
    if args.runs < 1 or args.warmups < 0:
        parser.error("--runs must be positive and --warmups must be non-negative")
    llirc = args.llirc.resolve()
    if not llirc.is_file():
        parser.error(f"llirc executable does not exist: {llirc}")

    repository = Path(__file__).resolve().parents[1]
    metadata = {
        "schema_version": 1,
        **git_metadata(repository),
        "compiler": str(llirc),
        "compiler_version": subprocess.run(
            [str(llirc), "--version"], capture_output=True, text=True, check=True
        ).stdout.strip(),
        "platform": platform.platform(),
        "processor": platform.processor(),
        "logical_cpu_count": os.cpu_count(),
        "python": platform.python_version(),
        "mode": args.mode,
        "corpus": "synthetic+examples" if args.include_examples else "synthetic",
        "runs": args.runs,
        "warmups": args.warmups,
        "workloads": {},
    }

    with tempfile.TemporaryDirectory(prefix="llir-compiler-bench-") as directory:
        workloads = make_workloads(Path(directory), repository, args.include_examples)
        for name, source in workloads.items():
            output_path = source.with_name(source.stem + (".bench.exe" if os.name == "nt" else ".bench"))
            output_sizes = []
            for _ in range(args.warmups):
                _, output_size = run_sample(llirc, source, args.mode, output_path)
                if output_size is not None:
                    output_sizes.append(output_size)
            samples = []
            for _ in range(args.runs):
                record, output_size = run_sample(llirc, source, args.mode, output_path)
                samples.append(record)
                if output_size is not None:
                    output_sizes.append(output_size)
            phase_names = samples[0]["phases_ns"].keys()
            summary = {}
            for phase in phase_names:
                values = [sample["phases_ns"][phase] for sample in samples]
                summary[phase] = {
                    "median_ns": int(statistics.median(values)),
                    "p95_ns": percentile(values, 0.95),
                    "samples_ns": values,
                }
            first = samples[0]
            metadata["workloads"][name] = {
                "source_bytes": first["counts"]["source_bytes"],
                "tokens": first["counts"]["tokens"],
                "generated_c_bytes": first["counts"]["generated_c_bytes"],
                "peak_rss_bytes_samples": [sample["peak_rss_bytes"] for sample in samples],
                "output_binary_bytes_samples": output_sizes[args.warmups :]
                if args.mode == "compile"
                else None,
                "runtime_cache_hit_samples": [sample.get("runtime_cache_hit") for sample in samples],
                "native_compiler": first.get("native_compiler"),
                "native_linker": first.get("native_linker"),
                "phases": summary,
            }

    output = json.dumps(metadata, indent=2, sort_keys=True)
    if args.output:
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(output + "\n", encoding="utf-8")
    print(output)
    return 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except (OSError, RuntimeError, subprocess.SubprocessError) as error:
        print(f"benchmark_compiler: {error}", file=sys.stderr)
        raise SystemExit(1)
