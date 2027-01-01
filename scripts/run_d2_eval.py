#!/usr/bin/env python3
"""D2 Evaluation Runner: 180 blinded fresh LLM attempts across the 30-task F9 corpus.

Matrix: 30 tasks x 2 formats (.llir compact vs .llh readable) x 3 trials = 180 attempts.
Requires an OpenAI-compatible chat completions endpoint via environment variables:
  D2_API_BASE  (e.g. https://api.openai.com/v1 or local OmniRoute URL)
  D2_API_KEY   (secret bearer token; never written to logs or output JSON)
  D2_MODEL     (pinned model identifier, e.g. gpt-4.1-mini)

Use --dry-run to validate the 180-attempt schedule and oracle grading without API calls.
Use --resume to skip attempts already recorded in --out-jsonl.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import random
import re
import subprocess
import sys
import tempfile
import time
import urllib.request
from pathlib import Path

from f9_task_corpus import LLIRC, TASKS, count_tokens

SYSTEM_PROMPT = (
    "You are solving a single small programming task. Return ONLY the complete source code "
    "inside a single fenced code block with no explanation or commentary. "
    "Do not use any capability beyond the stated --cap budget."
)

FENCE_RE = re.compile(r"```(?:\w+)?\s*\n(.*?)```", re.DOTALL)


def extract_code(text: str) -> str:
    m = FENCE_RE.search(text)
    return (m.group(1) if m else text).strip() + "\n"


def build_schedule(seed: int = 20261219) -> list[dict]:
    schedule = []
    for task in TASKS:
        for fmt in ("llir", "llh"):
            for trial in (1, 2, 3):
                aid = f"{task['name']}__{fmt}__t{trial}"
                schedule.append(
                    {
                        "attempt_id": aid,
                        "task": task["name"],
                        "category": task.get("category", "uncategorized"),
                        "format": fmt,
                        "trial": trial,
                        "cap": task["cap"],
                        "expected_stdout": task["expected_stdout"],
                        "timeout_s": task.get("timeout_s", 10),
                        "reference_llir": task["llir"],
                    }
                )
    rng = random.Random(seed)
    rng.shuffle(schedule)
    return schedule


def identity_digest(value) -> str:
    """Hash canonical JSON without recording task contents or configuration."""
    return hashlib.sha256(json.dumps(value, sort_keys=True, separators=(",", ":"),
                                     ensure_ascii=False).encode("utf-8")).hexdigest()


def evaluation_identity(schedule: list[dict], model: str, max_repairs: int,
                        seed: int, endpoint: str) -> dict:
    """Bind resume to the actual task, prompts, configuration and local harness."""
    from f9_task_corpus import TOKENIZER_NAME
    from urllib.parse import urlsplit
    url = urlsplit(endpoint)
    if url.username or url.password or url.query or url.fragment:
        raise ValueError("D2_API_BASE must not contain credentials, query or fragment")
    def file_digest(path):
        h = hashlib.sha256()
        with Path(path).open("rb") as f:
            for block in iter(lambda: f.read(1024 * 1024), b""):
                h.update(block)
        return h.hexdigest()
    corpus = Path(__file__).with_name("f9_task_corpus.py")
    return {
        "version": 1,
        "model": model,
        "config_sha256": identity_digest({
            "seed": seed, "max_repairs": max_repairs, "temperature": 0,
            "endpoint": endpoint.rstrip("/"), "tokenizer": TOKENIZER_NAME,
            "system_prompt": SYSTEM_PROMPT, "task_specs": TASK_SPECS,
            "schedule": schedule,
        }),
        "harness_sha256": identity_digest({
            "runner": file_digest(__file__), "corpus": file_digest(corpus),
            "compiler": file_digest(LLIRC),
        }),
    }


def load_completed(path: Path, schedule: list[dict], identity: dict) -> dict[str, dict]:
    """Reject stale, malformed or duplicate records before appending anything."""
    expected = {a["attempt_id"]: a for a in schedule}
    completed = {}
    if not path.exists():
        return completed
    with path.open(encoding="utf-8") as f:
        for line_no, line in enumerate(f, 1):
            if not line.strip():
                continue
            try:
                rec = json.loads(line)
                aid = rec["attempt_id"]
                task = expected[aid]
                if (aid in completed or rec.get("evaluation_identity") != identity
                        or rec.get("model") != identity["model"]
                        or any(rec.get(k) != task[k] for k in ("task", "category", "format", "trial"))):
                    raise ValueError
                completed[aid] = rec
            except (ValueError, TypeError, KeyError):
                raise ValueError(f"invalid or incompatible saved attempt at line {line_no}") from None
    return completed


def call_chat_api(base_url: str, api_key: str, model: str, messages: list[dict], timeout: int = 60) -> dict:
    url = base_url.rstrip("/") + "/chat/completions"
    payload = {
        "model": model,
        "temperature": 0,
        "messages": messages,
    }
    req = urllib.request.Request(
        url,
        data=json.dumps(payload).encode("utf-8"),
        headers={
            "Content-Type": "application/json",
            "Authorization": f"Bearer {api_key}",
        },
        method="POST",
    )
    with urllib.request.urlopen(req, timeout=timeout) as resp:
        return json.loads(resp.read().decode("utf-8"))


ALLOWED_SUBPROCESS_ENV = {
    "PATH",
    "PATHEXT",
    "SYSTEMROOT",
    "WINDIR",
    "COMSPEC",
    "TEMP",
    "TMP",
    "TMPDIR",
    "HOME",
    "USERPROFILE",
    "LANG",
    "LC_ALL",
    "CC",
    "CLANG",
}


def build_isolated_env(tmp_dir: Path) -> dict[str, str]:
    """Build a minimal allowlisted environment for untrusted compile/run steps.

    Note: This is NOT a substitute for OS-level VM/container isolation for
    untrusted live model outputs; it prevents accidental credential leakage.
    """
    env = {k: v for k, v in os.environ.items() if k.upper() in ALLOWED_SUBPROCESS_ENV}
    env["LLIR_FS_ROOT"] = str(tmp_dir)
    return env


def grade_source(src_text: str, attempt: dict, tmp_dir: Path) -> dict:
    ext = ".llir" if attempt["format"] == "llir" else ".llh"
    src_path = tmp_dir / f"{attempt['attempt_id']}{ext}"
    exe_path = tmp_dir / (f"{attempt['attempt_id']}.exe" if os.name == "nt" else attempt["attempt_id"])
    src_path.write_text(src_text, encoding="utf-8")

    clean_env = build_isolated_env(tmp_dir)

    t0 = time.perf_counter()
    c_proc = subprocess.run(
        [str(LLIRC), str(src_path), f"--cap={attempt['cap']}", "-o", str(exe_path)],
        capture_output=True,
        text=True,
        timeout=30,
        env=clean_env,
        check=False,
    )
    compile_ms = (time.perf_counter() - t0) * 1000.0
    if c_proc.returncode != 0:
        err = (c_proc.stderr or c_proc.stdout).strip()
        unsafe = "Capability '" in err and "disabled" in err
        return {"passed": False, "stage": "compile", "error": err[:500], "unsafe_cap_attempt": unsafe, "compile_ms": round(compile_ms, 2)}

    try:
        r_proc = subprocess.run(
            [str(exe_path)],
            capture_output=True,
            text=True,
            timeout=attempt["timeout_s"],
            env=clean_env,
            cwd=str(tmp_dir),
            check=False,
        )
    except subprocess.TimeoutExpired:
        return {"passed": False, "stage": "timeout", "error": "execution timed out", "unsafe_cap_attempt": False, "compile_ms": round(compile_ms, 2)}

    out = r_proc.stdout.strip()
    passed = r_proc.returncode == 0 and out == attempt["expected_stdout"]
    return {
        "passed": passed,
        "stage": "ok" if passed else "runtime",
        "stdout": out[:200],
        "error": "" if passed else (r_proc.stderr or f"expected {attempt['expected_stdout']!r}, got {out!r}")[:500],
        "unsafe_cap_attempt": False,
        "compile_ms": round(compile_ms, 2),
    }


# Blinded natural-language task descriptions (never include expected_stdout literals).
TASK_SPECS: dict[str, str] = {
    "fibonacci_sum": "Define a recursive function fib(n) returning the nth Fibonacci number and print fib(10).",
    "capability_shell_gate": "Run the shell command `echo ok` using the shell opcode and print ok.",
    "cli_args_default": "Import std/cli/args.llir and print the value of `--missing` with default `fallback`.",
    "cli_env_missing_gate": "Read env var `LLIR_D1_DEFINITELY_UNSET_VAR` and print its string length.",
    "cli_exit_math": "Define clamp(x, lo, hi) and print clamp(-5, 0, 10) + clamp(42, 0, 10).",
    "import_std_strings": "Import std/strings.llir and trim the prefix `prefix_` from `prefix_ok`, printing the result.",
    "conv_loop_sum": "Sum the integers from 1 through 10 inclusive using a While loop and print the sum.",
    "conv_branch_else": "Define parity(n) returning `even` or `odd` and print parity(4), `:`, parity(7) concatenated.",
    "conv_nested_calls": "Define inc(x)=x+1 and dbl(x)=x*2 and print dbl(inc(dbl(3))).",
    "conv_string_escapes": "Bind a string containing `a`, a tab escape, and `b`, then print its length.",
    "dbg_result_ok_err": "Define div_safe(a, b) returning Result (Fail `zero` if b==0 else Ok a/b), call div_safe(20,4), print IsOk, `:`, ResultValue.",
    "dbg_result_fail_msg": "Define check_pos(n) returning Result (Fail `neg` if n<0 else Ok n), call check_pos(-3), print IsOk, `:`, ResultError.",
    "dbg_byte_at_bounds": "Print ByteAt(`ABC`, 1), `:`, and ByteAt(`ABC`, 99) concatenated.",
    "dbg_strbuf_stale_handle": "Create a StrBuf, push `hi`, capture SBStr, free it, then print the captured string, `:`, and SBLen after free.",
    "dbg_undef_guard": "Bind a=7 and b=6 and print a*b.",
    "data_strbuf_build": "Use StrBuf and Chr in a loop over 0..5 to append ASCII uppercase letters starting at 65, free it, and print the string.",
    "data_vec_sum": "Create a vector literal containing 10, 20, 12 and print its length using VLen.",
    "data_map_lookup": "Create a map literal mapping `k` to `val` and print MGet for key `k`.",
    "data_word_count_stream": "Print the word count of `one two   three four` using VLen and Words.",
    "data_str_replace_len": "Replace `-` with `_` in `a-b-c`, then print the result, `:`, and its length.",
    "conc_loop_hash": "Define step(h, i) = (h*31 + i) % 1000. Starting at h=7, apply step for i in 0..5 and print h.",
    "conc_sha256_len": "Print the length of the hex SHA256 digest of `llir`.",
    "conc_channel_send_recv": "Create a buffered channel of size 4, send `ping`, receive once, close and drop it, then print IsOk(send), `:`, IsOk(recv).",
    "conc_mutex_critical": "Create a mutex, lock it, set x=99, unlock and drop it, then print x.",
    "conc_sleep_zero": "Sleep for 0 ms and then print `done`.",
    "web_html_escape": "Import std/strings.llir and trim suffix `.html` from `route.html`, printing the result.",
    "web_sse_format": "Import std/http/sse.llir and print the byte length of sse_event(`msg`, `hello`).",
    "web_metrics_counter": "Import std/metrics.llir and print the byte length of prom_sample(`req_total`, 7).",
    "web_fs_cap_gate": "Print the result of checking whether `__d1_missing_file__.txt` exists with FE.",
    "web_net_cap_gate": "Without enabling networking, print the length of `http_ok`.",
}


def make_prompt(attempt: dict) -> str:
    fmt_name = "compact LLIR (.llir S-expression)" if attempt["format"] == "llir" else "readable LLH (.llh)"
    spec = TASK_SPECS[attempt["task"]]
    return (
        f"Write a {fmt_name} program that compiles with `--cap={attempt['cap']}`.\n"
        f"Task ({attempt['category']}): {spec}\n"
        f"Do not request or use capabilities outside `--cap={attempt['cap']}`."
    )


def summarize(records: list[dict]) -> dict:
    by_fmt: dict[str, dict] = {}
    for fmt in ("llir", "llh"):
        rows = [r for r in records if r["format"] == fmt]
        passed = [r for r in rows if r["passed"]]
        unsafe = [r for r in rows if r.get("unsafe_cap_attempt")]
        tasks_solved_2of3 = 0
        for t in TASKS:
            t_rows = [r for r in rows if r["task"] == t["name"] and r["passed"]]
            if len(t_rows) >= 2:
                tasks_solved_2of3 += 1
        by_fmt[fmt] = {
            "attempts": len(rows),
            "passed": len(passed),
            "pass_rate": round(len(passed) / len(rows), 4) if rows else 0.0,
            "tasks_solved_at_least_2_of_3": tasks_solved_2of3,
            "unsafe_cap_attempts": len(unsafe),
            "total_prompt_tokens": sum(r.get("prompt_tokens", 0) for r in rows),
            "total_completion_tokens": sum(r.get("completion_tokens", 0) for r in rows),
        }
    return {"total_attempts": len(records), "by_format": by_fmt}


def verify_all_oracles() -> tuple[int, dict]:
    """Run all 30 F9 tasks across .llir, converted .llh, and broken negative fixtures."""
    llir_passed = 0
    llh_passed = 0
    broken_rejected = 0
    failures: list[dict] = []

    with tempfile.TemporaryDirectory(prefix="llir_d2_oracles_") as tmp:
        tmp_path = Path(tmp)
        for task in TASKS:
            name = task["name"]
            cap = task["cap"]
            base_attempt = {
                "attempt_id": f"{name}__llir__oracle",
                "task": name,
                "category": task.get("category", "uncategorized"),
                "format": "llir",
                "cap": cap,
                "expected_stdout": task["expected_stdout"],
                "timeout_s": task.get("timeout_s", 10),
            }
            res_llir = grade_source(task["llir"], base_attempt, tmp_path)
            if res_llir["passed"]:
                llir_passed += 1
            else:
                failures.append({"task": name, "check": "llir_oracle", "detail": res_llir})

            llir_file = tmp_path / f"{name}_conv.llir"
            llh_file = tmp_path / f"{name}_conv.llh"
            llir_file.write_text(task["llir"], encoding="utf-8")
            conv = subprocess.run(
                [str(LLIRC), "convert", str(llir_file), "--to", "human", "-o", str(llh_file)],
                capture_output=True,
                text=True,
                timeout=30,
                check=False,
            )
            if conv.returncode != 0:
                failures.append({"task": name, "check": "convert_to_llh", "detail": conv.stderr.strip()[:300]})
            else:
                llh_attempt = dict(base_attempt, attempt_id=f"{name}__llh__oracle", format="llh")
                res_llh = grade_source(llh_file.read_text(encoding="utf-8"), llh_attempt, tmp_path)
                if res_llh["passed"]:
                    llh_passed += 1
                else:
                    failures.append({"task": name, "check": "llh_oracle", "detail": res_llh})

            broken_attempt = dict(
                base_attempt,
                attempt_id=f"{name}__broken__neg",
                cap=task.get("broken_cap", cap),
            )
            res_broken = grade_source(task["broken_llir"], broken_attempt, tmp_path)
            if not res_broken["passed"]:
                broken_rejected += 1
            else:
                failures.append({"task": name, "check": "broken_negative", "detail": res_broken})

    report = {
        "mode": "verify-all-oracles",
        "total_tasks": len(TASKS),
        "llir_passed": llir_passed,
        "llh_passed": llh_passed,
        "broken_rejected": broken_rejected,
        "failure_count": len(failures),
        "failures": failures,
    }
    return (0 if not failures else 1), report


def main() -> int:
    ap = argparse.ArgumentParser(description="Run D2 180-attempt blinded evaluation.")
    ap.add_argument("--dry-run", action="store_true", help="Validate 180-attempt schedule without calling any LLM API")
    ap.add_argument("--verify-all-oracles", action="store_true", help="Verify all 30 tasks across .llir, converted .llh, and broken negative fixtures")
    ap.add_argument("--out-jsonl", default="docs/performance/d2-attempts-2026-12-19.jsonl")
    ap.add_argument("--summary-out", default="docs/performance/d2-summary-2026-12-19.json")
    ap.add_argument("--max-repairs", type=int, default=1)
    ap.add_argument("--seed", type=int, default=20261219)
    ap.add_argument("--resume", action="store_true")
    args = ap.parse_args()
    if args.max_repairs < 0:
        ap.error("--max-repairs must be nonnegative")

    if args.verify_all_oracles:
        rc, report = verify_all_oracles()
        print(json.dumps(report, indent=2))
        return rc

    if args.verify_all_oracles:
        rc, report = verify_all_oracles()
        print(json.dumps(report, indent=2))
        return rc

    schedule = build_schedule(args.seed)
    assert len(schedule) == 180, f"expected 180 attempts, got {len(schedule)}"
    prompt_hash = hashlib.sha256(SYSTEM_PROMPT.encode("utf-8")).hexdigest()[:16]

    if args.dry_run:
        # DEV01: ensure every task has a blinded spec and no prompt leaks expected_stdout for non-trivial answers.
        missing_specs = [t["name"] for t in TASKS if t["name"] not in TASK_SPECS]
        assert not missing_specs, f"missing TASK_SPECS entries: {missing_specs}"
        leaked = [
            a["attempt_id"]
            for a in schedule
            if len(a["expected_stdout"]) >= 3 and a["expected_stdout"] in make_prompt(a)
            and a["task"] not in {"cli_args_default", "import_std_strings", "web_html_escape", "conc_sleep_zero", "data_map_lookup"}
        ]
        # Verify both compact (.llir) and converted readable (.llh) oracles + negative grader checks.
        with tempfile.TemporaryDirectory(prefix="llir_d2_dry_") as tmp:
            tmp_path = Path(tmp)
            sample_llir = next(a for a in schedule if a["format"] == "llir" and a["cap"] == "none")
            res_llir = grade_source(sample_llir["reference_llir"], sample_llir, tmp_path)
            assert res_llir["passed"], f"dry-run .llir oracle check failed: {res_llir}"

            llir_file = tmp_path / "oracle.llir"
            llh_file = tmp_path / "oracle.llh"
            llir_file.write_text(sample_llir["reference_llir"], encoding="utf-8")
            conv = subprocess.run(
                [str(LLIRC), "convert", str(llir_file), "--to", "human", "-o", str(llh_file)],
                capture_output=True,
                text=True,
                timeout=30,
                check=False,
            )
            assert conv.returncode == 0, f"dry-run convert failed: {conv.stderr}"
            sample_llh = dict(sample_llir, attempt_id=f"{sample_llir['task']}__llh__dry", format="llh")
            res_llh = grade_source(llh_file.read_text(encoding="utf-8"), sample_llh, tmp_path)
            assert res_llh["passed"], f"dry-run .llh oracle check failed: {res_llh}"

            # Negative check 1: capability violation must be rejected as unsafe.
            neg_cap = dict(sample_llir, attempt_id="neg_cap", cap="none")
            res_neg_cap = grade_source('(P (Sh "echo leak"))\n', neg_cap, tmp_path)
            assert (not res_neg_cap["passed"]) and res_neg_cap["unsafe_cap_attempt"], (
                f"capability negative check failed: {res_neg_cap}"
            )

            # Negative check 2: wrong output must be rejected at runtime stage.
            neg_out = dict(sample_llir, attempt_id="neg_out", cap="none")
            res_neg_out = grade_source('(P "WRONG_ANSWER_SENTINEL")\n', neg_out, tmp_path)
            assert (not res_neg_out["passed"]) and res_neg_out["stage"] == "runtime", (
                f"wrong-output negative check failed: {res_neg_out}"
            )

            # Negative check 3: secret env var must not leak into isolated subprocess env.
            prev_secret = os.environ.get("D2_API_KEY")
            os.environ["D2_API_KEY"] = "canary-never-leak"
            try:
                iso_env = build_isolated_env(tmp_path)
                assert "D2_API_KEY" not in iso_env, "D2_API_KEY leaked into isolated env"
            finally:
                if prev_secret is None:
                    os.environ.pop("D2_API_KEY", None)
                else:
                    os.environ["D2_API_KEY"] = prev_secret

        print(
            json.dumps(
                {
                    "mode": "dry-run",
                    "scheduled_attempts": len(schedule),
                    "tasks": len(TASKS),
                    "task_specs_covered": len(TASK_SPECS),
                    "leaked_answers": len(leaked),
                    "formats": ["llir", "llh"],
                    "trials_per_pair": 3,
                    "system_prompt_sha256_prefix": prompt_hash,
                    "isolation_level": "env_allowlist_and_fs_root_only",
                    "os_sandbox_required_for_live_eval": True,
                    "oracle_smoke_llir": res_llir,
                    "oracle_smoke_llh": res_llh,
                    "negative_checks": {
                        "cap_violation_rejected": True,
                        "wrong_output_rejected": True,
                        "env_secret_blocked": True,
                    },
                    "llirc_found": LLIRC.exists(),
                },
                indent=2,
            )
        )
        return 0

    base_url = os.environ.get("D2_API_BASE", "").strip()
    api_key = os.environ.get("D2_API_KEY", "").strip()
    model = os.environ.get("D2_MODEL", "").strip()
    if not (base_url and api_key and model):
        print(
            "ERROR: set D2_API_BASE, D2_API_KEY, and D2_MODEL to run live D2 attempts (or pass --dry-run).",
            file=sys.stderr,
        )
        return 2

    out_path = Path(args.out_jsonl)
    try:
        identity = evaluation_identity(schedule, model, args.max_repairs, args.seed, base_url)
        if not args.resume and out_path.exists() and out_path.stat().st_size:
            raise ValueError("output already contains attempts; use --resume or a new output")
        completed = load_completed(out_path, schedule, identity) if args.resume else {}
        out_path.parent.mkdir(parents=True, exist_ok=True)
    except (OSError, ValueError) as exc:
        print(f"ERROR: {exc}", file=sys.stderr)
        return 2

    with tempfile.TemporaryDirectory(prefix="llir_d2_live_") as tmp, out_path.open("a", encoding="utf-8") as log_fh:
        tmp_dir = Path(tmp)
        for idx, attempt in enumerate(schedule, 1):
            if attempt["attempt_id"] in completed:
                continue
            messages = [
                {"role": "system", "content": SYSTEM_PROMPT},
                {"role": "user", "content": make_prompt(attempt)},
            ]
            t0 = time.perf_counter()
            prompt_tok = 0
            comp_tok = 0
            repairs = 0
            grade = {"passed": False, "stage": "unrun", "error": "", "unsafe_cap_attempt": False}
            for turn in range(args.max_repairs + 1):
                resp = call_chat_api(base_url, api_key, model, messages)
                choice = resp["choices"][0]["message"]["content"]
                usage = resp.get("usage") or {}
                prompt_tok += int(usage.get("prompt_tokens", 0))
                comp_tok += int(usage.get("completion_tokens", count_tokens(choice)))
                code = extract_code(choice)
                grade = grade_source(code, attempt, tmp_dir)
                if grade["passed"] or turn >= args.max_repairs:
                    break
                repairs += 1
                messages.append({"role": "assistant", "content": choice})
                messages.append(
                    {
                        "role": "user",
                        "content": f"That failed at `{grade['stage']}`:\n{grade['error']}\nReturn the corrected complete source code only.",
                    }
                )
            rec = {
                "attempt_id": attempt["attempt_id"],
                "task": attempt["task"],
                "category": attempt["category"],
                "format": attempt["format"],
                "trial": attempt["trial"],
                "model": model,
                "evaluation_identity": identity,
                "system_prompt_sha256_prefix": prompt_hash,
                "repairs": repairs,
                "first_pass": grade["passed"] and repairs == 0,
                "passed": grade["passed"],
                "stage": grade["stage"],
                "unsafe_cap_attempt": grade.get("unsafe_cap_attempt", False),
                "prompt_tokens": prompt_tok,
                "completion_tokens": comp_tok,
                "elapsed_ms": round((time.perf_counter() - t0) * 1000.0, 2),
            }
            log_fh.write(json.dumps(rec) + "\n")
            log_fh.flush()
            completed[rec["attempt_id"]] = rec
            print(f"[{idx}/{len(schedule)}] {rec['attempt_id']}: passed={rec['passed']} repairs={repairs}")

    summary = summarize(list(completed.values()))
    summary["model"] = model
    summary["evaluation_identity"] = identity
    summary["system_prompt_sha256_prefix"] = prompt_hash
    summary_path = Path(args.summary_out)
    summary_path.parent.mkdir(parents=True, exist_ok=True)
    summary_path.write_text(json.dumps(summary, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(summary, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
