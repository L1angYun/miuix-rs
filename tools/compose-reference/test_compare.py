# SPDX-License-Identifier: GPL-3.0-only
"""Offline tests. No Kotlin build, display or GPU is needed."""
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

from PIL import Image

from capture import CASES, REVISION, record
from compare import check_pair, load_manifest, measure, read, region


class CompareTest(unittest.TestCase):
    def setUp(self):
        tmp = TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.path = Path(tmp.name)

    def draw(self):
        for mode in ("light", "dark"):
            for key in CASES:
                Image.new("RGB", (3, 2), (0, 1, 255)).save(self.path / f"{mode}{key}.png")

    def test_mismatched_captures_are_rejected(self):
        info = dict(width=720, height=1563, density=1.75, frame=5)
        for field in info:
            with self.subTest(field=field), self.assertRaisesRegex(ValueError, field):
                check_pair(info, {**info, field: info[field] + 1})

    def test_only_wide_views_replace_the_bottom_bar(self):
        for width, height, density, wide in [(720, 1563, 1.75, False), (1024, 768, 1.25, True),
                                              (600, 720, 1, False), (600, 719, 1, True),
                                              (840, 1200, 1, True)]:
            data = dict(width=width, height=height, density=density, frame=0)
            self.assertEqual(check_pair(data, data), wide)
        self.assertIsNone(region("-glass", 720, 1563, 1))
        self.assertIsNone(region("6", 720, 1563, 1.75))
        self.assertEqual(region("-docked", 720, 1563, 1.75), (0, 1460, 720, 1563))

    def test_interrupted_overwrite_invalidates_the_old_manifest(self):
        def fail():
            raise OSError("interrupted")

        record(self.path, (3, 2, 1), 0, "compose", REVISION, self.draw)
        self.assertEqual(load_manifest(self.path, "compose")["width"], 3)
        with self.assertRaises(OSError):
            record(self.path, (3, 2, 1), 1, "compose", REVISION, fail)
        self.assertFalse((self.path / "manifest.json").exists())

    def test_detects_wrong_source_and_mixed_screenshots(self):
        record(self.path, (3, 2, 1), 0, "compose", REVISION, self.draw)
        with self.assertRaises(ValueError):
            load_manifest(self.path, "rust")
        path = self.path / "manifest.json"
        data = json.loads(path.read_text(encoding="utf-8"))
        path.write_text(json.dumps({**data, "revision": "bad"}), encoding="utf-8")
        with self.assertRaises(ValueError):
            load_manifest(self.path, "compose")
        path.write_text(json.dumps(data), encoding="utf-8")
        (self.path / "dark1.png").write_bytes(b"changed")
        with self.assertRaisesRegex(ValueError, "dark1.png"):
            load_manifest(self.path, "compose")

    def test_symmetric_signed_comparison_and_strict_threshold(self):
        self.draw()
        a = read(self.path / "light1.png")
        b = a.copy()
        b[0, 0] = [16, 1, 255]
        b[1, 0] = [0, 1, 0]
        score = measure(a, b, "1", 1)
        self.assertAlmostEqual(score["percent"], 100 / 6)
        self.assertAlmostEqual(score["mae"], (255 + 16) / 18)
        self.assertEqual(score, measure(b, a, "1", 1))
        with self.assertRaises(ValueError):
            measure(a, b[:, :2], "1", 1)


if __name__ == "__main__":
    unittest.main()
