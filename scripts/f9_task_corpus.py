"""Reproducible F9 authoring, diagnostics, conversion, and token corpus."""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
LLIRC = ROOT / "target" / "release" / ("llirc.exe" if os.name == "nt" else "llirc")
if not LLIRC.exists():
    LLIRC = ROOT / "target" / "debug" / ("llirc.exe" if os.name == "nt" else "llirc")

try:
    import tiktoken

    TOKENIZER_NAME = "o200k_base"
    ENCODER = tiktoken.get_encoding("o200k_base")

    def count_tokens(text: str) -> int:
        return len(ENCODER.encode(text))
except Exception:
    import re

    TOKENIZER_NAME = "regex_word_punct_fallback"

    def count_tokens(text: str) -> int:
        return len(re.findall(r"\w+|[^\w\s]", text))


TASKS = [
    # --- Category 1: cli (5) ---
    {
        "name": "fibonacci_sum",
        "category": "cli",
        "llir": '(Fn fib ((n Int)) -> Int (If (<= n 1) (Ret n)) (Ret (+ (Call fib (- n 1)) (Call fib (- n 2)))))\n(P (Call fib 10))\n',
        "broken_llir": '(Fn fib ((n Int)) -> Int (Ret (+ n unknown_var)))\n(P (Call fib 10))\n',
        "expected_err_code": "compile_error",
        "expected_stdout": "55",
        "cap": "none",
        "timeout_s": 10,
    },
    {
        "name": "capability_shell_gate",
        "category": "cli",
        "llir": '(Do (Sh "echo ok") (P "ok"))\n',
        "broken_llir": '(Do (Sh "echo ok") (P "ok"))\n',
        "broken_cap": "none",
        "expected_err_code": "compile_error",
        "expected_stdout": "ok",
        "cap": "sh",
        "timeout_s": 10,
    },
    {
        "name": "cli_args_default",
        "category": "cli",
        "llir": '(Import "std/cli/args.llir")\n(P (Call cli_opt_or "--missing" "fallback"))\n',
        "broken_llir": '(Import "std/cli/args.llir")\n(P (Call cli_opt_or "--missing"))\n',
        "expected_err_code": "compile_error",
        "expected_stdout": "fallback",
        "cap": "none",
        "timeout_s": 10,
    },
    {
        "name": "cli_env_missing_gate",
        "category": "cli",
        "llir": '(P (Len (Env "LLIR_D1_DEFINITELY_UNSET_VAR")))\n',
        "broken_llir": '(P (Len (Env "LLIR_D1_DEFINITELY_UNSET_VAR")))\n',
        "broken_cap": "none",
        "expected_err_code": "compile_error",
        "expected_stdout": "0",
        "cap": "env",
        "timeout_s": 10,
    },
    {
        "name": "cli_exit_math",
        "category": "cli",
        "llir": '(Fn clamp ((x Int) (lo Int) (hi Int)) -> Int (If (< x lo) (Ret lo)) (If (> x hi) (Ret hi)) (Ret x))\n(P (+ (Call clamp -5 0 10) (Call clamp 42 0 10)))\n',
        "broken_llir": '(Fn clamp ((x Int)) -> Int (If (< x 0) (Ret "bad") (Ret x)))\n',
        "expected_err_code": "compile_error",
        "expected_stdout": "10",
        "cap": "none",
        "timeout_s": 10,
    },
    # --- Category 2: conversion (5) ---
    {
        "name": "import_std_strings",
        "category": "conversion",
        "llir": '(Import "std/strings.llir")\n(P (Call str_trim_prefix "prefix_ok" "prefix_"))\n',
        "broken_llir": '(Import "nonexistent_mod.llir")\n(P 1)\n',
        "expected_err_code": "syntax_error",
        "expected_stdout": "ok",
        "cap": "none",
        "timeout_s": 10,
    },
    {
        "name": "conv_loop_sum",
        "category": "conversion",
        "llir": '(Set s 0)\n(Set i 1)\n(While (<= i 10) (Do (Set s (+ s i)) (Set i (+ i 1))))\n(P s)\n',
        "broken_llir": '(Set s 0)\n(While (< i 10) (Set s (+ s 1)))\n',
        "expected_err_code": "compile_error",
        "expected_stdout": "55",
        "cap": "none",
        "timeout_s": 10,
    },
    {
        "name": "conv_branch_else",
        "category": "conversion",
        "llir": '(Fn parity ((n Int)) -> Str (If (== (% n 2) 0) (Ret "even") (Ret "odd")))\n(P (Cat (Call parity 4) (Cat ":" (Call parity 7))))\n',
        "broken_llir": '(Fn parity ((n Int)) -> Int (If (== n 0) (Ret missing_sym)))\n',
        "expected_err_code": "compile_error",
        "expected_stdout": "even:odd",
        "cap": "none",
        "timeout_s": 10,
    },
    {
        "name": "conv_nested_calls",
        "category": "conversion",
        "llir": '(Fn inc ((x Int)) -> Int (Ret (+ x 1)))\n(Fn dbl ((x Int)) -> Int (Ret (* x 2)))\n(P (Call dbl (Call inc (Call dbl 3))))\n',
        "broken_llir": '(Fn inc ((x Int)) -> Int (Ret (+ x 1)))\n(P (Call no_such_fn 3))\n',
        "expected_err_code": "compile_error",
        "expected_stdout": "14",
        "cap": "none",
        "timeout_s": 10,
    },
    {
        "name": "conv_string_escapes",
        "category": "conversion",
        "llir": '(Set msg "a\\tb")\n(P (Len msg))\n',
        "broken_llir": '(Set msg "unterminated)\n(P msg)\n',
        "expected_err_code": "syntax_error",
        "expected_stdout": "3",
        "cap": "none",
        "timeout_s": 10,
    },
    # --- Category 3: debugging (5) ---
    {
        "name": "dbg_result_ok_err",
        "category": "debugging",
        "llir": '(Fn div_safe ((a Int) (b Int)) -> Result (If (== b 0) (Ret (Fail "zero"))) (Ret (Ok (/ a b))))\n(Set r (Call div_safe 20 4))\n(P (Cat (Str (IsOk r)) (Cat ":" (Str (ResultValue r)))))\n',
        "broken_llir": '(Fn div_safe ((a Int)) -> Result (Ret (Ok (+ a nope))))\n',
        "expected_err_code": "compile_error",
        "expected_stdout": "1:5",
        "cap": "none",
        "timeout_s": 10,
    },
    {
        "name": "dbg_result_fail_msg",
        "category": "debugging",
        "llir": '(Fn check_pos ((n Int)) -> Result (If (< n 0) (Ret (Fail "neg"))) (Ret (Ok n)))\n(Set r (Call check_pos -3))\n(P (Cat (Str (IsOk r)) (Cat ":" (ResultError r))))\n',
        "broken_llir": '(Set r (Call check_pos -3))\n(P (ResultError r))\n',
        "expected_err_code": "compile_error",
        "expected_stdout": "0:neg",
        "cap": "none",
        "timeout_s": 10,
    },
    {
        "name": "dbg_byte_at_bounds",
        "category": "debugging",
        "llir": '(P (Cat (Str (ByteAt "ABC" 1)) (Cat ":" (Str (ByteAt "ABC" 99)))))\n',
        "broken_llir": '(P (ByteAt "ABC"))\n',
        "expected_err_code": "compile_error",
        "expected_stdout": "66:-1",
        "cap": "none",
        "timeout_s": 10,
    },
    {
        "name": "dbg_strbuf_stale_handle",
        "category": "debugging",
        "llir": '(Set sb (SBNew))\n(SBPush sb "hi")\n(Set out (SBStr sb))\n(SBFree sb)\n(P (Cat out (Cat ":" (Str (SBLen sb)))))\n',
        "broken_llir": '(Set sb (SBNew 99))\n(P (SBStr sb))\n',
        "expected_err_code": "compile_error",
        "expected_stdout": "hi:-1",
        "cap": "none",
        "timeout_s": 10,
    },
    {
        "name": "dbg_undef_guard",
        "category": "debugging",
        "llir": '(Set a 7)\n(Set b 6)\n(P (* a b))\n',
        "broken_llir": '(Set a 7)\n(P (* a ghost))\n',
        "expected_err_code": "compile_error",
        "expected_stdout": "42",
        "cap": "none",
        "timeout_s": 10,
    },
    # --- Category 4: data (5) ---
    {
        "name": "data_strbuf_build",
        "category": "data",
        "llir": '(Set sb (SBNew))\n(Set i 0)\n(While (< i 5) (Do (SBPush sb (Chr (+ 65 i))) (Set i (+ i 1))))\n(Set s (SBStr sb))\n(SBFree sb)\n(P s)\n',
        "broken_llir": '(Set sb (SBNew))\n(SBPush sb)\n',
        "expected_err_code": "compile_error",
        "expected_stdout": "ABCDE",
        "cap": "none",
        "timeout_s": 10,
    },
    {
        "name": "data_vec_sum",
        "category": "data",
        "llir": '(Set v (V 10 20 12))\n(P (VLen v))\n',
        "broken_llir": '(Set v (V 10 20))\n(P (VGet v))\n',
        "expected_err_code": "compile_error",
        "expected_stdout": "3",
        "cap": "none",
        "timeout_s": 10,
    },
    {
        "name": "data_map_lookup",
        "category": "data",
        "llir": '(Set m (M "k" "val"))\n(P (MGet m "k"))\n',
        "broken_llir": '(Set m (M "k" "val"))\n(P (MGet m))\n',
        "expected_err_code": "compile_error",
        "expected_stdout": "val",
        "cap": "none",
        "timeout_s": 10,
    },
    {
        "name": "data_word_count_stream",
        "category": "data",
        "llir": '(P (VLen (Words "one two   three four")))\n',
        "broken_llir": '(P (VLen (Words)))\n',
        "expected_err_code": "compile_error",
        "expected_stdout": "4",
        "cap": "none",
        "timeout_s": 10,
    },
    {
        "name": "data_str_replace_len",
        "category": "data",
        "llir": '(Set s (Rep "a-b-c" "-" "_"))\n(P (Cat s (Cat ":" (Str (Len s)))))\n',
        "broken_llir": '(P (Rep "a-b-c" "-"))\n',
        "expected_err_code": "compile_error",
        "expected_stdout": "a_b_c:5",
        "cap": "none",
        "timeout_s": 10,
    },
    # --- Category 5: concurrency (5) ---
    {
        "name": "conc_loop_hash",
        "category": "concurrency",
        "llir": '(Fn step ((h Int) (i Int)) -> Int (Ret (% (+ (* h 31) i) 1000)))\n(Set h 7)\n(Set i 0)\n(While (< i 5) (Do (Set h (Call step h i)) (Set i (+ i 1))))\n(P h)\n',
        "broken_llir": '(Fn step ((h Int)) -> Int (Ret (+ h undef_i)))\n',
        "expected_err_code": "compile_error",
        "expected_stdout": "867",
        "cap": "none",
        "timeout_s": 10,
    },
    {
        "name": "conc_sha256_len",
        "category": "concurrency",
        "llir": '(P (Len (SHA256 "llir")))\n',
        "broken_llir": '(P (SHA256))\n',
        "expected_err_code": "compile_error",
        "expected_stdout": "64",
        "cap": "none",
        "timeout_s": 10,
    },
    {
        "name": "conc_channel_send_recv",
        "category": "concurrency",
        "llir": '(Set ch (ChanNew 4))\n(Set sr (ChanSend ch "ping"))\n(Set out (ChanRecv ch))\n(Set cr (ChanClose ch))\n(Set dr (ChanDrop ch))\n(P (Cat (Str (IsOk sr)) (Cat ":" (Str (IsOk out)))))\n',
        "broken_llir": '(Set ch (ChanNew 4))\n(ChanSend ch)\n',
        "expected_err_code": "compile_error",
        "expected_stdout": "1:1",
        "cap": "none",
        "timeout_s": 10,
    },
    {
        "name": "conc_mutex_critical",
        "category": "concurrency",
        "llir": '(Set mu (MutexNew))\n(Set lr (MutexLock mu))\n(Set x 99)\n(Set ur (MutexUnlock mu))\n(Set dr (MutexDrop mu))\n(P x)\n',
        "broken_llir": '(Set mu (MutexNew))\n(MutexLock)\n',
        "expected_err_code": "compile_error",
        "expected_stdout": "99",
        "cap": "none",
        "timeout_s": 10,
    },
    {
        "name": "conc_sleep_zero",
        "category": "concurrency",
        "llir": '(Do (Sleep 0) (P "done"))\n',
        "broken_llir": '(Do (Sleep) (P "done"))\n',
        "expected_err_code": "compile_error",
        "expected_stdout": "done",
        "cap": "none",
        "timeout_s": 10,
    },
    # --- Category 6: web (5) ---
    {
        "name": "web_html_escape",
        "category": "web",
        "llir": '(Import "std/strings.llir")\n(P (Call str_trim_suffix "route.html" ".html"))\n',
        "broken_llir": '(Import "std/no_such_web.llir")\n(P "x")\n',
        "expected_err_code": "syntax_error",
        "expected_stdout": "route",
        "cap": "none",
        "timeout_s": 10,
    },
    {
        "name": "web_sse_format",
        "category": "web",
        "llir": '(Import "std/http/sse.llir")\n(P (Len (Call sse_event "msg" "hello")))\n',
        "broken_llir": '(Import "std/http/sse.llir")\n(P (Call sse_event "only_one"))\n',
        "expected_err_code": "compile_error",
        "expected_stdout": "24",
        "cap": "none",
        "timeout_s": 10,
    },
    {
        "name": "web_metrics_counter",
        "category": "web",
        "llir": '(Import "std/metrics.llir")\n(P (Len (Call prom_sample "req_total" 7)))\n',
        "broken_llir": '(Import "std/metrics.llir")\n(P (Call prom_sample "req_total"))\n',
        "expected_err_code": "compile_error",
        "expected_stdout": "12",
        "cap": "none",
        "timeout_s": 10,
    },
    {
        "name": "web_fs_cap_gate",
        "category": "web",
        "llir": '(P (FE "__d1_missing_file__.txt"))\n',
        "broken_llir": '(P (FE "__d1_missing_file__.txt"))\n',
        "broken_cap": "none",
        "expected_err_code": "compile_error",
        "expected_stdout": "0",
        "cap": "fs",
        "timeout_s": 10,
    },
    {
        "name": "web_net_cap_gate",
        "category": "web",
        "llir": '(P (Len "http_ok"))\n',
        "broken_llir": '(Serve "127.0.0.1" 0 (Route "GET" "/" (Resp 200 "text/plain" "ok")))\n',
        "broken_cap": "none",
        "expected_err_code": "compile_error",
        "expected_stdout": "7",
        "cap": "none",
        "timeout_s": 10,
    },
]


def run_cmd(args: list[str]) -> tuple[int, str, str, float]:
    t0 = time.perf_counter()
    proc = subprocess.run(args, capture_output=True, text=True, check=False)
    dt_ms = (time.perf_counter() - t0) * 1000.0
    return proc.returncode, proc.stdout, proc.stderr, dt_ms


def main() -> int:
    if not LLIRC.exists():
        print(f"error: llirc binary not found at {LLIRC}", file=sys.stderr)
        return 1

    results = []
    with tempfile.TemporaryDirectory(prefix="llir_f9_corpus_") as tmp:
        tmp_dir = Path(tmp)
        for task in TASKS:
            name = task["name"]
            broken_path = tmp_dir / f"{name}_broken.llir"
            broken_path.write_text(task["broken_llir"], encoding="utf-8")
            broken_cap = task.get("broken_cap", task["cap"])
            rc, out, err, _ = run_cmd(
                [
                    str(LLIRC),
                    "check",
                    str(broken_path),
                    f"--cap={broken_cap}",
                    "--diagnostics=json",
                ]
            )
            diag_ok = False
            diag_code = None
            diag_line = None
            diag_col = None
            diag_raw = out.strip() or err.strip()
            if rc != 0 and diag_raw:
                payload = json.loads(diag_raw)
                diags = payload.get("diagnostics", [])
                if diags:
                    diag_code = diags[0].get("code")
                    diag_line = diags[0].get("line")
                    diag_col = diags[0].get("column")
                    diag_ok = bool(diag_code) and diag_line is not None

            src_path = tmp_dir / f"{name}.llir"
            src_path.write_text(task["llir"], encoding="utf-8")

            llh_path = tmp_dir / f"{name}.llh"
            conv_rc, _, conv_err, _ = run_cmd(
                [str(LLIRC), "convert", str(src_path), "--to", "human", "-o", str(llh_path)]
            )
            if conv_rc != 0:
                print(f"convert failed for {name}: {conv_err}", file=sys.stderr)
                return 1
            llh_text = llh_path.read_text(encoding="utf-8")

            exe_path = tmp_dir / (f"{name}.exe" if os.name == "nt" else name)
            c_rc, _, c_err, compile_ms = run_cmd(
                [str(LLIRC), str(src_path), f"--cap={task['cap']}", "-o", str(exe_path)]
            )
            if c_rc != 0:
                print(f"compile failed for {name}: {c_err}", file=sys.stderr)
                return 1

            r_rc, r_out, r_err, run_ms = run_cmd([str(exe_path)])
            if r_rc != 0 or r_out.strip() != task["expected_stdout"]:
                print(
                    f"runtime mismatch for {name}: rc={r_rc} out={r_out!r} err={r_err!r}",
                    file=sys.stderr,
                )
                return 1

            results.append(
                {
                    "task": name,
                    "category": task.get("category", "uncategorized"),
                    "diag_ok": diag_ok,
                    "diag_code": diag_code,
                    "diag_loc": f"{diag_line}:{diag_col}",
                    "llir_bytes": len(task["llir"].encode("utf-8")),
                    "llh_bytes": len(llh_text.encode("utf-8")),
                    "llir_tokens": count_tokens(task["llir"]),
                    "llh_tokens": count_tokens(llh_text),
                    "compile_ms": round(compile_ms, 2),
                    "run_ms": round(run_ms, 2),
                    "exe_bytes": exe_path.stat().st_size,
                }
            )

    print(json.dumps({"tokenizer": TOKENIZER_NAME, "tasks": results}, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
