# SPDX-License-Identifier: GPL-3.0-only
"""Synthetic --submit-timing records. No window or GPU needed."""
import csv
from io import StringIO
import unittest

from submit_timing import HEADER, PARTS, summarize


def record(i, first=None):
    def draw(full):
        queue = 16_000_000 if full else 1_000_000
        return dict(tessellate_ns=300_000, encode_ns=500_000, queue_submit_ns=queue,
                    submit_other_ns=200_000, submit_ns=queue + 1_000_000, wait_ns=1_000_000)

    row = dict(frame=i, ui_ns=20_000_000, full_first=first or 0, replay_draw_ns=0, **draw(first))
    row["total_ns"] = row["ui_ns"] + row["submit_ns"] + row["wait_ns"]
    if first is not None:
        replay = draw(not first)
        row.update(("replay_" + k, v) for k, v in replay.items())
        row["replay_draw_ns"] = replay["submit_ns"] + replay["wait_ns"]
    return row


def report(rows, compare=False):
    source = StringIO()
    source.write(f"# test, compare_blur={str(compare).lower()}\n# warm, allocated_bytes=123\n")
    writer = csv.DictWriter(source, fieldnames=rows[0])
    writer.writeheader()
    writer.writerows(rows)
    source.seek(0)
    return {(r[1], r[6]): dict(zip(HEADER, r)) for r in summarize(source, "glass")}


class SubmitTimingTest(unittest.TestCase):
    def test_mean_nearest_rank_and_exact_60hz_cutoff(self):
        rows = [record(i) for i in range(20)]
        for i, r in enumerate(rows):
            r["total_ns"] = 16_666_666 + (i == 19)
            r["ui_ns"] = r["total_ns"] - 3_000_000
        stage = report(rows)["primary", "total"]
        self.assertEqual((stage["scene"], stage["frames"], stage["long_frames"]), ("glass", 20, 1))
        self.assertAlmostEqual(stage["mean_ms"], 16.66666605, places=8)
        self.assertEqual((stage["p95_ms"], stage["long_mean_ms"]), (16.666666, 16.666667))

    def test_swapped_renderers_exclude_shared_layout(self):
        for order in ((0, 1, 1, 0), (1, 0, 0, 1)):
            result = report([record(i, first) for i, first in enumerate(order)], True)
            full, clip = (result[m, "queue_submit"] for m in ("full", "clipped"))
            self.assertEqual((full["submit_over_budget"], full["long_p95_ms"]), (4, 16))
            self.assertEqual((clip["long_frames"], clip["mean_ms"]), (0, 1))
            self.assertIsNone(clip["long_mean_ms"])
            self.assertEqual(result["clipped", "draw"]["mean_ms"], 3)
        with self.assertRaisesRegex(ValueError, "ABBA"):
            report([record(i, i % 2) for i in range(4)], True)

    def test_legacy_partial_negative_and_one_nanosecond_errors(self):
        old = record(0)
        for key in PARTS:
            del old[key]
        with self.assertRaisesRegex(ValueError, "--submit-timing"):
            report([old])
        for key in ("replay_submit_ns", "replay_wait_ns", *PARTS, *("replay_" + k for k in PARTS)):
            with self.subTest(key=key):
                row = record(0, 0)
                del row[key]
                with self.assertRaisesRegex(ValueError, key):
                    report([row], True)
                row[key] = -1
                with self.assertRaisesRegex(ValueError, "negative"):
                    report([row], True)
        for key in ("total_ns", "encode_ns", "replay_draw_ns", "replay_submit_other_ns"):
            row = record(0, 0)
            row[key] += 1
            with self.assertRaisesRegex(ValueError, "1 ns"):
                report([row], True)


if __name__ == "__main__":
    unittest.main()
