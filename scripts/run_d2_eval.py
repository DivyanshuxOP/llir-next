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


def grade_source(src_text: str, attempt: dict, tmp_dir: Path) -> dict:
    ext = ".llir" if attempt["format"] == "llir" else ".llh"
    src_path = tmp_dir / f"{attempt['attempt_id']}{ext}"
    exe_path = tmp_dir / (f"{attempt['attempt_id']}.exe" if os.name == "nt" else attempt["attempt_id"])
    src_path.write_text(src_text, encoding="utf-8")

    t0 = time.perf_counter()
    c_proc = subprocess.run(
        [str(LLIRC), str(src_path), f"--cap={attempt['cap']}", "-o", str(exe_path)],
        capture_output=True,
        text=True,
        timeout=30,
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


def make_prompt(attempt: dict) -> str:
    fmt_name = "compact LLIR (.llir S-expression)" if attempt["format"] == "llir" else "readable LLH (.llh)"
    return (
        f"Write a {fmt_name} program that compiles with `--cap={attempt['cap']}` and prints "
        f"exactly `{attempt['expected_stdout']}` to stdout.\n"
        f"Task id: `{attempt['task']}` (category: `{attempt['category']}`).\n"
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


def main() -> int:
    ap = argparse.ArgumentParser(description="Run D2 180-attempt blinded evaluation.")
    ap.add_argument("--dry-run", action="store_true", help="Validate 180-attempt schedule without calling any LLM API")
    ap.add_argument("--out-jsonl", default="docs/performance/d2-attempts-2026-12-19.jsonl")
    ap.add_argument("--summary-out", default="docs/performance/d2-summary-2026-12-19.json")
    ap.add_argument("--max-repairs", type=int, default=1)
    ap.add_argument("--seed", type=int, default=20261219)
    ap.add_argument("--resume", action="store_true")
    args = ap.parse_args()

    schedule = build_schedule(args.seed)
    assert len(schedule) == 180, f"expected 180 attempts, got {len(schedule)}"
    prompt_hash = hashlib.sha256(SYSTEM_PROMPT.encode("utf-8")).hexdigest()[:16]

    if args.dry_run:
        # Verify reference oracle passes on the first task for each format
        with tempfile.TemporaryDirectory(prefix="llir_d2_dry_") as tmp:
            sample = next(a for a in schedule if a["format"] == "llir")
            res = grade_source(sample["reference_llir"], sample, Path(tmp))
            assert res["passed"], f"dry-run oracle check failed: {res}"
        print(
            json.dumps(
                {
                    "mode": "dry-run",
                    "scheduled_attempts": len(schedule),
                    "tasks": len(TASKS),
                    "formats": ["llir", "llh"],
                    "trials_per_pair": 3,
                    "system_prompt_sha256_prefix": prompt_hash,
                    "oracle_smoke": res,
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
    out_path.parent.mkdir(parents=True, exist_ok=True)
    completed: dict[str, dict] = {}
    if args.resume and out_path.is_file():
        for line in out_path.read_text(encoding="utf-8").splitlines():
            if line.strip():
                rec = json.loads(line)
                completed[rec["attempt_id"]] = rec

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
    summary["system_prompt_sha256_prefix"] = prompt_hash
    summary_path = Path(args.summary_out)
    summary_path.parent.mkdir(parents=True, exist_ok=True)
    summary_path.write_text(json.dumps(summary, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(summary, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
