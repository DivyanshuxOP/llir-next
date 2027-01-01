"""Isolated OPS05 staging test for an overdue SQLite backup.

No alert is sent unless --alert-format discord is explicitly supplied.
Endpoint configuration is read from A3_STAGE_WEBHOOK_URL or A3_STAGE_WEBHOOK_FILE.
"""
import argparse
from contextlib import closing
import json
import os
from pathlib import Path
import secrets
import sqlite3
import tempfile
import time

if __package__:
    from .a3_stage_alert import endpoint, timed_deliver
else:
    from a3_stage_alert import endpoint, timed_deliver

MAX_AGE_SECONDS = 900


def backup(source, destination):
    with closing(sqlite3.connect(str(destination))) as target:
        source.backup(target)


def verify(path, expected):
    with closing(sqlite3.connect(str(path))) as db:
        integrity = db.execute("PRAGMA integrity_check").fetchone()[0]
        rows = db.execute("SELECT id, value FROM probe ORDER BY id").fetchall()
    if integrity != "ok" or rows != expected:
        raise RuntimeError("Backup integrity or content verification failed")


def run_drill(webhook_url=None):
    incident = "ops05-backup-" + secrets.token_hex(8)
    receipts = []
    with tempfile.TemporaryDirectory(prefix="llir-stale-backup-") as directory:
        root = Path(directory)
        with closing(sqlite3.connect(str(root / "source.db"))) as source:
            source.execute("CREATE TABLE probe (id INTEGER PRIMARY KEY, value TEXT)")
            source.execute("INSERT INTO probe VALUES (1, 'synthetic')")
            source.commit()
            stale = root / "stale.db"
            backup(source, stale)
            old = time.time() - 2 * MAX_AGE_SECONDS
            os.utime(str(stale), (old, old))
            age = time.time() - stale.stat().st_mtime
            if age <= MAX_AGE_SECONDS:
                raise RuntimeError("Synthetic backup did not exceed age threshold")
            expected = source.execute("SELECT id, value FROM probe ORDER BY id").fetchall()
            verify(stale, expected)
            if webhook_url:
                receipts.append(timed_deliver(incident, "firing", discord=True, url=webhook_url))
            fresh = root / "fresh.db"
            backup(source, fresh)
            verify(fresh, expected)
            fresh_age = time.time() - fresh.stat().st_mtime
            if not 0 <= fresh_age <= MAX_AGE_SECONDS:
                raise RuntimeError("Replacement backup age outside threshold")
            if webhook_url:
                receipts.append(timed_deliver(incident, "resolved", discord=True, url=webhook_url))
    return {"event": "ops05_staging_test", "incident_id": incident,
            "threshold_seconds": MAX_AGE_SECONDS, "stale_age_seconds": round(age, 3),
            "replacement_age_seconds": round(fresh_age, 3), "integrity": "ok",
            "receipts": receipts, "operator_acknowledgement": "pending"}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--alert-format", choices=("discord",))
    args = parser.parse_args()
    url = endpoint() if args.alert_format == "discord" else None
    print(json.dumps(run_drill(url)), flush=True)


if __name__ == "__main__":
    main()
