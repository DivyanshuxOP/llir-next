"""Offline regression tests for D2 resume identity validation."""
import json
import tempfile
import unittest
from pathlib import Path

import run_d2_eval as d2


class ResumeIdentityTests(unittest.TestCase):
    def test_configuration_and_task_changes_invalidate_identity(self):
        schedule = d2.build_schedule()
        identity = d2.evaluation_identity(schedule, "model", 1, 42, "https://example.invalid/v1")
        for model, repairs, seed, endpoint in [
            ("other", 1, 42, "https://example.invalid/v1"),
            ("model", 2, 42, "https://example.invalid/v1"),
            ("model", 1, 43, "https://example.invalid/v1"),
            ("model", 1, 42, "https://other.invalid/v1"),
        ]:
            self.assertNotEqual(identity, d2.evaluation_identity(schedule, model, repairs, seed, endpoint))
        changed = [dict(a) for a in schedule]
        changed[0]["expected_stdout"] += "changed"
        self.assertNotEqual(identity, d2.evaluation_identity(changed, "model", 1, 42, "https://example.invalid/v1"))
        with self.assertRaises(ValueError):
            d2.evaluation_identity(schedule, "model", 1, 42, "https://user:secret@example.invalid/v1")

    def test_rejects_stale_duplicate_and_malformed_records(self):
        schedule = d2.build_schedule()
        identity = {"version": 1, "model": "model", "config_sha256": "a", "harness_sha256": "b"}
        record = {k: schedule[0][k] for k in ("attempt_id", "task", "category", "format", "trial")}
        record.update(model="model", evaluation_identity=identity)
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "attempts.jsonl"
            path.write_text(json.dumps(record) + "\n", encoding="utf-8")
            self.assertEqual(len(d2.load_completed(path, schedule, identity)), 1)
            for invalid in [
                json.dumps(dict(record, task="different")),
                json.dumps(dict(record, evaluation_identity=dict(identity, harness_sha256="changed"))),
                json.dumps(dict(record, model="other")),
                json.dumps(record) + "\n" + json.dumps(record),
                '{"truncated":',
            ]:
                path.write_text(invalid + "\n", encoding="utf-8")
                with self.assertRaises(ValueError):
                    d2.load_completed(path, schedule, identity)


if __name__ == "__main__":
    unittest.main()
