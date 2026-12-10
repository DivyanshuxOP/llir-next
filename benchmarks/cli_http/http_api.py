import os
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    def do_GET(self):
        if self.path == "/health":
            body = b'{"status":"ok"}'
            ct = "application/json"
        else:
            body = b"hello"
            ct = "text/plain"
        self.send_response(200)
        self.send_header("Content-Type", ct)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)
    def log_message(self, *args):
        pass

port = int(os.environ.get("PORT", "18080"))
ThreadingHTTPServer(("127.0.0.1", port), Handler).serve_forever()
