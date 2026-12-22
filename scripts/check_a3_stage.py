"""Grade isolated A3 staging stdout. Exit 0 only for complete passing evidence."""
import argparse
import json
import math
from pathlib import Path


def objects(text):
    """Read JSON objects interspersed with ordinary log lines."""
    decoder = json.JSONDecoder()
    pos = 0
    while pos < len(text):
        start = text.find("{", pos)
        if start < 0:
            return
        try:
            obj, end = decoder.raw_decode(text, start)
        except ValueError:
            pos = start + 1
            continue
        if isinstance(obj, dict):
            yield obj
        pos = end


def grade(records, expected):
    phases = []
    active = None
    recovery = None
    problems = []
    diagnostics = []

    def check(condition, message):
        if not condition:
            problems.append(message)

    def number(value):
        return isinstance(value, (int, float)) and not isinstance(value, bool) and math.isfinite(value) and value >= 0

    for obj in records:
        if "phase" in obj and "rate" in obj:
            active = {"marker": obj, "load": None, "processes": {}}
            phases.append(active)
        elif "offered" in obj and "completed" in obj:
            if active is None or active["load"] is not None:
                problems.append("load without unique phase marker")
            else:
                active["load"] = obj
        elif "process" in obj and active is not None:
            name = obj["process"]
            if name in active["processes"]:
                problems.append("duplicate process measurement")
            active["processes"][name] = obj
        elif "tls_verified" in obj:
            recovery = obj

    required = {"/issues", "/api/issues", "/api/healthz", "/metrics", "/static/style.css"}
    check(required <= set(expected), "route manifest lacks required A3 paths")
    tls_rates = []
    for phase in phases:
        marker, load = phase["marker"], phase["load"]
        rate, kind = marker.get("rate"), marker.get("phase")
        label = f"{kind} {rate}/s"
        def phase_check(condition, message):
            if not condition:
                (problems if kind == "tls_proxy" else diagnostics).append(message)
        if kind == "tls_proxy":
            tls_rates.append(rate)
        if load is None:
            phase_check(False, label + ": missing load")
            continue
        offered, completed = load.get("offered"), load.get("completed")
        phase_check(number(offered) and offered > 0 and number(rate) and rate > 0, label + ": invalid offered rate")
        if number(offered) and number(rate) and rate > 0:
            seconds = offered / rate
            phase_check(number(marker.get("duration_seconds")) and marker["duration_seconds"] == seconds, label + ": duration marker missing or inconsistent")
            minimum = {100: 300, 150: 1800}.get(rate, 1) if kind == "tls_proxy" else 1
            phase_check(seconds >= minimum, label + ": insufficient duration")
        phase_check(number(completed) and completed == offered, label + ": incomplete requests")
        phase_check(load.get("errors") == 0 and load.get("dropped") == 0, label + ": errors or drops")
        for metric, limit in (("p50_ms", 5), ("p95_ms", 20), ("p99_ms", 50)):
            value = load.get(metric)
            phase_check(number(value) and value <= limit, label + ": " + metric + " missing or over budget")
        routes = load.get("routes", {})
        phase_check(isinstance(routes, dict) and set(expected) <= set(routes), label + ": missing routes")
        if isinstance(routes, dict):
            for path, row in routes.items():
                phase_check(isinstance(row, dict) and number(row.get("completed")) and row["completed"] > 0 and row.get("errors") == 0,
                      label + ": invalid route " + path)
            if all(isinstance(row, dict) and number(row.get("completed")) for row in routes.values()):
                phase_check(sum(row["completed"] for row in routes.values()) == completed, label + ": route totals mismatch")
        server = phase["processes"].get("llir_server", {})
        rss = server.get("peak_sampled_rss_mib")
        cpu = server.get("cpu_seconds")
        phase_check(number(rss) and rss <= 32, label + ": sampled RSS missing or over budget")
        phase_check(number(cpu) and number(completed) and completed > 0 and cpu * 1000 / completed <= .5,
              label + ": CPU/request missing or over budget")
        phase_check(number(server.get("sample_seconds")) and server["sample_seconds"] > 0,
              label + ": missing CPU sample duration")
    check(tls_rates.count(100) == 1 and tls_rates.count(150) == 1, "require one TLS phase at each of 100 and 150/s")
    if recovery:
        failures = recovery.get("load_failures")
        check(isinstance(failures, list) and all(isinstance(f, dict) for f in failures),
              "load failure status missing")
        if isinstance(failures, list):
            check(not any(isinstance(f, dict) and f.get("phase") == "tls_proxy" for f in failures),
                  "TLS generator returned failure")
    workload_pass = not problems
    check(bool(recovery), "missing recovery evidence")
    if recovery:
        for key in ("tls_verified", "untrusted_rejected", "restore_restart", "local_alert", "rollback_restart"):
            check(recovery.get(key) is True, "missing or failed " + key)
        check(recovery.get("backup_integrity") == "ok", "backup integrity failed")
        check(recovery.get("rollback_distinct_binary") is True, "rollback binary identity is missing or unchanged")
        for key, limit in (("restore_seconds", 600), ("backup_age_seconds", 900), ("rollback_seconds", 600)):
            value = recovery.get(key)
            check(number(value) and value <= limit, key + " missing or over budget")
        check(recovery.get("alert_delivered") is True, "alert endpoint delivery unverified")
    return {"stage_evidence_pass": not problems, "tls_workload_pass": workload_pass,
            "problems": problems, "diagnostic_warnings": diagnostics,
            "production_acceptance": False,
            "limitations": ["Sampled RSS can miss peaks. Post-drain retention, DB size, host identity and owner sign-off require separate evidence."]}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("log", type=Path)
    parser.add_argument("--routes", required=True, type=Path, help="JSON array of required route paths")
    args = parser.parse_args()
    routes = json.loads(args.routes.read_text(encoding="utf-8"))
    if not isinstance(routes, list) or not routes or not all(isinstance(p, str) and p.startswith("/") for p in routes):
        parser.error("routes must be a nonempty JSON array of paths")
    result = grade(objects(args.log.read_text(encoding="utf-8-sig")), routes)
    print(json.dumps(result, indent=2))
    return int(not result["stage_evidence_pass"])


if __name__ == "__main__":
    raise SystemExit(main())


