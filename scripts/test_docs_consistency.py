#!/usr/bin/env python3
"""Negative test verifying scripts/check_docs_consistency.py catches status drift."""

from __future__ import annotations

import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def main() -> int:
    # 1. Current repo must pass.
    ok = subprocess.run(
        [sys.executable, str(ROOT / "scripts/check_docs_consistency.py")],
        capture_output=True,
        text=True,
        check=False,
    )
    if ok.returncode != 0:
        print(f"Expected clean consistency check to pass:\n{ok.stdout}\n{ok.stderr}")
        return 1

    # 2. Tampering a required marker in a copy must fail.
    with tempfile.TemporaryDirectory(prefix="llir_cons_neg_") as tmp:
        td = Path(tmp)
        for rel in (
            "scripts/check_docs_consistency.py",
            "docs/CAPABILITY_MANIFEST.json",
            "docs/LLIR_CAPABILITY_INVENTORY.md",
            "docs/LLIR_CODEBASE_SCORECARD_2026-12-18.md",
            "docs/LLIR_5_OF_5_PROGRAM.md",
            "docs/performance/f9-task-corpus-2026-12-18.md",
            "scripts/f9_task_corpus.py",
            "docs/performance/open-loop-linux-2026-12-18.md",
            "scripts/benchmark_open_loop_linux.py",
            ".agents/skills/llir/SKILL.md",
        ):
            src = ROOT / rel
            dst = td / rel
            dst.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(src, dst)
        for html in (ROOT / "website").glob("*.html"):
            dst = td / "website" / html.name
            dst.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(html, dst)
        shutil.copy2(ROOT / "website/llir-skill.md", td / "website/llir-skill.md")

        # Tamper a manifest-checked marker in docs/LLIR_CAPABILITY_INVENTORY.md.
        inv = td / "docs/LLIR_CAPABILITY_INVENTORY.md"
        inv.write_text(
            inv.read_text(encoding="utf-8").replace("Experimental ABI v2", "TAMPERED_ABI"),
            encoding="utf-8",
        )
        bad = subprocess.run(
            [sys.executable, str(td / "scripts/check_docs_consistency.py")],
            capture_output=True,
            text=True,
            check=False,
        )
        if bad.returncode == 0:
            print("Expected tampered consistency check to fail, but it passed")
            return 1

    print("Negative docs consistency test passed")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
