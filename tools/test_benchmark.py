# SPDX-License-Identifier: GPL-3.0-only
"""Check latency reporting with deterministic counters. No GPU required."""
import csv
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

from benchmark import stats, summarize


class MeasurementTest(unittest.TestCase):
    def setUp(self):
        folder = TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.file = Path(folder.name) / "frame.csv"

    def write(self, pair=True, sequence=(0, 1, 2, 3), order=(1, 0, 0, 1)):
        with self.file.open("w", encoding="utf-8", newline="") as out:
            out.write(f"# test, compare_blur={str(pair).lower()}\n")
            writer = csv.writer(out)
            writer.writerow("frame ui_ns submit_ns wait_ns total_ns shapes uploads upload_pixels "
                            "frees repaint_ns passes managed_bytes full_first replay_draw_ns".split())
            for i, first in zip(sequence, order):
                first = int(pair and first)
                primary = (2 + first) * 1_000_000
                second = (3 - first) * 1_000_000 if pair else 0
                writer.writerow([i, 900, 100, primary - 100, primary + 900, 3, 1, 256, 0, i,
                                 1 + int(i == 0), 256 + i, first, second])

    def test_paired_work_excludes_layout_and_swaps_order(self):
        self.write()
        data = summarize(self.file, 4, True)
        self.assertEqual(data["full_ms"]["median"], 3)
        self.assertEqual(data["clipped_ms"]["median"], 2)
        self.assertEqual(data["paired_delta_ms"]["median"], 1)
        self.assertEqual(data["multi_pass_frames"], 1)
        self.assertEqual(data["upload_pixels"], 1024)
        self.assertEqual(data["peak_managed_bytes"], 259)
        self.assertEqual(data["immediate_repaints"], 1)
        self.assertNotIn("frame_ms", data)

    def test_normal_latency_includes_layout_and_wait(self):
        self.write(False)
        data = summarize(self.file, 4, False)
        self.assertAlmostEqual(data["frame_ms"]["median"], 2.0009)
        self.assertAlmostEqual(data["wait_ms"]["p95"], 1.9999)
        self.assertNotIn("full_ms", data)

    def test_percentile_uses_nearest_rank(self):
        self.assertEqual(stats([1_000_000] * 19 + [99_000_000])["p95"], 1)
        self.assertEqual(stats([1_000_000] * 18 + [99_000_000])["p95"], 99)

    def test_wrong_mode_truncated_frames_and_unbalanced_order_are_rejected(self):
        self.write()
        for args in ((4, False), (3, True)):
            with self.assertRaises(ValueError):
                summarize(self.file, *args)
        for opts in ({"order": (1, 1, 1, 1)}, {"sequence": (0, 1, 1, 2)}):
            self.write(**opts)
            with self.assertRaises(ValueError):
                summarize(self.file, 4, True)


if __name__ == "__main__":
    unittest.main()
