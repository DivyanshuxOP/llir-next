import unittest
from unittest.mock import patch

from scripts import test_stale_backup_drill as drill


class StaleBackupTest(unittest.TestCase):
    def test_local_recovery_without_delivery(self):
        with patch.object(drill, "timed_deliver", side_effect=AssertionError("unexpected delivery")):
            result = drill.run_drill()
        self.assertGreater(result["stale_age_seconds"], result["threshold_seconds"])
        self.assertLessEqual(result["replacement_age_seconds"], result["threshold_seconds"])
        self.assertEqual(result["integrity"], "ok")
        self.assertEqual(result["receipts"], [])

    def test_explicit_delivery_states(self):
        with patch.object(drill, "timed_deliver", return_value={"http_status": 204}) as deliver:
            result = drill.run_drill("https://example.invalid/test")
        self.assertEqual([call.args[1] for call in deliver.call_args_list], ["firing", "resolved"])
        self.assertTrue(all(call.kwargs["discord"] for call in deliver.call_args_list))
        self.assertEqual(len(result["receipts"]), 2)


if __name__ == "__main__":
    unittest.main()
