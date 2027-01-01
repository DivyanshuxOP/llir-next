import json
from pathlib import Path
import shutil
import ssl
import subprocess
import tempfile
import threading
import unittest
from http.server import BaseHTTPRequestHandler, HTTPServer
from unittest.mock import patch

from scripts import a3_stage_alert as alert


class ReceiptHandler(BaseHTTPRequestHandler):
    def do_POST(self):
        self.server.user_agents.append(self.headers.get("User-Agent"))
        self.server.receipts.append(json.loads(self.rfile.read(int(self.headers["Content-Length"]))))
        self.send_response(204)
        self.end_headers()

    def log_message(self, *args):
        pass


class AlertTest(unittest.TestCase):
    @unittest.skipUnless(shutil.which("openssl"), "OpenSSL required for local HTTPS")
    def test_https_receipts(self):
        with tempfile.TemporaryDirectory(prefix="llir-alert-test-") as directory:
            cert, key = Path(directory) / "cert.pem", Path(directory) / "key.pem"
            subprocess.run(["openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes",
                            "-keyout", str(key), "-out", str(cert), "-days", "1",
                            "-subj", "/CN=localhost", "-addext", "subjectAltName=DNS:localhost"],
                           check=True, capture_output=True, timeout=15)
            with HTTPServer(("127.0.0.1", 0), ReceiptHandler) as server:
                tls = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
                tls.load_cert_chain(cert, key)
                server.socket = tls.wrap_socket(server.socket, server_side=True)
                server.receipts = []
                server.user_agents = []
                thread = threading.Thread(target=server.serve_forever, daemon=True)
                thread.start()
                try:
                    env = {"A3_STAGE_WEBHOOK_URL": f"https://localhost:{server.server_port}/",
                           "SSL_CERT_FILE": str(cert), "NO_PROXY": "localhost,127.0.0.1"}
                    with patch.dict("os.environ", env):
                        firing = alert.deliver("wire-test", "firing")
                        resolved = alert.deliver("wire-test", "resolved", discord=True)
                    self.assertEqual(firing["http_status"], 204)
                    self.assertEqual(server.user_agents, ["LLIR-A3-Staging-Alert/1.0"] * 2)
                    self.assertEqual(server.receipts[0]["event_id"], firing["event_id"])
                    self.assertIn(resolved["event_id"], server.receipts[1]["content"])
                finally:
                    server.shutdown()
                    thread.join()

    def test_local_receipts(self):
        server = HTTPServer(("127.0.0.1", 0), ReceiptHandler)
        server.receipts = []
        server.user_agents = []
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            # Test transport only. Production endpoint validation requires HTTPS.
            with patch.object(alert, "endpoint", return_value=f"http://127.0.0.1:{server.server_port}/"):
                first = alert.deliver("local-test", "firing")
                second = alert.deliver("local-test", "resolved")
            self.assertEqual([r["state"] for r in server.receipts], ["firing", "resolved"])
            self.assertEqual([r["event_id"] for r in server.receipts], [first["event_id"], second["event_id"]])
            self.assertEqual(first["http_status"], 204)
        finally:
            server.shutdown()
            server.server_close()
            thread.join()

    def test_reject_insecure(self):
        with patch.dict("os.environ", {"A3_STAGE_WEBHOOK_URL": "http://example.invalid/"}):
            with self.assertRaises(alert.DeliveryError):
                alert.endpoint()

    def test_http_error_is_sanitized(self):
        error = alert.urllib.error.HTTPError("https://secret.invalid/token", 403, "secret", {}, None)
        with patch.object(alert.urllib.request, "build_opener") as opener:
            opener.return_value.open.side_effect = error
            with self.assertRaisesRegex(alert.DeliveryError, "^Webhook returned HTTP 403$"):
                alert.deliver("test", "firing", url="https://secret.invalid/token")


if __name__ == "__main__":
    unittest.main()
