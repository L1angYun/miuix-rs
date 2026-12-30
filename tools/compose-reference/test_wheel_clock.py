# SPDX-License-Identifier: GPL-3.0-only
"""Offline protocol checks, without a Kotlin runtime, GPU or desktop binary."""
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

import wheel_clock as w
from test_gestures import script


class WheelClockTest(unittest.TestCase):
    def test_pinned_preserves_control_times_and_uniform_has_no_clipped_interval(self):
        for name, (mode, hz) in w.GROUPS.items():
            with self.subTest(name=name):
                clock = w.schedule(mode, hz)
                count = {"pinned": {60: 126, 90: 188, 120: 247, 144: 297, 165: 339, 240: 489},
                         "uniform": {60: 126, 120: 251, 144: 301, 240: 501}}[mode][hz]
                self.assertEqual(len(clock), count)
                self.assertEqual([(t, dy) for t, _, dy in clock if dy],
                                 [(66666667 if mode == "pinned" else 83333333, 3), (1083333333, -3)])
                if mode == "pinned":
                    self.assertEqual([(t, s) for t, s, _ in clock if s != "-"],
                                     [(w.g.nanos(i), s) for i, s in w.STAGES.items()])
                    self.assertEqual([r[0] for r in clock[:5]], [w.g.nanos(i) for i in range(5)])
                start = 5 if mode == "pinned" else 1
                diffs = [clock[i][0]-clock[i-1][0] for i in range(start, len(clock))]
                self.assertTrue(all(0 < d <= -(-10**9 // hz) for d in diffs))
                self.assertEqual([d for d in diffs if d < 10**9 // hz],
                                 {"pinned-90": [5555556, 5555556, 5555555],
                                  "pinned-144": [5555556, 1388889, 2777777],
                                  "pinned-165": [4545455, 1515152, 4545454]}.get(name, []))

    def test_uniform_wheel_does_not_truncate_fractional_event_frames(self):
        self.assertEqual(len(w.GROUPS), 10)
        for hz in (90, 165):
            with self.assertRaises(ValueError):
                w.schedule("uniform", hz)

    def test_dedicated_probe_keeps_the_original_render_path(self):
        source = (w.c.HERE / "GestureProbe.kt").read_text(encoding="utf-8-sig")
        custom = w.overlay()
        self.assertEqual(custom.count("val ns = WheelClock.nanos(frame)"), 1)
        self.assertTrue(custom.replace("WheelClock.nanos(frame)", "nanos(frame)").startswith(source))
        self.assertIn("scene.render(ns).use", custom)
        self.assertNotIn("object WheelClock", source)

    def test_single_pixel_and_single_frame_differences_are_preserved(self):
        clock = w.schedule("uniform", 240)
        start = 19
        original = [0] * (len(clock)-start)
        replay = original.copy()
        original[2], replay[3] = 1, 1
        result = w.compare(dict(firstFrame=start, bodyTravelPx=original),
                           dict(firstFrame=start, bodyTravelPx=replay), clock)
        self.assertEqual((result["matches"], result["frames"], result["maxAbsErrorPx"]), (480, 482, 1))
        self.assertEqual([r["ns"] for r in result["mismatches"]], [clock[21][0], clock[22][0]])

    def test_replay_requires_every_semantic_row_clock_and_capture(self):
        clock = w.schedule("pinned", 144)
        with TemporaryDirectory() as tmp, patch.object(w.variants, "validate_png"):
            folder = Path(tmp)
            files = {
                "ns.txt": [str(t) for t, _, _ in clock],
                "timeline.tsv": ["scene\tframe\tpage\tposition\tbodyTopPx"] +
                                [f"{w.SCENE}\t{i}\tHome\t0\t360" for i in range(3, len(clock))],
                "frames.tsv": ["name\tframe\tpage\tposition"],
            }
            for i, (_, stage, _) in enumerate(clock):
                if stage != "-":
                    (folder / f"{w.SCENE}-{stage}.png").touch()
                    files["frames.tsv"].append(f"{w.SCENE}-{stage}\t{i}\tHome\t0")
            for name, rows in files.items():
                (folder / name).write_text("\n".join(rows), encoding="utf-8")
            self.assertEqual(w.observe(folder, clock)["semanticRows"], 294)
            for name, rows in files.items():
                with self.subTest(file=name):
                    (folder / name).write_text("\n".join(rows[:-1]), encoding="utf-8")
                    with self.assertRaises(ValueError):
                        w.observe(folder, clock)
                    (folder / name).write_text("\n".join(rows), encoding="utf-8")

    def test_control_checks_completed_returns_and_integer_event_times(self):
        clock = w.schedule("pinned", 60)
        with TemporaryDirectory() as tmp:
            folder = Path(tmp)
            stages = ["frame\tns\tmillis\tstage"]
            stages.extend(f"{i}\t{ns}\t{ns//10**6}\t{s}" for i, (ns, s, _) in enumerate(clock))
            for name, rows in {
                "clock.tsv": w.plan(clock),
                "scene.txt": [w.SCENE],
                "returned.tsv": stages,
                "timer.txt": ["press=100 timeout=500 fired=600 withTimeoutAt=500"],
            }.items():
                (folder / name).write_text("\n".join(rows), encoding="utf-8")
            path = folder / (w.SCENE + ".tsv")
            path.write_text(script("scroll"), encoding="utf-8")
            w.verify_trace(folder, clock, folder)
            path.write_text(script("scroll").replace("\t66\tMove", "\t67\tMove"), encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "timestamp"):
                w.verify_trace(folder, clock, folder)
            path.write_text(script("scroll"), encoding="utf-8")
            (folder / "returned.tsv").write_text("\n".join(stages[:-1]), encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "render return"):
                w.verify_trace(folder, clock, folder)

    def test_no_renderer_is_started_when_verifying_a_saved_capture(self):
        with patch.object(w, "verified") as verify, patch.object(w.c, "run") as run, patch("builtins.print"):
            self.assertEqual(w.main(["--recorded", "compose"]), 0)
            verify.assert_called_once()
            run.assert_not_called()


if __name__ == "__main__":
    unittest.main()
