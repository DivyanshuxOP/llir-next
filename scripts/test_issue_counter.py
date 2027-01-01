"""Exercise issue tracker counter migration and persistence on loopback."""
from contextlib import closing
import http.client
import os
from pathlib import Path
import socket
import sqlite3
import subprocess
import tempfile
import time
import unittest

ROOT = Path(__file__).resolve().parents[1]


class IssueCounterTest(unittest.TestCase):
    def test_migration_mutations_and_restart(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            binary = root / ("tracker.exe" if os.name == "nt" else "tracker")
            compiler = os.environ.get("LLIRC", str(ROOT / "target" / "release" / ("llirc.exe" if os.name == "nt" else "llirc")))
            subprocess.run([compiler, str(ROOT / "examples/issue_tracker/main.llir"),
                            "--fast", "--cap=fs,net,sqlite,env", "-o", str(binary)],
                           cwd=ROOT, check=True, timeout=120)
            db_path = root / "issues.db"
            with closing(sqlite3.connect(db_path)) as db, db:
                db.execute("CREATE TABLE issues (id INTEGER PRIMARY KEY AUTOINCREMENT, title TEXT NOT NULL, status TEXT NOT NULL DEFAULT 'open')")
                db.executemany("INSERT INTO issues(title) VALUES (?)", [("one",), ("two",)])

            def metric(port, expected):
                conn = http.client.HTTPConnection("127.0.0.1", port, timeout=2)
                try:
                    conn.request("GET", "/metrics", headers={"Connection": "close"})
                    response = conn.getresponse()
                    body = response.read(4096).decode()
                    self.assertEqual(response.status, 200, body)
                    self.assertIn(f"issue_tracker_total {expected}", body.splitlines())
                finally:
                    conn.close()

            def start(expected):
                with socket.socket() as sock:
                    sock.bind(("127.0.0.1", 0))
                    port = sock.getsockname()[1]
                env = dict(os.environ, WEB_PORT=str(port), WEB_HOST="127.0.0.1",
                           WEB_ENV="dev", LLIR_FS_ROOT=directory, WEB_DB="issues.db",
                           LLIR_SERVE_WORKERS="2")
                process = subprocess.Popen([str(binary)], cwd=directory, env=env)
                try:
                    deadline = time.monotonic() + 10
                    while True:
                        try:
                            metric(port, expected)
                            return process, port
                        except (ConnectionRefusedError, ConnectionResetError):
                            if process.poll() is not None or time.monotonic() >= deadline:
                                raise
                            time.sleep(.05)
                except BaseException:
                    process.terminate()
                    process.wait(timeout=5)
                    raise

            def stop(process):
                process.terminate()
                try:
                    process.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    process.kill()
                    process.wait()

            # Simulate an incompatible partial migration. Failed initialization
            # must leave the preexisting database unchanged.
            with closing(sqlite3.connect(db_path)) as db, db:
                db.execute("CREATE TABLE issue_meta (wrong_column TEXT)")
            with socket.socket() as sock:
                sock.bind(("127.0.0.1", 0))
                failed_port = sock.getsockname()[1]
            env = dict(os.environ, WEB_PORT=str(failed_port), WEB_HOST="127.0.0.1",
                       WEB_ENV="dev", LLIR_FS_ROOT=directory, WEB_DB="issues.db")
            failed = subprocess.run([str(binary)], cwd=directory, env=env,
                                    capture_output=True, timeout=10)
            self.assertNotEqual(failed.returncode, 0)
            with closing(sqlite3.connect(db_path)) as db, db:
                self.assertEqual(db.execute("SELECT COUNT(*) FROM issues").fetchone()[0], 2)
                self.assertEqual(db.execute("SELECT COUNT(*) FROM sqlite_master WHERE type='trigger' AND tbl_name='issues'").fetchone()[0], 0)
                db.execute("DROP TABLE issue_meta")
            process, port = start(2)
            try:
                with closing(sqlite3.connect(db_path)) as db, db:
                    db.execute("INSERT INTO issues(title) VALUES ('three')")
                    db.execute("DELETE FROM issues WHERE id = 1")
                    db.execute("DELETE FROM issues WHERE id = 999")
                    db.execute("UPDATE issues SET title = 'updated' WHERE id = 2")
                    db.commit()
                    db.execute("INSERT INTO issues(title) VALUES ('rolled back')")
                    db.rollback()
                metric(port, 2)
                with closing(sqlite3.connect(db_path)) as db, db:
                    db.execute("DELETE FROM issues WHERE id = 2")
                metric(port, 1)
            finally:
                stop(process)
            with closing(sqlite3.connect(db_path)) as db, db:
                db.execute("UPDATE issue_meta SET value = 999 WHERE key = 'total'")
            process, port = start(1)
            try:
                with closing(sqlite3.connect(db_path)) as db, db:
                    db.execute("INSERT INTO issues(title) VALUES ('after restart')")
                metric(port, 2)
            finally:
                stop(process)


if __name__ == "__main__":
    unittest.main()
