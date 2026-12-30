# SPDX-License-Identifier: GPL-3.0-only
"""Read-only tests against the real Compose references. Never simulate a Rust replay."""
from contextlib import redirect_stdout
from io import StringIO
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

import touch_gallery as gallery

REPO = Path(os.environ.get("MIUIX_REPO", Path(__file__).resolve().parents[2]))
TOOLS = REPO / "tools/compose-reference"
sys.path.insert(0, str(TOOLS))
import touch_fling as f


class TouchGalleryTest(unittest.TestCase):
    def test_paths_template_and_labels(self):
        page = gallery.template(TOOLS, paths=True)
        self.assertIn("首轮对照", page)
        self.assertIn("payload.seeds[mode]", page)
        self.assertIn("t.firstMismatch", page)
        self.assertNotIn("t.distance", page)
        self.assertNotIn("t.pause", page)
        self.assertEqual(gallery.schedules(f, False), f.CASES)
        self.assertEqual(len(f.CASES), 14)
        self.assertEqual([s[0] for s in gallery.schedules(f, True)], ["brake", "turn", "edge", "catch", "redrag"])
        if shutil.which("node"):
            script = "\n".join(re.findall(r"<script>(.*?)</script>", page, re.S))
            subprocess.run(["node", "--check", "-"], input=script, encoding="utf8", check=True)

    def test_paths_need_a_verified_seed(self):
        for invalid in (None, "a" * 63, "x" * 64):
            spec = ({"seed": invalid}, "light", "glass", 90, True)
            with (self.subTest(seed=invalid), patch.object(f, "reference", return_value=spec),
                  patch.object(f.capture, "digest", return_value="a" * 64),
                  self.assertRaisesRegex(ValueError, "seed")):
                gallery.reference(f, Path("paths"), "light", paths=True)

    def test_paths_check_and_first_replay(self):
        # Use the same recording and replay directories as docs/GESTURES.md.
        base = self.base
        light, dark = (base / "paths-compose" / scene for scene in self.scenes)
        a, b = (base / "paths-rust" / scene for scene in self.scenes)
        if not all((d / "manifest.json").exists() for d in (light, dark)):
            self.skipTest("Requires both Glass recordings in paths-compose")
        manifests = [json.loads((d / "manifest.json").read_text("utf8")) for d in (light, dark)]
        args = ["--repo", str(REPO), "--paths"]
        with redirect_stdout(StringIO()) as out:
            gallery.main(args + ["--light", str(light), "--dark", str(dark), "--check"])
        self.assertIn("Validated 10 Compose tracks", out.getvalue())
        with self.assertRaisesRegex(ValueError, "--paths"):
            gallery.reference(f, light, "light")
        if not all((d / "metrics.json").exists() for d in (a, b)):
            self.skipTest("Requires both Glass replays in paths-rust")
        with patch.object(gallery, "write") as write, redirect_stdout(StringIO()):
            gallery.main(args + ["--light", str(light), str(a), "--dark", str(dark), str(b),
                                 "--output", str(base / "unused.html")])
        data = write.call_args.args[2]
        self.assertEqual(data["seeds"], dict(zip(("light", "dark"), (m["seed"] for m in manifests))))
        self.assertEqual(len(data["trajectory"]["scenes"]), 10)
        self.assertEqual(len({i["name"] for i in data["items"]}), 40)
        for theme in ("light", "dark"):
            items = [i for i in data["items"] if i["mode"] == theme]
            self.assertEqual(len(items), 20)
            self.assertEqual([i["frame"] for i in items if i["key"] == "catch"], [3, 13, 21, 111])
            self.assertIn("第 17 帧按下", data["touch"][theme]["redrag"]["contacts"])
            self.assertTrue(all(i["key"] in i["label"] for i in items))
        # Compose can settle on different frames across runs. Count each pair
        # independently of the viewer, which rebuilds its rows from the TSVs.
        count = 0
        for theme, replay in zip(("light", "dark"), (a, b), strict=True):
            tracks = json.loads((replay / "metrics.json").read_text("utf8"))["cases"]
            for name, track in tracks.items():
                pairs = zip(track["compose"], track["rust"], strict=True)
                misses = [i for i, (ref, actual) in enumerate(pairs, 3) if ref != actual]
                count += len(misses)
                self.assertEqual(data["touch"][theme][name]["firstMismatch"], misses[0] if misses else None)
        self.assertEqual(data["trajectory"]["overall"]["mismatchFrames"], count)

    def test_self_contained_template(self):
        page = gallery.template(TOOLS)
        self.assertEqual(page.count("__DATA__"), 1)
        for marker in ("function connectTimeline()", "正文位移差", "function paint()", "shot.stageLabel"):
            self.assertIn(marker, page)
        for marker in ("click.html", "scroll.html", "鼠标事件", "item.percent"):
            self.assertNotIn(marker, page)
        with self.assertRaises(ValueError):
            gallery.once("a a", "a", "b")
        if shutil.which("node"):
            script = "\n".join(re.findall(r"<script>(.*?)</script>", page, re.S))
            subprocess.run(["node", "--check", "-"], input=script, encoding="utf8", check=True)

    def setUp(self):
        self.base = Path(os.environ.get("MIUIX_GESTURE_DATA", REPO / "target"))
        self.scenes = ("light-glass", "dark-glass")
        self.light, self.dark = (self.base / "touch-compose" / scene for scene in self.scenes)

    def references(self):
        if not all(p.exists() for p in (self.light, self.dark)):
            self.skipTest("Requires both Glass recordings in touch-compose")
        return ["--repo", str(REPO), "--light", str(self.light), "--dark", str(self.dark)]

    def test_check_only_and_true_four_frame_schedule(self):
        with redirect_stdout(StringIO()) as out:
            gallery.main(self.references() + ["--check"])
        with self.assertRaisesRegex(ValueError, "--paths"):
            gallery.reference(f, self.light, "light", paths=True)
        self.assertIn("Rust not checked", out.getvalue())
        for directory in (self.light, self.dark):
            tail = int((directory / "cases.tsv").read_text("utf-8-sig").splitlines()[0].split("\t")[5])
            for key, steps, pause, _ in f.CASES:
                folder = directory / key / "compose"
                rows = (folder / "trace.tsv").read_text("utf-8-sig").splitlines()
                records = (line.split("\t") for line in rows)
                captures = {r[3]: int(r[1]) for r in records if r[0] == "capture"}
                self.assertEqual(gallery.shots(steps, pause, tail), captures)
                scene = (folder / "timeline.tsv").read_text("utf-8-sig").splitlines()[1].split("\t")[0]
                travel = f.read_displacement(folder / "timeline.tsv", scene, captures["end"] - 2)
                samples = gallery.samples(folder, key, travel)
                self.assertEqual(samples[key, 3], ("Home", 0, 0))
                self.assertEqual(samples[key, captures["release"]][2], travel[captures["release"] - 3])

    def test_refuse_wrong_theme_and_missing_rust_without_writing(self):
        self.references()
        with self.assertRaisesRegex(ValueError, "Wrong theme"):
            gallery.reference(f, self.light, "dark")
        with TemporaryDirectory() as tmp:
            output = Path(tmp) / "gallery.html"
            with self.assertRaises(FileNotFoundError):
                gallery.main(["--repo", str(REPO), "--light", str(self.light), str(Path(tmp) / "missing-L"),
                              "--dark", str(self.dark), str(Path(tmp) / "missing-D"), "--output", str(output)])
            self.assertFalse(output.exists())


if __name__ == "__main__":
    unittest.main()
