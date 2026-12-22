"""Compare M5 instrumented checks or M6 unmodified release LSP sessions in a disposable Git snapshot."""
import argparse
import hashlib
import json
import math
import os
from pathlib import Path
import platform
from statistics import median
import subprocess as sp
import tempfile
import threading
import time
import zipfile

ROOT = Path(__file__).resolve().parents[1]
WINDOWS = os.name == "nt"


def build(root, live_lsp):
    rev = sp.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip()
    archive = root / "snapshot.zip"
    sp.run(["git", "archive", "--format=zip", "-o", archive, rev, "Cargo.lock",
            "Cargo.toml", "crates", "templates", "std", "examples"], cwd=ROOT, check=True)
    with zipfile.ZipFile(archive) as z:
        z.extractall(root)
    for name, anchor, prefix in [] if live_lsp else [
        ("main.rs", "    if check_mode {\n        let codegen_started", "llirc"),
        ("lsp.rs", "            if let Err(err) =\n                Compiler::emit_thin_c_with_caps(&program", "crate"),
    ]:
        path = root / "crates/llirc/src" / name
        src = path.read_text(encoding="utf8")
        if src.count(anchor) != 1:
            raise RuntimeError(f"Check instrumentation anchor in {name}")
        probe = f"""
        if std::env::var("M5_PASS").as_deref() == Ok("on") {{
            std::hint::black_box({prefix}::ownership::analyze_strbuf_ownership(&program, Some(&spans)));
        }}
"""
        path.write_text(src.replace(anchor, probe + anchor), encoding="utf8")
    sp.run(["cargo", "build", "--release", "--locked", "--offline", "-p", "llirc"],
           cwd=root, env=dict(os.environ, CARGO_TARGET_DIR=str(root / "target")), check=True)
    return rev, root / "target/release" / ("llirc.exe" if WINDOWS else "llirc")


def check(exe, path, mode):
    cmd = [exe, "check", path]
    rss = path.with_suffix(".rss")
    if not WINDOWS:
        cmd = ["/usr/bin/time", "-f", "%M", "-o", rss, *cmd]
    start = time.perf_counter_ns()
    with sp.Popen(cmd, env=dict(os.environ, M5_PASS=mode), stdout=sp.DEVNULL) as proc:
        if proc.wait(timeout=30 if WINDOWS else None):
            raise RuntimeError(f"check failed for {path}")
        elapsed = (time.perf_counter_ns() - start) / 1e6
        if WINDOWS:
            from benchmark_m4_desktop import win_peak_rss_bytes
            peak = win_peak_rss_bytes(int(proc._handle))
        else:
            peak = int(rss.read_text()) * 1024
        if not peak:
            raise RuntimeError("missing peak memory")
        return elapsed, peak


def edit_session(exe, path, mode, live_lsp):
    env = dict(os.environ, M5_PASS=mode)
    env.pop("LLIR_LSP_OWNERSHIP", None)
    if live_lsp and mode == "on":
        env["LLIR_LSP_OWNERSHIP"] = "1"
    with sp.Popen([exe, "lsp"], stdin=sp.PIPE, stdout=sp.PIPE,
                  env=env) as p:
        timer = threading.Timer(40, p.kill)
        timer.start()

        def send(method, params, **extra):
            data = json.dumps(dict(jsonrpc="2.0", method=method, params=params, **extra)).encode()
            p.stdin.write(f"Content-Length: {len(data)}\r\n\r\n".encode() + data)
            p.stdin.flush()

        def read():
            headers = {}
            while True:
                line = p.stdout.readline()
                if not line:
                    raise RuntimeError("LSP closed or timed out")
                if not line.strip():
                    break
                key, value = line.decode().split(":", 1)
                headers[key.lower()] = value.strip()
            return json.loads(p.stdout.read(int(headers["content-length"])))

        try:
            send("initialize", {}, id=1)
            if read().get("id") != 1:
                raise RuntimeError("initialize failed")
            send("initialized", {})
            uri = path.as_uri()
            source = path.read_text(encoding="utf8")
            samples = []
            for i in range(111):
                doc = dict(uri=uri, version=i + 1)
                text = source + f"\n(Set editValue {i})\n"
                expected = []
                if live_lsp and path.stem == "ffi":
                    expected = ["E_OWN_LEAK"]
                if path.stem == "functions40":
                    text = source.replace("EDIT_SLOT", "(SBFree h)" if i % 2 else "")
                    if i % 2:
                        expected = ["E_OWN_DOUBLE_FREE"]
                if mode == "off":
                    expected = []
                start = time.perf_counter_ns()
                if i == 0:
                    send("textDocument/didOpen", dict(textDocument=dict(doc, text=text, languageId="llir")))
                else:
                    send("textDocument/didChange", dict(textDocument=doc, contentChanges=[dict(text=text)]))
                msg = read()
                ms = (time.perf_counter_ns() - start) / 1e6
                if (msg.get("method") != "textDocument/publishDiagnostics" or
                        msg["params"]["uri"] != uri or [(d["source"], d["code"]) for d in msg["params"]["diagnostics"]] !=
                        [("llirc-ownership", code) for code in expected]):
                    raise RuntimeError(msg)
                if i > 10:
                    samples.append(ms)
            send("shutdown", {}, id=2)
            if read().get("id") != 2:
                raise RuntimeError("shutdown failed")
            send("exit", {})
            if p.wait(timeout=5):
                raise RuntimeError("LSP failed")
            return samples
        finally:
            timer.cancel()
            if p.poll() is None:
                p.kill()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--live-lsp", action="store_true", help="Use the unmodified release LSP and validate published diagnostics")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="m5-paired-") as tmp:
        root = Path(tmp)
        rev, exe = build(root, args.live_lsp)
        report = dict(live_lsp=args.live_lsp, revision=rev, platform=platform.platform(), rustc=sp.check_output(
            ["rustc", "-V"], text=True).strip(), compiler_sha256=hashlib.sha256(exe.read_bytes()).hexdigest(),
            workloads={})
        fixtures = {
            "alias40": "".join(f"(Set a{i} (SBNew)) (Set b{i} a{i}) (SBFree b{i})\n" for i in range(40)),
            "branch30": "".join(f"(Set a{i} (SBNew)) (If (== (SBLen a{i}) 0) (SBFree a{i}) (SBFree a{i}))\n" for i in range(30)),
            "ffi": (root / "examples/ffi_pinned_adapter/main.llir").read_text(encoding="utf8"),
        }
        if args.live_lsp:
            fixtures["functions40"] = "".join(
                f"(Fn f{i} () -> Int (Set h (SBNew)) (SBFree h) "
                + ("EDIT_SLOT" if i == 20 else "") + " (Ret 0))\n"
                for i in range(40))
        for name, source in fixtures.items():
            path = root / (name + ".llir")
            path.write_text(source, encoding="utf8")
            raw = {m: dict(check_ms=[], peak_bytes=[], edit_ms=[]) for m in ("off", "on")}
            if args.live_lsp:
                raw = {m: dict(edit_ms=[]) for m in ("off", "on")}
            for i in range(0 if args.live_lsp else 17):
                for mode in (("off", "on") if i % 2 == 0 else ("on", "off")):
                    ms, peak = check(exe, path, mode)
                    if i >= 2:
                        raw[mode]["check_ms"].append(ms)
                        raw[mode]["peak_bytes"].append(peak)
            for mode in ("off", "on", "on", "off"):
                raw[mode]["edit_ms"].extend(edit_session(exe, path, mode, args.live_lsp))
            summary = {}
            for key in raw["off"]:
                fn = median if key != "edit_ms" else lambda a: sorted(a)[math.ceil(.95 * len(a)) - 1]
                a, b = (fn(raw[m][key]) for m in ("off", "on"))
                summary[key] = dict(off=a, on=b, delta_pct=round(100 * (b/a - 1), 2))
            print(name, summary, flush=True)
            report["workloads"][name] = dict(summary=summary, samples=raw)
        args.out.write_text(json.dumps(report, indent=2) + "\n", encoding="utf8")


if __name__ == "__main__":
    main()
