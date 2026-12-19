#!/usr/bin/env python3
"""Shared benchmark provenance collector and strict A4 JSON validator."""
from __future__ import annotations

import argparse
import datetime
import hashlib
import json
import platform
import re
import subprocess
import sys
from pathlib import Path
from typing import Any

HEX64_RE = re.compile(r"^[0-9a-f]{64}$", re.IGNORECASE)
HEX40_OR_64_RE = re.compile(r"^([0-9a-f]{40}|[0-9a-f]{64})$", re.IGNORECASE)

REQUIRED_PROVENANCE_FIELDS = (
    "schema_version",
    "timestamp_utc",
    "git_head",
    "git_dirty",
    "source_digest_sha256",
    "harness_version",
)


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as fh:
        for chunk in iter(lambda: fh.read(1 << 16), b""):
            h.update(chunk)
    return h.hexdigest()


def sha256_text(text: str) -> str:
    return hashlib.sha256(text.encode("utf-8")).hexdigest()


def git_state(repo_root: Path) -> tuple[str | None, bool | None]:
    try:
        head = subprocess.run(
            ["git", "-C", str(repo_root), "rev-parse", "HEAD"],
            capture_output=True,
            text=True,
            timeout=10,
            check=True,
        ).stdout.strip()
        dirty = subprocess.run(
            ["git", "-C", str(repo_root), "status", "--porcelain=v1"],
            capture_output=True,
            text=True,
            timeout=10,
            check=True,
        ).stdout.strip()
        return head, bool(dirty)
    except Exception:
        return None, None


def compute_source_digest(repo_root: Path, rel_paths: list[str] | None = None) -> str:
    h = hashlib.sha256()
    if rel_paths:
        for rel in sorted(rel_paths):
            p = repo_root / rel
            if p.is_file():
                h.update(f"{sha256_file(p)}  {rel}\n".encode("utf-8"))
        return h.hexdigest()
    # Default: hash Cargo.toml, Cargo.lock, and crates/llirc/src/*
    candidates = [repo_root / "Cargo.toml", repo_root / "Cargo.lock"]
    src_dir = repo_root / "crates" / "llirc" / "src"
    if src_dir.is_dir():
        candidates.extend(sorted(p for p in src_dir.rglob("*") if p.is_file()))
    for p in candidates:
        if p.is_file():
            rel = p.relative_to(repo_root).as_posix()
            h.update(f"{sha256_file(p)}  {rel}\n".encode("utf-8"))
    return h.hexdigest()


def collect_provenance(
    repo_root: Path,
    *,
    harness_version: str,
    binary_path: Path | None = None,
    fixture_paths: dict[str, Path] | None = None,
    source_paths: list[str] | None = None,
) -> dict[str, Any]:
    git_head, git_dirty = git_state(repo_root)
    data: dict[str, Any] = {
        "schema_version": 2,
        "timestamp_utc": datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "git_head": git_head,
        "git_dirty": git_dirty,
        "source_digest_sha256": compute_source_digest(repo_root, source_paths),
        "harness_version": harness_version,
        "platform": platform.platform(),
        "python": platform.python_version(),
    }
    if binary_path and binary_path.is_file():
        data["binary_sha256"] = sha256_file(binary_path)
    if fixture_paths:
        data["fixtures_sha256"] = {
            name: sha256_file(p) for name, p in sorted(fixture_paths.items()) if p.is_file()
        }
    return data


def validate_record(payload: dict[str, Any], *, require_clean: bool = False, min_samples: int = 1) -> list[str]:
    errors: list[str] = []
    if not isinstance(payload, dict):
        return ["top-level payload must be a JSON object"]

    prov = payload.get("provenance", payload)
    if not isinstance(prov, dict):
        return ["provenance field must be an object"]

    for field in REQUIRED_PROVENANCE_FIELDS:
        if field not in prov or prov[field] is None:
            errors.append(f"missing provenance field: {field}")

    sv = prov.get("schema_version")
    if not isinstance(sv, int) or sv < 2:
        errors.append(f"schema_version must be integer >= 2 (got {sv!r})")

    gh = prov.get("git_head")
    if not isinstance(gh, str) or not HEX40_OR_64_RE.match(gh):
        errors.append(f"git_head must be a 40- or 64-char hex commit SHA (got {gh!r})")

    gd = prov.get("git_dirty")
    if not isinstance(gd, bool):
        errors.append(f"git_dirty must be an explicit boolean (got {gd!r})")
    elif require_clean and gd:
        errors.append("dirty build rejected (--require-clean set)")

    sd = prov.get("source_digest_sha256")
    if not isinstance(sd, str) or not HEX64_RE.match(sd):
        errors.append(f"source_digest_sha256 must be 64 hex chars (got {sd!r})")

    if "binary_sha256" in prov and prov["binary_sha256"] is not None:
        if not isinstance(prov["binary_sha256"], str) or not HEX64_RE.match(prov["binary_sha256"]):
            errors.append("binary_sha256 must be 64 hex chars")

    # Output correctness & sample completeness checks
    if payload.get("output_valid") is False:
        errors.append("output_valid is false")
    for err_key in ("errors", "wrong_outputs", "drops"):
        val = payload.get(err_key)
        if isinstance(val, (int, float)) and val > 0:
            errors.append(f"{err_key} must be 0 (got {val})")

    samples = None
    for key in ("samples", "runs", "results", "fixtures"):
        if key in payload and isinstance(payload[key], (list, dict)):
            samples = payload[key]
            break
    if samples is not None and len(samples) < min_samples:
        errors.append(f"incomplete samples: got {len(samples)}, expected >= {min_samples}")
    elif min_samples > 0 and samples is None and "raw_samples" not in payload:
        errors.append("missing sample collection (samples/runs/results/fixtures)")

    return errors


def self_test() -> int:
    good = {
        "provenance": {
            "schema_version": 2,
            "timestamp_utc": "2026-12-19T12:00:00Z",
            "git_head": "b" * 40,
            "git_dirty": False,
            "source_digest_sha256": "a" * 64,
            "harness_version": "a4-test",
        },
        "output_valid": True,
        "errors": 0,
        "samples": [1.0, 1.1],
    }
    assert validate_record(good, require_clean=True, min_samples=2) == [], "good record rejected"

    bad_missing = {"samples": [1.0]}
    assert validate_record(bad_missing), "missing provenance accepted"

    bad_dirty = dict(good, provenance=dict(good["provenance"], git_dirty=True))
    assert validate_record(bad_dirty, require_clean=True), "dirty build accepted with --require-clean"

    bad_out = dict(good, output_valid=False)
    assert validate_record(bad_out), "wrong output accepted"

    bad_incomplete = dict(good, samples=[])
    assert validate_record(bad_incomplete, min_samples=1), "incomplete sample set accepted"

    print("benchmark_provenance self-test passed (5/5 cases)")
    return 0


def main() -> int:
    parser = argparse.ArgumentParser(description="Validate A4 benchmark provenance JSON files.")
    parser.add_argument("--validate", help="Path to JSON benchmark output to validate")
    parser.add_argument("--require-clean", action="store_true", help="Reject git_dirty=true")
    parser.add_argument("--min-samples", type=int, default=1, help="Minimum required sample count")
    parser.add_argument("--self-test", action="store_true", help="Run built-in validator tests")
    args = parser.parse_args()

    if args.self_test:
        return self_test()
    if not args.validate:
        parser.error("provide --validate <file> or --self-test")
    payload = json.loads(Path(args.validate).read_text(encoding="utf-8"))
    errs = validate_record(payload, require_clean=args.require_clean, min_samples=args.min_samples)
    if errs:
        for e in errs:
            print(f"INVALID: {e}", file=sys.stderr)
        return 1
    print(f"VALID: {args.validate}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
