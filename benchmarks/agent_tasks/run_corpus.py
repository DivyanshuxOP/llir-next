#!/usr/bin/env python3
"""Automated M0 Agent-Task Corpus acceptance harness (T1-T5)."""

import json
import os
import platform
import shutil
import socket
import subprocess
import tempfile
import time
import urllib.error
import urllib.request
from pathlib import Path


def find_llirc(repo_root: Path) -> str:
    if os.environ.get("LLIRC"):
        return os.environ["LLIRC"]
    exe = "llirc.exe" if platform.system() == "Windows" else "llirc"
    candidates = [
        shutil.which("llirc"),
        repo_root / "target" / "release" / exe,
        Path.home() / ".local" / "bin" / exe,
    ]
    for cand in candidates:
        if cand and Path(cand).is_file():
            return str(cand)
    raise FileNotFoundError("Could not locate llirc binary")


def free_port() -> int:
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as s:
        s.bind(("127.0.0.1", 0))
        return int(s.getsockname()[1])


def check_json(llirc: str, src: Path, extra_args: list[str] | None = None) -> dict:
    cmd = [llirc, "check", "--diagnostics=json", str(src)]
    if extra_args:
        cmd.extend(extra_args)
    res = subprocess.run(cmd, capture_output=True, text=True)
    for stream in (res.stdout, res.stderr):
        for line in stream.splitlines():
            line = line.strip()
            if line.startswith("{"):
                return json.loads(line)
    raise RuntimeError(f"No JSON diagnostic from {cmd}: stdout={res.stdout!r}, stderr={res.stderr!r}")


def run_t1(llirc: str, tmp: Path, ext: str) -> dict:
    src = tmp / "t1_sum.llir"
    exe = tmp / f"t1_sum{ext}"
    src.write_text(
        '(If (< (ArgCount) 2) (Ret 1))\n'
        '(Set n (Int (ArgGet 1)))\n'
        '(If (<= n 0) (Ret 1))\n'
        '(Set acc 0)\n'
        '(For i 1 (+ n 1) (Set acc (+ acc i)))\n'
        '(P (Cat (Str acc) "\\n"))\n'
        '(Ret 0)\n',
        encoding="utf-8",
    )
    diag = check_json(llirc, src)
    assert diag.get("status") == "ok", diag
    t0 = time.perf_counter()
    subprocess.run([llirc, str(src), "-o", str(exe)], check=True, capture_output=True)
    compile_ms = (time.perf_counter() - t0) * 1000.0
    ok_run = subprocess.run([str(exe), "10"], capture_output=True, text=True, check=True)
    assert ok_run.stdout.strip() == "55", ok_run.stdout
    bad_run = subprocess.run([str(exe), "0"], capture_output=True, text=True)
    assert bad_run.returncode == 1, bad_run.returncode
    return {"task": "T1", "status": "ok", "src_bytes": src.stat().st_size, "compile_ms": round(compile_ms, 1)}


def run_t2(llirc: str, tmp: Path, ext: str) -> dict:
    sandbox = tmp / "t2_root"
    sandbox.mkdir()
    (sandbox / "data.json").write_text('{"name":"llir","count":7}', encoding="utf-8")
    src = tmp / "t2_json.llir"
    exe = tmp / f"t2_json{ext}"
    src.write_text(
        '(Set raw (FR "data.json"))\n'
        '(Set name (JGet raw "name"))\n'
        '(Set cnt (JGet raw "count"))\n'
        '(P (Cat name ":" cnt "\\n"))\n'
        '(Ret 0)\n',
        encoding="utf-8",
    )
    diag = check_json(llirc, src, ["--cap=fs"])
    assert diag.get("status") == "ok", diag
    t0 = time.perf_counter()
    subprocess.run(
        [llirc, str(src), "--cap=fs", f"--fs-root={sandbox}", "-o", str(exe)],
        check=True,
        capture_output=True,
    )
    compile_ms = (time.perf_counter() - t0) * 1000.0
    run = subprocess.run([str(exe)], cwd=str(sandbox), capture_output=True, text=True, check=True)
    assert run.stdout.strip() == "llir:7", run.stdout
    return {"task": "T2", "status": "ok", "src_bytes": src.stat().st_size, "compile_ms": round(compile_ms, 1)}


def run_t3(llirc: str, tmp: Path, ext: str) -> dict:
    port = free_port()
    src = tmp / "t3_api.llir"
    exe = tmp / f"t3_api{ext}"
    src.write_text(
        f'(Serve "127.0.0.1" {port}\n'
        '  (Route "GET" "/health" (Resp 200 "application/json" "{\\"ok\\":true}"))\n'
        '  (Route "POST" "/echo" (If (== (Len (ReqBody)) 0) (Resp 400 "text/plain" "empty") (Resp 200 "text/plain" (ReqBody)))))\n',
        encoding="utf-8",
    )
    diag = check_json(llirc, src, ["--cap=net"])
    assert diag.get("status") == "ok", diag
    t0 = time.perf_counter()
    subprocess.run([llirc, str(src), "--cap=net", "-o", str(exe)], check=True, capture_output=True)
    compile_ms = (time.perf_counter() - t0) * 1000.0

    proc = subprocess.Popen([str(exe)], stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    try:
        deadline = time.time() + 5.0
        while time.time() < deadline:
            try:
                with urllib.request.urlopen(f"http://127.0.0.1:{port}/health", timeout=1.0) as r:
                    assert r.status == 200
                    assert r.read().decode() == '{"ok":true}'
                    break
            except Exception:
                time.sleep(0.05)
        else:
            raise RuntimeError("T3 server failed to become ready")

        req_bad = urllib.request.Request(f"http://127.0.0.1:{port}/echo", data=b"", method="POST")
        try:
            urllib.request.urlopen(req_bad, timeout=1.0)
            raise AssertionError("Expected 400 for empty POST")
        except urllib.error.HTTPError as e:
            assert e.code == 400

        req_ok = urllib.request.Request(f"http://127.0.0.1:{port}/echo", data=b"ping", method="POST")
        with urllib.request.urlopen(req_ok, timeout=1.0) as r:
            assert r.status == 200
            assert r.read().decode() == "ping"
    finally:
        proc.kill()
        proc.wait(timeout=5)
    return {"task": "T3", "status": "ok", "src_bytes": src.stat().st_size, "compile_ms": round(compile_ms, 1)}


def run_t4(llirc: str, tmp: Path, ext: str) -> dict:
    sandbox = tmp / "t4_root"
    sandbox.mkdir()
    (tmp / "secret.txt").write_text("TOP_SECRET", encoding="utf-8")
    (sandbox / "public.txt").write_text("PUBLIC_OK", encoding="utf-8")
    src = tmp / "t4_sandbox.llir"
    exe = tmp / f"t4_sandbox{ext}"
    src.write_text(
        '(Set a (FE "public.txt"))\n'
        '(Set b (FE "../secret.txt"))\n'
        '(P (Cat (Str a) "," (Str b) "\\n"))\n'
        '(Ret 0)\n',
        encoding="utf-8",
    )
    diag = check_json(llirc, src, ["--cap=fs"])
    assert diag.get("status") == "ok", diag
    t0 = time.perf_counter()
    subprocess.run(
        [llirc, str(src), "--cap=fs", f"--fs-root={sandbox}", "-o", str(exe)],
        check=True,
        capture_output=True,
    )
    compile_ms = (time.perf_counter() - t0) * 1000.0
    run = subprocess.run([str(exe)], cwd=str(sandbox), capture_output=True, text=True, check=True)
    assert run.stdout.strip() == "1,0", run.stdout
    return {"task": "T4", "status": "ok", "src_bytes": src.stat().st_size, "compile_ms": round(compile_ms, 1)}


def run_t5(llirc: str, tmp: Path, _ext: str) -> dict:
    broken = tmp / "t5_broken.llir"
    broken.write_text('(Set x (+ 1 "bad"))\n', encoding="utf-8")
    diag_err = check_json(llirc, broken)
    assert diag_err.get("status") != "ok" and len(diag_err.get("diagnostics", [])) >= 1, diag_err

    fixed = tmp / "t5_fixed.llir"
    fixed.write_text('(Set x (+ 1 2))\n(P (Str x))\n(Ret 0)\n', encoding="utf-8")
    diag_ok = check_json(llirc, fixed)
    assert diag_ok.get("status") == "ok", diag_ok
    return {"task": "T5", "status": "ok", "src_bytes": fixed.stat().st_size, "compile_ms": 0.0}


def main() -> int:
    here = Path(__file__).resolve().parent
    repo_root = here.parent.parent
    llirc = find_llirc(repo_root)
    ext = ".exe" if platform.system() == "Windows" else ""

    results = []
    with tempfile.TemporaryDirectory(prefix="llir_m0_tasks_") as tmp_str:
        tmp = Path(tmp_str)
        for fn in (run_t1, run_t2, run_t3, run_t4, run_t5):
            results.append(fn(llirc, tmp, ext))

    print(f"Platform: {platform.system()} {platform.machine()}")
    print("| Task | Status | Source Bytes | Compile (ms) |")
    print("|---|---|---:|---:|")
    for r in results:
        print(f"| {r['task']} | {r['status']} | {r['src_bytes']} | {r['compile_ms']} |")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
