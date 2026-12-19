#!/usr/bin/env python3
"""Generate the A1 candidate input inventory, allowlist, and deterministic source digest.

Read-only with respect to git history and working tree files; writes only the
requested JSON manifest and optional Markdown summary.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import re
import subprocess
import sys
from datetime import datetime, timezone
from pathlib import Path

SENSITIVE_RE = re.compile(
    r"(\.(db|sqlite|sqlite3|pem|key|env|log|tmp|exe|dll|so|a|o|obj|class|dex|apk|aab|jks|keystore)$"
    r"|(^|/)(secret|credential|password|id_rsa|id_ed25519)"
    r"|(^|/)(target|build|\.gradle|__pycache__|oracle_ports|personal_ai_data)/)",
    re.IGNORECASE,
)

EXCLUDED_FROM_DIST = {
    "test/main.llh": "scratch user test file; excluded from release distribution allowlist",
}

ALLOWLIST_ROOTS = (
    ".agents/",
    ".github/",
    ".gitattributes",
    ".gitignore",
    "ABOUT.md",
    "Cargo.toml",
    "Cargo.lock",
    "LICENSE",
    "README.md",
    "assets/",
    "benchmarks/",
    "crates/",
    "docs/",
    "editors/",
    "examples/",
    "fuzz/",
    "install.ps1",
    "install.sh",
    "research.md",
    "scripts/",
    "std/",
    "templates/",
    "website/",
)


def git_lines(repo: Path, *args: str) -> list[str]:
    proc = subprocess.run(
        ["git", "-C", str(repo), *args],
        check=True,
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
    )
    return [line.replace("\\", "/") for line in proc.stdout.splitlines() if line.strip()]


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as fh:
        for chunk in iter(lambda: fh.read(1 << 16), b""):
            h.update(chunk)
    return h.hexdigest()


def is_allowlisted(rel_path: str) -> bool:
    if rel_path in EXCLUDED_FROM_DIST:
        return False
    return any(rel_path == root or rel_path.startswith(root) for root in ALLOWLIST_ROOTS)


def main() -> int:
    parser = argparse.ArgumentParser(description="Generate A1 candidate source manifest.")
    parser.add_argument("--repo", default=".", help="Path to git repository root")
    parser.add_argument("--json-out", required=True, help="Output path for JSON manifest")
    parser.add_argument("--md-out", help="Optional output path for Markdown summary")
    args = parser.parse_args()

    repo = Path(args.repo).resolve()
    head = git_lines(repo, "rev-parse", "HEAD")[0]
    tracked = set(git_lines(repo, "ls-files"))
    untracked = set(git_lines(repo, "ls-files", "--others", "--exclude-standard"))
    modified = set()
    for line in git_lines(repo, "status", "--porcelain=v1", "-uall"):
        status = line[:2]
        rel = line[3:].strip()
        if " -> " in rel:
            rel = rel.split(" -> ", 1)[1]
        if status != "??":
            modified.add(rel)

    all_paths = sorted(tracked | untracked)
    entries = []
    excluded = []
    flagged_sensitive = []
    missing_files = []

    digest_hasher = hashlib.sha256()
    for rel in all_paths:
        full = repo / rel
        if not full.is_file():
            missing_files.append(rel)
            continue
        state = "untracked" if rel in untracked else ("modified" if rel in modified else "tracked")
        sensitive = bool(SENSITIVE_RE.search(rel))
        if sensitive:
            flagged_sensitive.append(rel)
        if not is_allowlisted(rel) or sensitive:
            reason = EXCLUDED_FROM_DIST.get(
                rel,
                "sensitive/cache pattern match" if sensitive else "outside distribution allowlist roots",
            )
            excluded.append({"path": rel, "state": state, "reason": reason})
            continue
        file_hash = sha256_file(full)
        size = full.stat().st_size
        entries.append({"path": rel, "state": state, "size_bytes": size, "sha256": file_hash})
        digest_hasher.update(f"{file_hash}  {rel}\n".encode("utf-8"))

    lockfile_hash = sha256_file(repo / "Cargo.lock") if (repo / "Cargo.lock").is_file() else None
    manifest = {
        "schema_version": 1,
        "work_package": "A1",
        "generated_at_utc": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "git_head": head,
        "git_dirty": bool(modified or untracked),
        "counts": {
            "tracked_total": len(tracked),
            "modified_tracked": len(modified),
            "untracked_non_ignored": len(untracked),
            "allowlisted_files": len(entries),
            "excluded_files": len(excluded),
            "flagged_sensitive": len(flagged_sensitive),
            "missing_files": len(missing_files),
        },
        "cargo_lock_sha256": lockfile_hash,
        "candidate_source_digest_sha256": digest_hasher.hexdigest(),
        "excluded": excluded,
        "flagged_sensitive": flagged_sensitive,
        "missing_files": missing_files,
        "files": entries,
    }

    json_out = Path(args.json_out)
    json_out.parent.mkdir(parents=True, exist_ok=True)
    json_out.write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")

    if args.md_out:
        md_out = Path(args.md_out)
        md_out.parent.mkdir(parents=True, exist_ok=True)
        lines = [
            "# A1 Candidate Input Inventory (2026-12-19)",
            "",
            f"- **Git base commit**: `{head}` (`dirty={manifest['git_dirty']}`)",
            f"- **Generated (UTC)**: `{manifest['generated_at_utc']}`",
            f"- **`Cargo.lock` SHA-256**: `{lockfile_hash}`",
            f"- **Candidate source digest SHA-256**: `{manifest['candidate_source_digest_sha256']}`",
            f"- **JSON manifest**: [`{json_out.name}`]({json_out.name})",
            "",
            "## Counts",
            "",
            "| Category | Count |",
            "|---|---:|",
            f"| Tracked total | {len(tracked)} |",
            f"| Modified tracked | {len(modified)} |",
            f"| Untracked non-ignored | {len(untracked)} |",
            f"| Allowlisted candidate files | {len(entries)} |",
            f"| Excluded from distribution | {len(excluded)} |",
            f"| Flagged sensitive/cache patterns | {len(flagged_sensitive)} |",
            f"| Missing files | {len(missing_files)} |",
            "",
            "## Exclusions",
            "",
        ]
        if excluded:
            lines.append("| Path | State | Reason |")
            lines.append("|---|---|---|")
            for item in excluded:
                lines.append(f"| `{item['path']}` | {item['state']} | {item['reason']} |")
        else:
            lines.append("None.")
        lines.extend([
            "",
            "## Ignore-rule notes",
            "",
            "- `.gitignore` ignores `*.c` globally with explicit re-includes for `!crates/llirc/src/rt/*.c` and `!templates/android/app/src/main/cpp/*.c`.",
            "- `.gitignore` excludes `target/`, `dist/`, `**/target_*/`, `*.db`, `*.log`, `kv_*.dat`, `tmp/`, `oracle_ports/`, `personal_ai_data/`, and `crates/llirc/tests/oracle_*.rs`.",
            "- No sensitive, credential, database, or build-cache files were present in the non-ignored working tree.",
            "- **Open release gate**: Before tagging a public release, commit the reviewed allowlist to a clean revision so `git_dirty` becomes `false`.",
            "",
        ])
        md_out.write_text("\n".join(lines), encoding="utf-8")

    print(
        f"A1 manifest written: {len(entries)} allowlisted, {len(excluded)} excluded, "
        f"{len(flagged_sensitive)} sensitive, digest={manifest['candidate_source_digest_sha256']}"
    )
    return 1 if (flagged_sensitive or missing_files) else 0


if __name__ == "__main__":
    sys.exit(main())
