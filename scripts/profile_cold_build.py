#!/usr/bin/env python3
"""PERF03: Measure exact LLIR emit vs clang -O2 compile vs link cold-build breakdown."""

from __future__ import annotations

import json
import pathlib
import statistics
import subprocess
import sys
import tempfile
import time

ROOT = pathlib.Path(__file__).resolve().parent.parent


def find_llirc() -> pathlib.Path:
    for p in (
        ROOT / "target" / "release" / ("llirc.exe" if sys.platform == "win32" else "llirc"),
        ROOT / "target" / "debug" / ("llirc.exe" if sys.platform == "win32" else "llirc"),
    ):
        if p.exists():
            return p
    raise SystemExit("llirc binary not found")


def main() -> int:
    llirc = find_llirc()
    cc = "clang" if sys.platform == "win32" else "cc"
    link_flags = ["-lws2_32", "-lgdi32", "-luser32"] if sys.platform == "win32" else ["-pthread", "-ldl", "-lm"]

    targets = [
        ("minimal", None, "none"),
        ("log_analyzer", ROOT / "examples/log_analyzer/main.llir", "fs"),
        ("notes_app", ROOT / "examples/notes_app/main.llir", "fs,sqlite"),
        ("issue_tracker", ROOT / "examples/issue_tracker/main.llir", "fs,net,sqlite,env"),
    ]

    print(f"compiler={llirc} cc={cc}")
    with tempfile.TemporaryDirectory(prefix="llir_perf03_") as tmp:
        td = pathlib.Path(tmp)
        minimal_src = td / "min.llir"
        minimal_src.write_text('(P "hi")\n', encoding="utf-8")

        rows = []
        for name, src, caps in targets:
            if src is None:
                src = minimal_src
            c_out = td / f"{name}.c"
            obj_out = td / f"{name}.o"
            exe_out = td / (f"{name}.exe" if sys.platform == "win32" else name)

            emit_ms, cc_ms, link_ms = [], [], []
            for _ in range(3):
                t0 = time.perf_counter()
                r1 = subprocess.run(
                    [str(llirc), "-c", f"--cap={caps}", str(src), "-o", str(c_out)],
                    cwd=ROOT,
                    capture_output=True,
                    text=True,
                )
                t1 = time.perf_counter()
                if r1.returncode != 0:
                    raise SystemExit(f"emit failed for {name}: {r1.stderr}")

                r2 = subprocess.run(
                    [cc, "-O2", "-std=c11", "-c", str(c_out), "-o", str(obj_out)],
                    capture_output=True,
                    text=True,
                )
                t2 = time.perf_counter()
                if r2.returncode != 0:
                    raise SystemExit(f"cc failed for {name}: {r2.stderr}")

                r3 = subprocess.run(
                    [cc, str(obj_out), "-o", str(exe_out), *link_flags],
                    capture_output=True,
                    text=True,
                )
                t3 = time.perf_counter()
                if r3.returncode != 0:
                    raise SystemExit(f"link failed for {name}: {r3.stderr}")

                emit_ms.append((t1 - t0) * 1000.0)
                cc_ms.append((t2 - t1) * 1000.0)
                link_ms.append((t3 - t2) * 1000.0)

            me, mc, ml = (
                statistics.median(emit_ms),
                statistics.median(cc_ms),
                statistics.median(link_ms),
            )
            tot = me + mc + ml
            row = {
                "name": name,
                "caps": caps,
                "c_bytes": c_out.stat().st_size,
                "exe_bytes": exe_out.stat().st_size,
                "emit_ms": round(me, 2),
                "cc_obj_ms": round(mc, 2),
                "link_ms": round(ml, 2),
                "total_ms": round(tot, 2),
                "emit_pct": round(100.0 * me / tot, 1),
                "cc_pct": round(100.0 * mc / tot, 1),
                "link_pct": round(100.0 * ml / tot, 1),
            }
            rows.append(row)
            print(json.dumps(row))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
