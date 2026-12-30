# SPDX-License-Identifier: GPL-3.0-only
"""Touch schedule and validation tests. No Gradle or JVM required."""
from contextlib import redirect_stderr
import io
from pathlib import Path
import unittest
from unittest.mock import patch

import touch_fling as f


class FlingTests(unittest.TestCase):
    def validate(self, steps=12, pause=0, change=lambda trace, timeline: None):
        up = 5 + steps + pause
        trace, timeline = [], ["scene\tframe\tpage\tposition\tbodyTopPx"]
        stages = {3: "idle", 4 + steps: "lastmove", up: "release", up + 90: "end"}
        for frame in range(3, up + 91):
            y = 360 if frame < 5 else 277
            timeline.append(f"light-glass-scroll\t{frame}\tHome\t0.0\t{y}")
            if 4 <= frame <= 4 + steps or frame == up:
                event = "Press" if frame == 4 else "Release" if frame == up else "Move"
                finger = 703.35 - 108 * min(frame - 4, steps) / steps
                trace.append(f"event\t{frame}\t{f.nanos(frame)//10**6}\t{event}\t360.0\t{finger}\t0.0\t0.0")
            if frame in stages:
                trace.append(f"capture\t{frame}\t{f.nanos(frame)}\t{stages[frame]}")
                trace.append(f"node\t{frame}\tnull\tRect.fromLTRB(49, {y}, 270, {y+32})\tBasic Component")
        change(trace, timeline)
        files = {"trace.tsv": "\n".join(trace), "timeline.tsv": "\n".join(timeline)}
        with patch.object(Path, "read_text", lambda p, *a, **kw: files[p.name]), patch.object(f.Image, "open") as image:
            png = image.return_value.__enter__.return_value
            png.format, png.size = "PNG", (720, 1563)
            names = f.validate_case(Path("sample"), "light-glass-scroll", steps, pause, 90)
            self.assertEqual(png.verify.call_count, 4)
            self.assertEqual(len(names), 6)

    def test_three_schedules_allow_zero_coast(self):
        for steps, pause in [(12, 0), (9, 0), (12, 6)]:
            self.validate(steps, pause)

    def test_integer_displacement_and_rejected_timeline_changes(self):
        scene = "dark-original-scroll"
        header = "scene\tframe\tpage\tposition\tbodyTopPx\n"
        content = header + f"{scene}\t3\tHome\t0\t357.0\n{scene}\t4\tHome\t0.0\t342\n"
        with patch.object(Path, "read_text", return_value=content):
            self.assertEqual(f.read_displacement(Path("rust"), scene, 2), [0, 15])
        for changed in [content.replace("342", "342.2"), content.replace("342", "nan"),
                        content.replace("Home", "Icon"), content.replace("original", "glass"),
                        content.replace("\t4\t", "\t5\t"), content.splitlines()[0]]:
            with patch.object(Path, "read_text", return_value=changed), self.assertRaises(ValueError):
                f.read_displacement(Path("rust"), scene, 2)

    def test_scene_trace_replay_requires_an_executable(self):
        for flag in ("--rust", "--recorded"):
            flags = [flag, "src", "--output", "absent-output"]
            if flag == "--rust":
                flags.append("--reuse")
            with patch.object(f.capture, "run") as run, redirect_stderr(io.StringIO()), self.assertRaises(SystemExit):
                f.main(flags)
            run.assert_not_called()

    def test_invalid_input_or_output(self):
        for change in (
            lambda t, y: t.pop(2),
            lambda t, y: t.append("event\t30\t500\tMove\t360\t595.35\t0\t0"),
            lambda t, y: t.__setitem__(2, t[2].replace("Press", "Scroll")),
            lambda t, y: t.__setitem__(2, t[2].replace("66", "67")),
            lambda t, y: t.__setitem__(2, t[2].replace("360.0", "320.0")),
            lambda t, y: y.__setitem__(1, y[1].replace("360", "361")),
            lambda t, y: y.__setitem__(8, y[8].replace("Home", "Icon")),
            lambda t, y: y.pop(),
        ):
            with self.assertRaises(ValueError):
                self.validate(change=change)

    def test_refuse_existing_directory_before_preparation(self):
        with patch.object(f.capture, "prepare") as prepare, redirect_stderr(io.StringIO()), self.assertRaises(SystemExit):
            f.main(["--source", ".", "--output", "."])
        prepare.assert_not_called()


if __name__ == "__main__":
    unittest.main()
