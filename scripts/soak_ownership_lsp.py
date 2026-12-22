"""Paired local LLIR editor soak. Requires psutil and a release llirc."""
import argparse
import hashlib
import json
import math
import os
from pathlib import Path
import subprocess
import threading
import time

import psutil


class Editor:
    def __init__(self, exe, enabled):
        env = os.environ.copy()
        env.pop("LLIR_LSP_OWNERSHIP", None)
        if enabled:
            env["LLIR_LSP_OWNERSHIP"] = "1"
        self.enabled = enabled
        self.child = subprocess.Popen([exe, "lsp"], stdin=subprocess.PIPE,
                                      stdout=subprocess.PIPE, env=env)
        self.proc = psutil.Process(self.child.pid)
        self.times = []
        self.count = 0

    def send(self, method, params, **extra):
        body = json.dumps(dict(jsonrpc="2.0", method=method, params=params, **extra)).encode()
        self.child.stdin.write(f"Content-Length: {len(body)}\r\n\r\n".encode() + body)
        self.child.stdin.flush()

    def read(self):
        headers = {}
        while True:
            line = self.child.stdout.readline()
            if not line:
                raise RuntimeError("LSP closed unexpectedly")
            if not line.strip():
                break
            key, value = line.decode().split(":", 1)
            headers[key.lower()] = value.strip()
        return json.loads(self.child.stdout.read(int(headers["content-length"])))

    def request(self, method, number):
        self.send(method, {}, id=number)
        reply = self.read()
        if reply.get("id") != number or "result" not in reply:
            raise RuntimeError(reply)

    def edit(self, action, index, version, text="", error=False):
        uri = f"file:///llir-soak-{index}.llir"
        doc = dict(uri=uri, version=version)
        params = dict(textDocument=doc)
        if action == "Open":
            doc.update(languageId="llir", text=text)
        elif action == "Change":
            params["contentChanges"] = [dict(text=text)]
        else:
            doc.pop("version")
        start = time.perf_counter()
        self.send("textDocument/did" + action, params)
        reply = self.read()
        elapsed = (time.perf_counter() - start) * 1000
        result = reply["params"]
        expected = [("llirc-ownership", "E_OWN_DOUBLE_FREE")] if error and self.enabled else []
        if (reply["method"] != "textDocument/publishDiagnostics" or result["uri"] != uri
                or [(d["source"], d["code"]) for d in result["diagnostics"]] != expected):
            raise RuntimeError(reply)
        if action == "Change":
            self.times.append(elapsed)
            self.count += 1

    def sample(self):
        mem = self.proc.memory_info()
        cpu = self.proc.cpu_times()
        times = sorted(self.times)
        self.times.clear()
        return dict(rss=mem.rss, peak_wset=getattr(mem, "peak_wset", None),
                    handles=self.proc.num_handles() if os.name == "nt" else self.proc.num_fds(),
                    cpu_s=cpu.user + cpu.system, edits=self.count,
                    interval_p95_ms=times[math.ceil(.95 * len(times))-1] if times else None)


def run(args, log):
    base = "".join(f"(Set h{i} (SBNew))\n(SBFree h{i})\n" for i in range(5000))
    editors = []
    watchdog = threading.Timer(args.seconds + 60, lambda: [e.child.kill() for e in editors
                                                           if e.child.poll() is None])
    watchdog.start()
    try:
        for enabled in (False, True):
            e = Editor(args.exe, enabled)
            editors.append(e)
            e.request("initialize", 1)
            e.send("initialized", {})
            e.edit("Open", 0, 1, base)
        start = time.monotonic()

        def record(phase):
            row = dict(phase=phase, seconds=round(time.monotonic()-start, 3),
                       off=editors[0].sample(), on=editors[1].sample())
            print(json.dumps(row), file=log, flush=True)

        record("open")
        tick = 0
        next_sample = 10
        while time.monotonic() - start < args.seconds:
            tick += 1
            for e in editors[::1 if tick % 2 else -1]:
                e.edit("Change", 0, tick+1, base + ("(SBFree h0)" if tick % 2 else f"(P {tick})"),
                       bool(tick % 2))
                if tick % 10 == 1:
                    slot = 1 + tick // 10 % 8
                    e.edit("Open", slot, 1, base[:base.index("(Set h100 ")] + "(SBFree h0)", True)
                    e.edit("Close", slot, 2)
            if time.monotonic() - start >= next_sample:
                record("active")
                next_sample += 10
            time.sleep(max(0, min(start + args.seconds, start + tick * .5) - time.monotonic()))
        record("end")
        for e in editors:
            e.edit("Close", 0, tick+2)
        record("closed")
        for e in editors:
            e.request("shutdown", 2)
            e.send("exit", {})
            if e.child.wait(timeout=5):
                raise RuntimeError("LSP shutdown failed")
        print(json.dumps(dict(phase="complete", edits_per_mode=tick)), file=log, flush=True)
    finally:
        watchdog.cancel()
        for e in editors:
            if e.child.poll() is None:
                e.child.kill()
            e.child.wait()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--exe", type=Path, required=True)
    parser.add_argument("--seconds", type=int, default=1800)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    if args.seconds < 1:
        parser.error("--seconds must be positive")
    with args.out.open("x", encoding="utf8") as log:
        print(json.dumps(dict(sha256=hashlib.sha256(args.exe.read_bytes()).hexdigest(),
                              duration=args.seconds, platform=os.name)), file=log)
        run(args, log)
