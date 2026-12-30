# SPDX-License-Identifier: GPL-3.0-only
"""Read-only tests against the real Compose references. Never simulate a Rust replay."""
from contextlib import redirect_stdout
from io import StringIO
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
from tempfile import TemporaryDirectory
import unittest

import touch_gallery as gallery

REPO = Path(os.environ.get("MIUIX_REPO", Path(__file__).resolve().parents[2]))
TOOLS = REPO / "tools/compose-reference"
sys.path.insert(0, str(TOOLS))
import touch_fling as f


class TouchGalleryTest(unittest.TestCase):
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
        self.light = REPO / "target/touch26L"
        self.dark = REPO / "target/touch26D"

    def references(self):
        if not all(p.exists() for p in (self.light, self.dark)):
            self.skipTest("Requires previously captured touch26L and touch26D")
        return ["--repo", str(REPO), "--light", str(self.light), "--dark", str(self.dark)]

    def test_check_only_and_true_four_frame_schedule(self):
        with redirect_stdout(StringIO()) as out:
            gallery.main(self.references() + ["--check"])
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
