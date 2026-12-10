import unittest

import benchmark_m6


class DesktopFrameStatsTests(unittest.TestCase):
    def test_parses_runtime_frame_stats_not_process_elapsed_time(self):
        output = """
[SDL3_FRAME_STATS frames=120 loop_ms=1000.00 avg_frame_ms=8.333 fps=120.0]
M5_DESKTOP_OK frames=120
"""
        stats = benchmark_m6.parse_sdl_frame_stats(output, expected_frames=120)
        self.assertEqual(stats["frames"], 120)
        self.assertEqual(stats["loop_ms"], 1000.0)
        self.assertEqual(stats["avg_frame_ms"], 8.333)
        self.assertEqual(stats["fps"], 120.0)

    def test_rejects_missing_or_wrong_frame_count(self):
        with self.assertRaisesRegex(ValueError, "frame stats"):
            benchmark_m6.parse_sdl_frame_stats("M5_DESKTOP_OK frames=120", expected_frames=120)
        with self.assertRaisesRegex(ValueError, "expected 120 frames"):
            benchmark_m6.parse_sdl_frame_stats(
                "[SDL3_FRAME_STATS frames=30 loop_ms=400 avg_frame_ms=13.333 fps=75.0]",
                expected_frames=120,
            )


class ComputeBackendTests(unittest.TestCase):
    def test_reads_actual_matrix_backend_from_runtime_output(self):
        info = benchmark_m6.parse_matmul_backend(
            "MATRIX_SIMD_OK n=192 sum=1\n"
            "[LLIR_MATMUL_BACKEND:opencl-gpu device=NVIDIA GPU reason=opencl]\n"
        )
        self.assertEqual(info["backend"], "opencl-gpu")
        self.assertEqual(info["device"], "NVIDIA GPU")
        self.assertEqual(info["reason"], "opencl")

    def test_rejects_unidentified_matrix_backend(self):
        with self.assertRaisesRegex(ValueError, "backend marker missing"):
            benchmark_m6.parse_matmul_backend("MATRIX_SIMD_OK n=192 sum=1")


if __name__ == "__main__":
    unittest.main()
