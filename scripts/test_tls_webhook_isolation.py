import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import MagicMock, patch

from scripts import a3_stage_alert as alert
from scripts.qualify_tls_staging import isolate_webhook_environment


class WebhookIsolationTest(unittest.TestCase):
    def test_file_endpoint_stays_in_parent(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "endpoint"
            path.write_text("https://example.invalid/private", encoding="utf-8")
            with patch.dict(os.environ, {"A3_STAGE_WEBHOOK_FILE": str(path)}, clear=False):
                os.environ.pop("A3_STAGE_WEBHOOK_URL", None)
                url = isolate_webhook_environment(True)
                self.assertEqual(url, "https://example.invalid/private")
                result = subprocess.run(
                    [sys.executable, "-c",
                     "import os; print(int(any(k in os.environ for k in "
                     "('A3_STAGE_WEBHOOK_URL', 'A3_STAGE_WEBHOOK_FILE'))))"],
                    check=True, capture_output=True, text=True, timeout=10)
                self.assertEqual(result.stdout.strip(), "0")
                opener = MagicMock()
                opener.open.return_value.__enter__.return_value.status = 204
                with patch.object(alert.urllib.request, "build_opener", return_value=opener), \
                     patch.object(alert, "endpoint", side_effect=AssertionError("unexpected lookup")):
                    self.assertEqual(alert.deliver("test", "firing", url=url)["http_status"], 204)
                self.assertEqual(opener.open.call_args[0][0].full_url, url)

    def test_disabled_or_invalid_endpoint_is_removed(self):
        for enabled in (False, True):
            with patch.dict(os.environ, {"A3_STAGE_WEBHOOK_URL": "http://example.invalid/",
                                         "A3_STAGE_WEBHOOK_FILE": "unused"}):
                if enabled:
                    with self.assertRaises(alert.DeliveryError):
                        isolate_webhook_environment(True)
                else:
                    self.assertIsNone(isolate_webhook_environment(False))
                self.assertNotIn("A3_STAGE_WEBHOOK_URL", os.environ)
                self.assertNotIn("A3_STAGE_WEBHOOK_FILE", os.environ)


if __name__ == "__main__":
    unittest.main()
