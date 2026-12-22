#!/usr/bin/env python3
"""DOC07: Verify executable LLIR reference apps and dual-syntax (.llir/.llh) parity."""

from __future__ import annotations

import pathlib
import subprocess
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parent.parent
LLIRC_CANDIDATES = [
    ROOT / "target" / "debug" / ("llirc.exe" if sys.platform == "win32" else "llirc"),
    ROOT / "target" / "release" / ("llirc.exe" if sys.platform == "win32" else "llirc"),
]

# Reference apps and capability flags required to compile them.
REF_APPS = [
    ("examples/log_analyzer/main.llir", "fs"),
    ("examples/issue_tracker/main.llir", "fs,net,sqlite,env"),
    ("examples/notes_app/main.llir", "fs,sqlite"),
    ("examples/desktop_notes/main.llir", "sqlite"),
    ("examples/web_starter/main.llir", "fs,net,sqlite,env"),
    ("examples/web_htmx_starter/main.llir", "fs,net,sqlite,env"),
]

# Hardware / platform-specific samples explicitly documented as non-portable.
HARDWARE_ONLY = [
    "examples/android",
    "examples/gpu",
    "examples/sdl3",
]


def find_llirc() -> pathlib.Path:
    for cand in LLIRC_CANDIDATES:
        if cand.exists():
            return cand
    raise SystemExit("llirc binary not found in target/debug or target/release")


def run(cmd: list[str]) -> subprocess.CompletedProcess[str]:
    return subprocess.run(cmd, cwd=ROOT, text=True, capture_output=True)


def main() -> int:
    llirc = find_llirc()
    failures: list[str] = []

    with tempfile.TemporaryDirectory(prefix="llir_doc07_") as tmp:
        tmpdir = pathlib.Path(tmp)
        for rel_path, caps in REF_APPS:
            src = ROOT / rel_path
            if not src.exists():
                failures.append(f"MISSING: {rel_path}")
                continue
            slug = rel_path.replace("/", "_").replace(".llir", "")
            llh = tmpdir / f"{slug}.llh"
            back_llir = tmpdir / f"{slug}.back.llir"
            out_c = tmpdir / f"{slug}.c"

            # 1. Convert .llir -> .llh
            r = run([str(llirc), "convert", str(src), "--to", "human", "-o", str(llh)])
            if r.returncode != 0:
                failures.append(f"CONVERT_TO_LLH FAIL {rel_path}: {r.stderr.strip()}")
                continue

            # 2. Convert .llh -> .llir
            r = run([str(llirc), "convert", str(llh), "--to", "compact", "-o", str(back_llir)])
            if r.returncode != 0:
                failures.append(f"CONVERT_TO_LLIR FAIL {rel_path}: {r.stderr.strip()}")
                continue

            # 3. Emit C from both .llir and .llh
            r1 = run([str(llirc), "-c", f"--cap={caps}", str(src), "-o", str(out_c)])
            if r1.returncode != 0:
                failures.append(f"EMIT_C_LLIR FAIL {rel_path}: {r1.stderr.strip()}")
                continue
            c_llir = out_c.read_text(encoding="utf-8")

            r2 = run([str(llirc), "-c", f"--cap={caps}", str(llh), "-o", str(out_c)])
            if r2.returncode != 0:
                failures.append(f"EMIT_C_LLH FAIL {rel_path}: {r2.stderr.strip()}")
                continue
            c_llh = out_c.read_text(encoding="utf-8")

            if c_llir != c_llh:
                failures.append(f"PARITY_MISMATCH {rel_path}: emitted C differs between .llir and .llh")
                continue

            r3 = run([str(llirc), "-c", f"--cap={caps}", str(back_llir), "-o", str(out_c)])
            if r3.returncode != 0:
                failures.append(f"EMIT_C_ROUNDTRIP FAIL {rel_path}: {r3.stderr.strip()}")
                continue
            if c_llir != out_c.read_text(encoding="utf-8"):
                failures.append(f"ROUNDTRIP_MISMATCH {rel_path}: compact conversion changed emitted C")
                continue
            print(f"OK {rel_path} (caps={caps}, .llir/.llh/.llir C parity, {len(c_llir)} chars)")

    print(f"Hardware-dependent samples explicitly excluded: {', '.join(HARDWARE_ONLY)}")
    if failures:
        for f in failures:
            print(f"FAIL: {f}", file=sys.stderr)
        return 1
    print(f"DOC07 PASSED: {len(REF_APPS)}/{len(REF_APPS)} reference apps verified in both syntaxes.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
