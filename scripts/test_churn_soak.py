import unittest

from check_churn_soak import check


class SoakTests(unittest.TestCase):
    def setUp(self):
        self.lines = ["initial rss_mib=2 handles_or_fds=7",
                      "post_warmup requests=50 rss_mib=2 handles_or_fds=7"]
        self.lines.extend(f"elapsed_seconds={t} requests={t*10} rss_mib=2 handles_or_fds=7"
                          for t in range(300, 86401, 300))
        self.lines.append("summary requests=864000 duration_seconds=86400 latency_observations=864000 "
                          "peak_post_warmup_rss_mib=4 peak_handles_or_fds=8 "
                          "rss_growth_mib=0 handle_or_fd_growth=0")

    def test_full_duration(self):
        self.assertEqual(check("\n".join(self.lines))["status"], "passed")

    def test_pending_summary(self):
        self.assertEqual(check("\n".join(self.lines[:-1]))["status"], "incomplete")

    def test_gap(self):
        del self.lines[20]
        self.assertEqual(check("\n".join(self.lines))["status"], "incomplete")

    def test_retention(self):
        for i in range(-14, -1):
            self.lines[i] = self.lines[i].replace("rss_mib=2", "rss_mib=3")
        self.assertEqual(check("\n".join(self.lines))["status"], "failed")

    def test_growth_limit(self):
        self.lines[-1] = self.lines[-1].replace("peak_handles_or_fds=8", "peak_handles_or_fds=30")
        self.lines[-1] = self.lines[-1].replace("growth=0", "growth=23")
        self.assertEqual(check("\n".join(self.lines))["status"], "failed")

    def test_counter_reset(self):
        self.lines[20] = self.lines[19]
        with self.assertRaises(ValueError):
            check("\n".join(self.lines))

    def test_wrong_total(self):
        with self.assertRaises(ValueError):
            check("\n".join(self.lines).replace("observations=864000", "observations=10"))


if __name__ == "__main__":
    unittest.main()
