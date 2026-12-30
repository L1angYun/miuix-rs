# SPDX-License-Identifier: GPL-3.0-only
"""Check latency reporting with deterministic counters. No GPU required."""
import argparse
import csv
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

from benchmark import DEFAULT_SCENES, TRACE_CYCLES, add_scenes, check_frames, stats, summarize


class MeasurementTest(unittest.TestCase):
    def setUp(self):
        folder = TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.file = Path(folder.name) / "frame.csv"

    def write(self, pair=True, sequence=(0, 1, 2, 3), order=(1, 0, 0, 1),
              repaints=None, work=False, scenes=False, deltas=None):
        with self.file.open("w", encoding="utf-8", newline="") as out:
            out.write(f"# test, compare_blur={str(pair).lower()}\n")
            writer = csv.writer(out)
            columns = ("frame ui_ns submit_ns wait_ns total_ns shapes uploads upload_pixels "
                       "frees repaint_ns passes managed_bytes full_first replay_draw_ns").split()
            if work:
                fields = ("blur_texture_pixels shared_draws shared_pixels screen_draws screen_pixels "
                          "fixed_draws fixed_pixels progressive_draws progressive_pixels").split()
                if scenes:
                    fields.extend(("scene_requests", "scene_resumes", "scene_prefix_jobs",
                                   "scene_reused_jobs"))
                columns.extend(fields)
                if pair:
                    columns.extend("replay_" + key for key in fields)
            writer.writerow(columns)
            for i, first in zip(sequence, order):
                first = int(pair and first)
                primary = (2 + first) * 1_000_000
                second = (3 - first) * 1_000_000 if pair else 0
                if deltas is not None:
                    second = primary - (2 * first - 1) * deltas[i]
                delay = i if repaints is None else repaints[i]
                row = [i, 900, 100, primary - 100, primary + 900, 3, 1, 256, 0, delay,
                       1 + int(i == 0), 256 + i, first, second]
                if work:
                    for full in ((first, 1 - first) if pair else (first,)):
                        row.extend([1000 - i, 2, 100 + full * 50, 2, 20, 3, 30, 4, 40])
                        if scenes:
                            row.extend([3, 2 * (1 - full), 50, 20 * (1 - full)])
                writer.writerow(row)

    def test_traces_are_opt_in_and_allow_complete_cycles(self):
        parser = argparse.ArgumentParser()
        parser.add_argument("--frames", type=int, default=120)
        add_scenes(parser)
        self.assertEqual(parser.parse_args([]).scenes, list(DEFAULT_SCENES))
        self.assertTrue(set(DEFAULT_SCENES).isdisjoint(TRACE_CYCLES))
        for scene, frames in (("icon-clear", 12), ("licenses-a11y", 120)):
            args = parser.parse_args(["--scenes", scene, "--frames", str(frames)])
            check_frames(parser, args)
            self.assertEqual(len(TRACE_CYCLES[scene]), frames)

    def test_opt_in_search_trace_needs_real_workload_and_complete_input(self):
        self.write(False, sequence=range(12), order=(0,) * 12)
        with self.assertRaisesRegex(ValueError, "incomplete icon-clear"):
            summarize(self.file, 12, False, scene="icon-clear")
        header, columns, *rows = self.file.read_text(encoding="utf-8").splitlines()
        lines = [header, "# trace=icon-clear", columns + ",trace_action"]
        actions = (5, 1, 1, 2, 5, 5, 5, 6, 7, 8, 0, 0)
        lines.extend(f"{row},{action}" for row, action in zip(rows, actions))
        self.file.write_text("\n".join(lines), encoding="utf-8")
        result = summarize(self.file, 12, False, scene="icon-clear")["by_input"]
        self.assertEqual(result["clear"]["frames"], 1)
        self.assertEqual(result["type"]["multi_pass_frames"], 1)
        self.assertEqual(result["wheel_down"]["upload_pixels"], 512)
        lines[-1] = rows[-1] + ",5"
        self.file.write_text("\n".join(lines), encoding="utf-8")
        with self.assertRaisesRegex(ValueError, "incomplete icon-clear"):
            summarize(self.file, 12, False, scene="icon-clear")

    def test_scene_reuse_follows_the_renderer_not_the_run_order(self):
        self.write(work=True, scenes=True)
        counts = summarize(self.file, 4, True)["blur_work"]
        for path in ("clipped", "full"):
            self.assertEqual(counts[path]["scene_requests"], 12)
            self.assertEqual(counts[path]["scene_prefix_jobs"], 200)
        self.assertEqual(counts["clipped"]["scene_resumes"], 8)
        self.assertEqual(counts["clipped"]["scene_reused_jobs"], 80)
        self.assertEqual(counts["full"]["scene_reused_jobs"], 0)
        self.write(False, work=True, scenes=True)
        s = self.file.read_text(encoding="utf-8").replace(",50,20", ",50,51", 1)
        self.file.write_text(s, encoding="utf-8")
        with self.assertRaisesRegex(ValueError, "Reused more"):
            summarize(self.file, 4, False)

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
        self.assertNotIn("blur_work", data)
        self.assertEqual(data["paired_delta_by_first_ms"]["full"]["median"], 1)
        self.assertEqual(data["paired_delta_by_first_ms"]["clipped"]["median"], 1)

    def test_paired_blocks_preserve_chronology_and_both_warmup_phases(self):
        for quartet in ((1, 0, 0, 1), (0, 1, 1, 0)):
            self.write(order=quartet * 3, sequence=range(12), deltas=[0, 0, 0, 2_000_000] * 3)
            data = summarize(self.file, 12, True)
            self.assertEqual(data["paired_delta_ms"]["median"], 0)
            self.assertEqual(data["paired_block_mean_delta_ms"], {"median": 0.5, "p95": 0.5})

        self.write(order=(0, 1), sequence=range(2))
        partial = summarize(self.file, 2, True)
        self.assertIsNone(partial["paired_block_mean_delta_ms"])
        self.assertEqual(partial["paired_delta_ms"]["median"], 1)

    def test_balanced_orders_can_still_bias_every_sixth_scroll_frame(self):
        for order in ((1, 0) * 6, (1, 0, 0, 1, 0, 1, 1, 0, 1, 0, 0, 1)):
            self.write(order=order, sequence=range(12))
            self.assertEqual(sum(order), 6)
            self.assertEqual(order[0], order[6])
            with self.assertRaisesRegex(ValueError, "ABBA"):
                summarize(self.file, 12, True)

    def test_normal_latency_includes_layout_and_wait(self):
        self.write(False)
        data = summarize(self.file, 4, False)
        self.assertAlmostEqual(data["frame_ms"]["median"], 2.0009)
        self.assertAlmostEqual(data["wait_ms"]["p95"], 1.9999)
        self.assertNotIn("full_ms", data)
        self.assertIsNone(data["by_repaint"]["sleeping"]["ui_ms"])

    def test_repaint_preserves_duration_max_and_finite_delays(self):
        never = 18446744073709551615999999999
        self.write(False, repaints=[0, 16_666_667, never - 1, never])
        groups = summarize(self.file, 4, False)["by_repaint"]
        self.assertEqual(groups["immediate"]["frames"], 1)
        self.assertEqual(groups["delayed"]["frames"], 2)
        self.assertEqual(groups["sleeping"]["frames"], 1)
        self.assertAlmostEqual(groups["sleeping"]["ui_ms"]["median"], 900 / 1e6)
        self.write(False, repaints=[0, 1, 2, never + 1])
        with self.assertRaisesRegex(ValueError, "repaint delay"):
            summarize(self.file, 4, False)

    def test_primary_counts_live_pixels_separately_from_cumulative_draws(self):
        self.write(False, work=True)
        work = summarize(self.file, 4, False)["blur_work"]["primary"]
        self.assertEqual(work["peak_texture_pixels"], 1000)
        self.assertEqual(work["end_texture_pixels"], 997)
        self.assertEqual(work["filter_draws"], 4 * 11)
        self.assertEqual(work["filter_pixels"], 4 * 190)
        self.assertEqual(work["fixed_pixels"], 120)

    def test_work_follows_the_renderer_in_both_replay_orders(self):
        self.write(work=True)
        work = summarize(self.file, 4, True)["blur_work"]
        self.assertEqual(work["full"]["shared_pixels"], 600)
        self.assertEqual(work["clipped"]["shared_pixels"], 400)
        self.assertEqual(work["clipped"]["progressive_draws"], 16)
        lines = self.file.read_text(encoding="utf-8").splitlines()
        self.file.write_text("\n".join(line.rsplit(",", 1)[0] if not line.startswith("#") else line
                                       for line in lines), encoding="utf-8")
        with self.assertRaisesRegex(ValueError, "blur work"):
            summarize(self.file, 4, True)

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
