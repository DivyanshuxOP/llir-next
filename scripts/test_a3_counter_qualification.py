import sqlite3
import unittest
from unittest.mock import MagicMock, patch

from scripts.check_a3_stage import grade
from scripts.qualify_tls_staging import verify_issue_counter, verify_metrics


class CounterQualificationTest(unittest.TestCase):
    def test_optional_counter_and_mismatch(self):
        with sqlite3.connect(":memory:") as db:
            db.execute("CREATE TABLE issues (id INTEGER PRIMARY KEY)")
            db.execute("INSERT INTO issues DEFAULT VALUES")
            self.assertEqual(verify_issue_counter(db), 1)
            db.execute("CREATE TABLE issue_meta (key TEXT PRIMARY KEY, value INTEGER)")
            with self.assertRaises(RuntimeError):
                verify_issue_counter(db)
            db.execute("INSERT INTO issue_meta VALUES ('total', 1)")
            self.assertEqual(verify_issue_counter(db), 1)
            db.execute("INSERT INTO issues DEFAULT VALUES")
            with self.assertRaises(RuntimeError):
                verify_issue_counter(db)

    @patch("scripts.qualify_tls_staging.urllib.request.urlopen")
    def test_metrics_requires_exact_sample(self, open_url):
        response = MagicMock()
        response.status = 200
        response.read.return_value = b"# HELP issue_tracker_total Total\nissue_tracker_total 12\n"
        open_url.return_value.__enter__.return_value = response
        verify_metrics(1234, None, 12)
        with self.assertRaises(RuntimeError):
            verify_metrics(1234, None, 1)
        self.assertEqual(open_url.call_args.args[0], "https://localhost:1234/metrics")

    def test_steady_duration_gate(self):
        routes = ["/issues", "/api/issues", "/api/healthz", "/metrics", "/static/style.css"]

        def records(steady):
            result = []
            for rate, seconds in ((100, steady), (150, 1800)):
                count = rate * seconds
                result.extend([
                    {"phase": "tls_proxy", "rate": rate, "duration_seconds": seconds},
                    {"offered": count, "completed": count, "errors": 0, "dropped": 0,
                     "p50_ms": 1, "p95_ms": 2, "p99_ms": 3,
                     "routes": {path: {"completed": count // 5, "errors": 0} for path in routes}},
                    {"process": "llir_server", "sample_seconds": seconds,
                     "cpu_seconds": 0, "peak_sampled_rss_mib": 1},
                ])
            return result

        self.assertTrue(grade(records(300), routes)["tls_workload_pass"])
        self.assertFalse(grade(records(299), routes)["tls_workload_pass"])


if __name__ == "__main__":
    unittest.main()
