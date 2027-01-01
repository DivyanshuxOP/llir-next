"""Exercise the desktop notes data path and interrupted SQLite transactions."""
import argparse
from contextlib import closing
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parent.parent


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--llirc", type=Path, default=ROOT / "target/release" / ("llirc.exe" if os.name == "nt" else "llirc"))
    parser.add_argument("--report", type=Path, required=True)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="llir-notes-recovery-") as tmp:
        root = Path(tmp)
        exe = root / ("notes.exe" if os.name == "nt" else "notes")
        subprocess.run([str(args.llirc.resolve()), str(ROOT / "examples/desktop_notes/main.llir"),
                        "--cap=sqlite", "-o", str(exe)], cwd=ROOT, check=True)
        env = dict(os.environ, LLIR_FS_ROOT=str(root))

        def run_notes():
            result = subprocess.run([str(exe)], cwd=root, env=env, capture_output=True, text=True, timeout=30)
            if result.returncode or "DESKTOP_NOTES_OK:" not in result.stdout:
                raise RuntimeError(f"notes failed: {result.stdout} {result.stderr}")

        def state():
            with closing(sqlite3.connect(root / "desktop_notes.db")) as db:
                return (db.execute("PRAGMA integrity_check").fetchone()[0],
                        db.execute("SELECT id,title,body FROM dnotes ORDER BY id").fetchall())

        run_notes()
        integrity, before = state()
        if integrity != "ok" or len(before) < 2:
            raise RuntimeError("initial notes missing")
        child = subprocess.Popen([sys.executable, "-c",
            "import sqlite3,sys; c=sqlite3.connect(sys.argv[1]); "
            "c.execute('BEGIN IMMEDIATE'); "
            "c.execute(\"INSERT INTO dnotes(title,body,updated_at) VALUES ('uncommitted','probe',0)\"); "
            "print('READY',flush=True); sys.stdin.read()", str(root / "desktop_notes.db")],
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
        try:
            if child.stdout.readline().strip() != "READY":
                raise RuntimeError("transaction probe failed to start")
        finally:
            child.kill()
            child.communicate(timeout=10)
        integrity, after = state()
        if integrity != "ok" or after != before:
            raise RuntimeError("interrupted transaction changed committed notes")
        run_notes()
        integrity, restarted = state()
        if integrity != "ok" or restarted[:len(before)] != before or len(restarted) <= len(before):
            raise RuntimeError("restart did not preserve notes")
        report = {"initial_notes": len(before), "interrupted_transaction_rolled_back": True,
                  "restart_preserved_notes": True, "final_notes": len(restarted), "integrity": integrity,
                  "scope": "headless notes and SQLite transaction interruption"}
        args.report.parent.mkdir(parents=True, exist_ok=True)
        args.report.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
        print(args.report)


if __name__ == "__main__":
    main()
