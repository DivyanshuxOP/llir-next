#!/usr/bin/env python3
"""Snapshot reviewed working-tree release inputs into a deterministic ZIP."""
import argparse
import hashlib
import json
import re
import subprocess
import sys
import zipfile
from pathlib import Path, PurePosixPath

from generate_a1_manifest import is_allowlisted, SENSITIVE_RE

EXTRA_PREFIXES = (
    "tools/gpu_friend/",
    "templates/android/tests/",
)
EXTRA_FILES = {
    *("docs/performance/" + name for name in (
        "m5-ownership-windows.json", "m5-ownership-wsl.json",
        "m6-lsp-windows.json", "m6-lsp-wsl.json",
        "oracle-churn-2026-12-20-final.txt", "DESK08_QUALIFICATION_2026-12-20.md",
        "DESK08_WINDOWS_2026-12-20.json", "DESK08_LINUX_2026-12-20.json",
        "DESK08_ENDURANCE_WINDOWS_2026-12-20.json", "DESK08_SMOKE_2026-12-20.json",
        "DESK08_LIFECYCLE_WINDOWS_2026-12-20.json", "DESK08_LIFECYCLE_LINUX_2026-12-20.json",
        "DESK08_PACING_LINUX_DUMMY_2026-12-20.json", "DESK08_RECOVERY_2026-12-20.json",
        "DESK08_RECOVERY_LINUX_2026-12-20.json", "DESK08_TREND_SMOKE_2026-12-20.json",
    )),
    "docs/audit/a3-staging-runbook.md",
    "docs/audit/rc2-android.md",
    "docs/audit/rc2-emulator.md",
    "docs/audit/rc2-wsl-soak.md",
    "docs/audit/rc2-wsl-soak.jsonl",
    "docs/audit/rc2-desktop-endurance.json",
    "docs/audit/rc2-tls-rotation.md",
    "docs/audit/release-input-review.md",
    "docs/release/RC2_PILOT_AND_RECOVERY.md",
    "docs/strategy/COMPARISON.md",
    "docs/strategy/GATES.csv",
    "docs/strategy/LLIR_NEXT.md",
    "docs/strategy/MEMORY_SAFETY_PLAN.md",
    "docs/strategy/RATTLE_INTERNALS.md",
    "scripts/test_tls_rotation.py",
    "scripts/test_tls_webhook_isolation.py",
    "scripts/test_stale_backup_drill.py",
    "scripts/test_ops05_stale_backup.py",
    "scripts/test_d2_resume_identity.py",
    "scripts/test_android_rc_lifecycle.py",
    "crates/llirc/tests/ownership_cache_equivalence.rs",
    *("docs/audit/a3/" + name for name in (
        "README.md", "counter-155bc63.md", "counter-grade.json",
        "counter-inputs.sha256", "grade.json", "inputs.sha256",
        "migration-inputs.sha256", "routes.json",
    )),
    "scripts/snapshot_release_candidate.py",
    "examples/ffi_pinned_adapter/adapter_v1.c",
    "scripts/a3_stage_alert.py",
    "scripts/check_a3_stage.py",
    "scripts/audit_llir_inventory.py",
    "scripts/test_a3_counter_qualification.py",
    "scripts/test_a3_stage_alert.py",
    "scripts/test_staging_mixed_load.py",
    "scripts/test_issue_counter.py",
    "scripts/bench_issue_metrics.py",
    "scripts/soak_ownership_lsp.py",
    "examples/issue_tracker/public/style.css",
    "templates/android/app/src/main/java/dev/llir/template/ScreenState.java",
    "scripts/check_strategy.py",
    "scripts/test_ffi_consumer.py",
    "scripts/test_release_attestation.py",
    "scripts/release_attestation.py",
    "scripts/qualify_desktop.py",
    "scripts/qualify_desktop_lifecycle.py",
    "scripts/qualify_desktop_recovery.py",
    "scripts/desktop_endurance.py",
    "scripts/qualify_tls_staging.py",
    "scripts/staging_mixed_load.py",
    "scripts/benchmark_ownership_release.py",
    "scripts/build_gpu_friend_kit.py",
    "scripts/probe_onnx_inference.py",
    "docs/release/REMAINING_GATE_EXECUTION.md",
}
DENIED = re.compile(
    r"(^|/)(nginx|target|build|dist|node_modules|\.gradle|__pycache__|"
    r"personal_ai_data|oracle_ports|test|scratch|exports?)(/|$)"
    r"|(^|/)[^/]*(discord_(dm|personal)_export|\.env)(\.|/|$)"
    r"|\.(pyc|pyo|zip|tar|gz|bak|p12|pfx|sqlite-wal|sqlite-shm)$",
    re.IGNORECASE,
)


def git(repo, *args):
    return subprocess.check_output(["git", "-C", str(repo), *args])


def safe_path(name):
    path = PurePosixPath(name)
    return (bool(name) and "\\" not in name and ":" not in name
            and not path.is_absolute() and all(p not in ("", ".", "..") for p in name.split("/"))
            and not any(ord(c) < 32 for c in name))


def selected(name, tracked):
    if (not safe_path(name) or SENSITIVE_RE.search(name) or DENIED.search(name)
            or name in {
                "docs/UPGRADE_SUMMARY_2026-12-14.md",
                "docs/performance/MEASUREMENT_LEDGER_2026-12-20.md",
                "docs/performance/ANDROID_DUAL_DEVICE_2026-12-20.md",
                "docs/superpowers/plans/2026-12-10-oracle-services-llir-migration.md",
                "docs/superpowers/specs/2026-12-10-oracle-services-llir-design.md",
            }
            or (name.startswith("docs/audit/") and name not in EXTRA_FILES)
            or "/.cxx/" in name):
        return False
    if tracked:
        return is_allowlisted(name) or name.startswith(EXTRA_PREFIXES)
    return (name in EXTRA_FILES or name.startswith(EXTRA_PREFIXES)
            or (name.startswith("crates/llirc/tests/") and name.endswith(".rs"))
            or (name.startswith("templates/android/app/src/") and name.endswith((".java", ".kt", ".xml")))
            )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repo", type=Path, default=Path("."))
    parser.add_argument("--output", type=Path, required=True, help="New ZIP path")
    args = parser.parse_args()
    repo = args.repo.resolve()
    output = args.output.resolve()
    head = git(repo, "rev-parse", "HEAD").decode().strip()
    def paths(*cmd):
        return set(git(repo, *cmd).decode("utf-8").rstrip("\0").split("\0")) - {""}
    tracked = paths("ls-files", "-z")
    untracked = paths("ls-files", "--others", "--exclude-standard", "-z")
    names = sorted(n for n in tracked | untracked if selected(n, n in tracked))
    if output.exists():
        parser.error("output already exists; choose a new path")
    entries = []
    contents = []
    modes = {}
    for record in git(repo, "ls-files", "--stage", "-z").split(b"\0"):
        if record:
            metadata, raw_name = record.split(b"\t", 1)
            modes[raw_name.decode()] = metadata.split()[0] == b"100755"
    for name in names:
        path = repo / name
        if path.is_symlink() or not path.resolve().is_relative_to(repo):
            raise ValueError(f"unsafe source path: {name}")
        if not path.exists() and name in tracked:
            continue  # tracked deletion in working tree
        if not path.is_file():
            raise ValueError(f"not a regular file: {name}")
        data = path.read_bytes()
        entries.append({"path": name, "size_bytes": len(data),
                        "sha256": hashlib.sha256(data).hexdigest()})
        executable = modes.get(name, bool(path.stat().st_mode & 0o111)
                               or name.endswith(".sh"))
        contents.append((name, data, executable))
    digest = hashlib.sha256()
    for entry in entries:
        digest.update(f'{entry["sha256"]}  {entry["path"]}\n'.encode())
    manifest = {"schema_version": 1, "git_head": head,
                "source_digest_sha256": digest.hexdigest(), "files": entries}
    manifest_bytes = (json.dumps(manifest, indent=2, ensure_ascii=False) + "\n").encode()
    output.parent.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(output, "x", compression=zipfile.ZIP_STORED) as archive:
        for name, data, executable in [("RELEASE_MANIFEST.json", manifest_bytes, False), *contents]:
            info = zipfile.ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0))
            info.create_system = 3
            info.external_attr = (0o100755 if executable else 0o100644) << 16
            archive.writestr(info, data)
    print(f"{len(entries)} files; source digest {digest.hexdigest()}; {output}")


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        sys.exit(str(error))
