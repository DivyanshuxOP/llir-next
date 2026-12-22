import json
import subprocess
import sys
import threading
import time
import unittest
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path


class Handler(BaseHTTPRequestHandler):
    oversized = False

    def do_GET(self):
        body = {
            "/": b'name="csrf" value="test"',
            "/api/issues": b'{"ok":1,"count":0,"issues":[]}',
            "/api/healthz": b'{"ok":1,"service":"llir-issue-tracker","db":"ok"}',
            "/metrics": b"issue_tracker_total 0\n",
            "/static/style.css": b"/* LLIR issue tracker staging fixture */\nbody { color: #243247; background: #fff; }\n",
        }[self.path]
        if self.oversized and self.path == "/api/issues":
            body = b"x" * 1048577
        self.send_response(200)
        self.send_header("Set-Cookie", "session=test")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_POST(self):
        self.rfile.read(int(self.headers["Content-Length"]))
        self.send_response(302)
        self.send_header("Content-Length", "0")
        self.end_headers()

    def log_message(self, *args):
        pass


class MixedLoadTest(unittest.TestCase):
    def test_saturated_client_slots_are_counted(self):
        class SlowHandler(Handler):
            def do_GET(self):
                if self.path != "/":
                    time.sleep(.2)
                super().do_GET()

            def do_POST(self):
                time.sleep(.2)
                super().do_POST()

        with ThreadingHTTPServer(("127.0.0.1", 0), SlowHandler) as server:
            thread = threading.Thread(target=server.serve_forever, daemon=True)
            thread.start()
            try:
                command = [sys.executable, str(Path(__file__).with_name("staging_mixed_load.py")),
                           "--url", f"http://127.0.0.1:{server.server_port}", "--direct-http",
                           "--rate", "150", "--seconds", "1"]
                run = subprocess.run(command, capture_output=True, text=True, timeout=15)
                report = json.loads(run.stdout)
                self.assertEqual(run.returncode, 1)
                self.assertGreater(report["dropped"], 0)
                self.assertEqual(report["completed"] + report["dropped"], 150)
                self.assertTrue(report["drop_examples"])
                self.assertTrue(all(row["in_flight"] == 16 for row in report["drop_examples"]))
            finally:
                server.shutdown()
                thread.join()

    def test_loopback_and_oversized_response(self):
        server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            script = Path(__file__).with_name("staging_mixed_load.py")
            command = [sys.executable, str(script), "--url",
                       f"http://127.0.0.1:{server.server_port}", "--direct-http",
                       "--rate", "10", "--seconds", "1"]
            for oversized in (False, True):
                Handler.oversized = oversized
                run = subprocess.run(command, capture_output=True, text=True, timeout=15)
                report = json.loads(run.stdout)
                self.assertEqual(report["completed"], 10)
                self.assertEqual(report["dropped"], 0)
                self.assertEqual(report["errors"], 2 if oversized else 0)
                self.assertEqual(report["routes"]["/api/issues"]["errors"], report["errors"])
                self.assertEqual(set(report["routes"]), {"/issues", "/api/issues", "/api/healthz", "/metrics", "/static/style.css"})
                self.assertTrue(all(route["completed"] == 2 for route in report["routes"].values()))
                self.assertEqual(run.returncode, int(oversized))
        finally:
            Handler.oversized = False
            server.shutdown()
            server.server_close()
            thread.join()


if __name__ == "__main__":
    unittest.main()
