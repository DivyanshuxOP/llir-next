"""Check a 24-hour, five-minute-report stress_http_churn.py log offline.

Exit 0 for complete churn evidence within resource limits, 2 for incomplete,
1 for malformed or out-of-budget evidence. This does not qualify mixed traffic.
"""

import argparse
import json
import math
import statistics
from pathlib import Path


def fields(line):
    pairs = line.split()
    result = dict(pair.split("=", 1) for pair in pairs)
    if len(result) != len(pairs) or not all(math.isfinite(float(v)) for v in result.values()):
        raise ValueError("duplicate or nonfinite measurement")
    return result


def check(text):
    lines = text.splitlines()
    if len(lines) < 2:
        return {"status": "incomplete", "reports": 0}
    if not lines[0].startswith("initial ") or not lines[1].startswith("post_warmup "):
        raise ValueError("missing initial or warmup sample")
    base = fields(lines[1].removeprefix("post_warmup "))
    rss0, fd0 = float(base["rss_mib"]), int(base["handles_or_fds"])
    if rss0 <= 0 or fd0 < 0:
        raise ValueError("invalid warmup sample")
    summary = fields(lines.pop().removeprefix("summary ")) if lines[-1].startswith("summary ") else None
    samples = []
    elapsed = count = 0
    gaps = 0
    for line in lines[2:]:
        row = fields(line)
        now, requests = float(row["elapsed_seconds"]), int(row["requests"])
        rss, fd = float(row["rss_mib"]), int(row["handles_or_fds"])
        if now <= elapsed or requests <= count or rss <= 0 or fd < 0:
            raise ValueError("invalid interval or non-increasing counters")
        gaps += now - elapsed > 330
        samples.append((now, rss, fd))
        elapsed, count = now, requests
    result = dict(status="incomplete", reports=len(samples), last_report_seconds=elapsed,
                  reported_requests=count, gaps_over_330s=gaps)
    if samples:
        result.update(rss_range_mib=[min(x[1] for x in samples), max(x[1] for x in samples)],
                      fd_range=[min(x[2] for x in samples), max(x[2] for x in samples)])
    if not summary:
        return result
    duration = float(summary["duration_seconds"])
    total = int(summary["requests"])
    if duration < elapsed or total < count or total != int(summary["latency_observations"]):
        raise ValueError("summary disagrees with interval counts")
    result["summary"] = summary
    result["gaps_over_330s"] += int(duration - elapsed > 330)
    peak = float(summary["peak_post_warmup_rss_mib"])
    handles = int(summary["peak_handles_or_fds"])
    if peak < max([rss0] + [s[1] for s in samples]) or handles < max([fd0] + [s[2] for s in samples]):
        raise ValueError("peak below observed sample")
    if (peak > 32 or float(summary["rss_growth_mib"]) > 10
            or int(summary["handle_or_fd_growth"]) > 20):
        result["status"] = "failed"
        return result
    if duration < 86400 or result["gaps_over_330s"]:
        return result
    first = statistics.median(r for t, r, _ in samples if t <= 3600)
    last = statistics.median(r for t, r, _ in samples if t >= duration - 3600)
    result.update(first_hour_median_mib=first, last_hour_median_mib=last,
                  status="passed" if last <= first * 1.05 else "failed")
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("log", type=Path)
    args = parser.parse_args()
    try:
        report = check(args.log.read_text(encoding="utf-8-sig"))
    except (KeyError, ValueError, OSError) as error:
        parser.exit(1, f"Invalid churn log: {error}\n")
    print(json.dumps(report, indent=2))
    raise SystemExit({"passed": 0, "failed": 1, "incomplete": 2}[report["status"]])
