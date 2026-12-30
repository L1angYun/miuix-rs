# SPDX-License-Identifier: GPL-3.0-only
"""Touch schedule and validation tests. No Gradle or JVM required."""
from contextlib import redirect_stderr
import io
import json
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

    def test_path_inputs_isolate_reversals_and_new_contacts(self):
        a, b = f.PATHS["turn"], f.PATHS["edge"]
        self.assertEqual(a[:-4], b[:-4])
        self.assertEqual(a[-2:], b[-2:])
        self.assertNotEqual(a[-4:-2], b[-4:-2])
        brake = [y for i, kind, y in f.PATHS["brake"]]
        self.assertEqual(sorted(brake), brake)
        self.assertEqual(f.PATHS["catch"][-2:], [(17, "Press", 0), (21, "Release", 0)])
        self.assertEqual(f.PATHS["catch"][:-1], f.PATHS["redrag"][:-4])

    def test_variable_schedule_checks_the_second_down_and_missing_frames(self):
        for key, steps, hold, distance in f.path_cases():
            events = f.PATHS[key]
            up = 5 + steps + hold
            self.assertEqual(events[-1], (up, "Release", distance))
            self.assertEqual(max(i for i, k, _ in events if k == "Move"), 4 + steps)
            stages = {3: "idle", 4+steps: "lastmove", up: "release", up+30: "end"}
            trace = [f"event\t{i}\t{f.nanos(i)//10**6}\t{k}\t360\t{703.35-dy}\t0\t0"
                     for i, k, dy in events]
            for i, stage in stages.items():
                y = 360 if i < 5 else 277
                trace.extend([f"capture\t{i}\t{f.nanos(i)}\t{stage}",
                              f"node\t{i}\tnull\tRect.fromLTRB(49, {y}, 270, {y+32})\tBasic Component"])
            rows = ["scene\tframe\tpage\tposition\tbodyTopPx"]
            rows.extend(f"light-glass-scroll\t{i}\tHome\t0\t{360 if i < 5 else 277}" for i in range(3, up+31))
            files = {"trace.tsv": "\n".join(trace), "timeline.tsv": "\n".join(rows)}
            with patch.object(Path, "read_text", lambda p, *a, **kw: files[p.name]), patch.object(f.Image, "open") as image:
                png = image.return_value.__enter__.return_value
                png.format, png.size = "PNG", f.SIZE[:2]
                args = (Path("sample"), "light-glass-scroll", steps, hold, 30, distance, events)
                self.assertEqual(len(f.validate_case(*args)), 6)
                files["trace.tsv"] = "\n".join(r for r in trace if not r.startswith("event\t17\t"))
                with self.assertRaises(ValueError):
                    f.validate_case(*args)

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

    def test_path_reference_requires_a_seed_digest(self):
        manifest = dict(engine="compose", action="touch-paths", fps=60, size=list(f.SIZE[:2]),
                        density=f.SIZE[2], revision=f.capture.REVISION, harness=f.capture.FINGERPRINT.hexdigest(),
                        driver="d"*64, sha256={"cases.tsv": "a"*64})

        def read(path, *args):
            return json.dumps(manifest) if path.name == "manifest.json" else "brake\tdark\tdocked\t18\t0\t60\t192"

        with (patch.object(Path, "read_text", read), patch.object(f.capture, "digest", return_value="d"*64),
              patch.object(f, "validate", return_value=manifest["sha256"])):
            with self.assertRaises(ValueError):
                f.reference(Path("paths"))
            for bad in (None, 1, "", "a"*63, "g"*64):
                manifest["seed"] = bad
                with self.subTest(seed=bad), self.assertRaises(ValueError):
                    f.reference(Path("paths"))
            manifest["seed"] = "a"*64
            self.assertEqual(f.reference(Path("paths"))[1:], ("dark", "docked", 60, True))

    def test_path_prefix_compares_input_not_capture_stages(self):
        samples = "event\t4\t66\tPress\t360.0\t703.35\t0.0\t0.0\nevent\t16\t266\tMove\t360.0\t595.35\t0.0\t0.0\n"
        with patch.object(Path, "read_text", side_effect=[
                samples+"capture\t16\t266666667\tlastmove", samples+"event\t17\t283\tMove",
                samples.replace("595.35", "595.3505")]):
            original = f.prefix_events(Path("steady"))
            self.assertEqual(f.prefix_events(Path("turn")), original)
            self.assertNotEqual(f.prefix_events(Path("changed")), original)

    def test_replay_cannot_rebind_changed_manifest(self):
        spec = ({"sha256": {}}, "dark", "docked", 60, True)
        with (patch.object(f, "reference", return_value=spec), patch.object(f, "validate", return_value={}),
              patch.object(f.capture, "digest", side_effect=["before", "exe", "exe", "after"]),
              patch.object(f.capture, "run"), patch.object(f, "TemporaryDirectory") as tmp,
              patch.object(f, "compare_case"), patch.object(f, "write_json") as write):
            tmp.return_value.__enter__.return_value = "temp"
            with self.assertRaisesRegex(ValueError, "changed during replay"):
                f.replay_cases(Path("paths"), Path("exe"), Path("output"))
            write.assert_not_called()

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
