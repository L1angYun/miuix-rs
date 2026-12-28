# SPDX-License-Identifier: GPL-3.0-only
"""Offline trajectory checks, using the same small synthetic scenes as the strict CLI."""
import json
import unittest
from contextlib import redirect_stderr, redirect_stdout
from io import StringIO
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

import gesture_variants as variants
import gestures as g
from test_gestures import png, script, timeline_text


class GestureVariantsTest(unittest.TestCase):
    def setUp(self):
        self.light, self.dark = "light-original-scroll", "dark-glass-scroll"
        scenes = {name: g.SCENES[name] for name in (self.light, self.dark)}
        subset = patch.object(g, "SCENES", scenes)
        subset.start()
        self.addCleanup(subset.stop)
        work = TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.root = Path(work.name)
        self.first, self.rust, self.other = (self.root / name for name in ("compose", "rust", "other"))
        image = png("white")

        def draw(folder):
            (folder / "timer.txt").write_text("press=100 timeout=500 fired=600 withTimeoutAt=500\n")
            (folder / g.TIMELINE).write_text(timeline_text(True))
            for scene in scenes:
                (folder / (scene + ".tsv")).write_text(script("scroll"))
            for name, *_ in g.samples():
                (folder / (name + ".png")).write_bytes(image)

        self.reference = g.record(self.first, "compose", g.REVISION, draw, require_timeline=True)
        self.other.mkdir()
        draw(self.other)

    def replay(self, timeline):
        def draw(folder):
            (folder / g.TIMELINE).write_text(timeline)
            log = ["name\tframe\tpage\tposition"]
            for name, *_, frame in g.samples():
                log.append(f"{name}\t{frame}\tHome\t0")
                filename = name + ".png"
                (folder / filename).write_bytes((self.first / filename).read_bytes())
            (folder / "frames.tsv").write_text("\n".join(log) + "\n")
        g.record(self.rust, "rust", "a" * 64, draw, self.reference)

    def test_framewise_candidates_cannot_create_a_matching_trajectory(self):
        other = timeline_text(True).replace(f"{self.light}\t5\tHome\t0\t260", f"{self.light}\t5\tHome\t0\t259")
        other = other.replace(f"{self.light}\t6\tHome\t0\t260", f"{self.light}\t6\tHome\t0\t258")
        (self.other / g.TIMELINE).write_text(other)
        self.replay(timeline_text(False).replace(f"{self.light}\t5\tHome\t0.0\t268", f"{self.light}\t5\tHome\t0.0\t267"))
        data = variants.compare(self.root, [self.other])
        self.assertEqual(data["observed"], data["eligible"])
        scene = data["eligible"]["scenes"][self.light]
        self.assertEqual((scene["stableFrames"], scene["variableFrames"]), (121, 2))
        self.assertEqual(scene["unseenFrames"], [])
        self.assertEqual(scene["matchingRuns"], [])
        self.assertEqual([d["frame"] for d in scene["details"]], [5, 6])
        self.assertEqual([candidate["value"][2] for candidate in scene["details"][1]["candidates"]], [100, 102])
        self.assertEqual([r["scroll"]["mismatches"][0]["frame"] for r in data["runs"]], [5, 6])

    def test_independent_scene_matches_do_not_imply_one_matching_run_or_change_strict_exit(self):
        (self.other / g.TIMELINE).write_text(timeline_text(True).replace("\t5\tHome\t0\t260", "\t5\tHome\t0\t259"))
        self.replay(timeline_text(False).replace(f"{self.dark}\t5\tHome\t0.0\t268", f"{self.dark}\t5\tHome\t0.0\t267"))
        args = ["--output", str(self.root), "--repeat", str(self.other)]
        (self.root / "metrics.json").write_text("unchanged")
        with redirect_stdout(StringIO()) as out:
            self.assertEqual(variants.main(args), 1)
        self.assertIn("2/2 whole-scene matches", out.getvalue())
        data = json.loads((self.root / "gesture-variants.json").read_text(encoding="utf-8"))
        self.assertEqual((self.root / "metrics.json").read_text(), "unchanged")
        self.assertEqual(data["eligible"]["matchingRuns"], [])
        self.assertEqual(data["eligible"]["scenes"][self.light]["matchingRuns"], [1])
        self.assertEqual(data["eligible"]["scenes"][self.dark]["matchingRuns"], [2])
        self.assertEqual(len(data["strictFirst"]["mismatches"]), 1)
        for output in [self.root / "metrics.json", self.first / "other.json", self.other / "other.json"]:
            with redirect_stderr(StringIO()), self.assertRaises(SystemExit):
                variants.main([*args, "--json", str(output)])

    def test_preserves_but_does_not_accept_a_stalled_reference(self):
        path = self.other / (self.light + ".tsv")
        path.write_text(path.read_text().replace("125\tnull\tRect.fromLTRB(49.0, 360.0, 270.0, 392.0)",
                                                 "125\tnull\tRect.fromLTRB(49.0, 260.0, 270.0, 292.0)"))
        (self.other / g.TIMELINE).write_text(timeline_text(True).replace(
            f"{self.light}\t125\tHome\t0\t360", f"{self.light}\t125\tHome\t0\t260"))
        filename = self.light + "-restored.png"
        (self.other / filename).write_bytes(png("gray"))
        self.replay(timeline_text(False).replace(
            f"{self.light}\t125\tHome\t0.0\t368", f"{self.light}\t125\tHome\t0.0\t268"))
        data = variants.compare(self.root, [self.other])
        self.assertEqual(data["runs"][1]["changedPNGs"], [filename])
        self.assertEqual(data["runs"][1]["ineligibleScenes"], {self.light: "No reverse body movement"})
        self.assertEqual(data["observed"]["matchingRuns"], [2])
        self.assertEqual(data["eligible"]["matchingRuns"], [])
        self.assertEqual(data["eligible"]["stableMismatches"], 1)
        self.assertEqual(data["eligible"]["scenes"][self.light]["unseenFrames"], [125])

    def test_same_data_in_distinct_folders_matches_but_changed_inputs_fail(self):
        self.replay(timeline_text(False))
        with self.assertRaisesRegex(ValueError, "distinct"):
            variants.compare(self.root, [self.other, self.other])
        data = variants.compare(self.root, [self.other])
        self.assertEqual(data["eligible"]["matchingRuns"], [1, 2])
        self.assertEqual(data["eligible"]["stableFrames"], 246)
        for name, old, new in [
            ("timer.txt", "fired=600", "fired=601"),
            (self.light + ".tsv", "432.00003", "432.00004"),
            (g.TIMELINE, "bodyTopPx", "other"),
            (g.TIMELINE, f"{self.light}\t5\tHome\t0\t260\n", ""),
            (g.TIMELINE, f"{self.light}\t5", f"{self.dark}\t5"),
            (g.TIMELINE, "\t5\tHome\t0\t260", "\t5\tHome\t0\tNaN"),
            (g.TIMELINE, "\t9\tHome\t0\t260", "\t9\tHome\t0\t261"),
        ]:
            path = self.other / name
            original = path.read_text()
            with self.subTest(name=name, old=old):
                self.assertIn(old, original)
                path.write_text(original.replace(old, new, 1))
                with self.assertRaises(ValueError):
                    variants.compare(self.root, [self.other])
                path.write_text(original)
        image = self.other / (self.light + "-idle.png")
        image.write_bytes(png("white", (1, 1)))
        with self.assertRaisesRegex(ValueError, "dimensions"):
            variants.compare(self.root, [self.other])
        image.unlink()
        with self.assertRaisesRegex(ValueError, "missing"):
            variants.compare(self.root, [self.other])


if __name__ == "__main__":
    unittest.main()
