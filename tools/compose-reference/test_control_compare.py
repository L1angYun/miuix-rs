# SPDX-License-Identifier: GPL-3.0-only
"""Offline tests for the control replay image and region contract."""
import base64
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

from PIL import Image

from control_compare import evaluate


class ControlCompareTest(unittest.TestCase):
    def setUp(self):
        folder = TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        self.compose, self.rust = self.root / "compose", self.root / "rust"
        self.compose.mkdir()
        self.rust.mkdir()
        self.name = "light-switch-before"
        self.path = self.name + ".png"
        self.regions = {self.name: [1, 2, 3, 4]}
        self.html = self.root / "report" / "controls.html"

    def test_exact_rgb_counts_half_open_crop_and_original_images(self):
        a = Image.new("RGB", (720, 1563))
        b = Image.new("RGBA", a.size, (0, 0, 0, 255))
        a.putpixel((1, 2), (255, 2, 1))
        b.putpixel((2, 3), (0, 128, 0, 255))
        b.putpixel((3, 2), (1, 0, 0, 255))
        b.putpixel((1, 4), (0, 0, 2, 255))
        a.save(self.compose / self.path)
        b.save(self.rust / self.path)
        other = "dark-switch-after"
        self.regions[other] = [719, 1562, 720, 1563]
        a.save(self.compose / (other + ".png"))
        alpha = a.convert("RGBA")
        alpha.putalpha(127)
        alpha.save(self.rust / (other + ".png"))
        data = evaluate(self.compose, self.rust, self.regions, self.html)
        self.assertEqual(json.loads(json.dumps(data, allow_nan=False)), data)
        first, second = data["items"]
        self.assertEqual([first["name"], second["name"]], list(self.regions))
        self.assertEqual(first["mae"], 389 / (720 * 1563 * 3))
        self.assertEqual(first["region"], [1, 2, 3, 4])
        self.assertEqual(first["regionMae"], 386 / 12)
        self.assertEqual((first["changedPixels"], first["regionChangedPixels"]), (4, 2))
        self.assertEqual((first["maxDelta"], first["maxAt"]), (255, [1, 2]))
        self.assertEqual((second["mae"], second["regionMae"], second["changedPixels"]), (0, 0, 0))
        self.assertNotIn("a", first)
        view = self.html.read_text(encoding="utf-8")
        payload = json.loads(view.split("const items=", 1)[1].split(";\nconst $", 1)[0])
        for row, scores in zip(payload, data["items"], strict=True):
            for key, directory in (("a", self.compose), ("b", self.rust)):
                encoded = row.pop(key).removeprefix("data:image/png;base64,")
                self.assertEqual(base64.b64decode(encoded), (directory / (scores["name"] + ".png")).read_bytes())
            self.assertEqual(row, scores)

    def test_region_activity_separates_opposite_changes_and_silent_replay(self):
        # The unsigned difference between engines is identical at both
        # endpoints even though the pixels move in opposite directions.
        regions = {}
        for stage, left, right in (("settled", 255, 0), ("idle", 0, 255), ("middle", 1, 255)):
            stem = "light-picker-drag-" + stage
            regions[stem] = [1, 2, 3, 4]
            for folder, value in ((self.compose, left), (self.rust, right)):
                image = Image.new("RGB", (720, 1563))
                image.putpixel((1, 2), (value, 0, 0))
                image.putpixel((3, 2), (0, value, 0))
                image.save(folder / (stem + ".png"))
        report = evaluate(self.compose, self.rust, regions)
        settled, idle, middle = report["items"]
        self.assertEqual(settled["regionMae"], idle["regionMae"])
        self.assertEqual(settled["regionFromIdle"], {
            "composeChangedPixels": 1, "rustChangedPixels": 1, "mae": 510 / 12, "maxDelta": 510,
        })
        self.assertNotIn("regionFromIdle", idle)
        self.assertEqual(middle["regionFromIdle"], {
            "composeChangedPixels": 1, "rustChangedPixels": 0, "mae": 1 / 12, "maxDelta": 1,
        })

    def test_same_source_does_not_count_as_a_matching_replay(self):
        original = self.compose / self.path
        Image.new("RGB", (720, 1563)).save(original)
        with self.assertRaisesRegex(ValueError, "separate"):
            evaluate(self.compose, self.compose, self.regions)
        (self.rust / self.path).hardlink_to(original)
        with self.assertRaisesRegex(ValueError, "same PNG"):
            evaluate(self.compose, self.rust, self.regions)

    def test_mapping_rejects_missing_and_extra_png_on_either_side(self):
        for directory in (self.compose, self.rust):
            (directory / self.path).touch()
        for directory in (self.compose, self.rust):
            extra = directory / "stale.PNG"
            extra.touch()
            with self.assertRaisesRegex(ValueError, "unexpected PNGs"):
                evaluate(self.compose, self.rust, self.regions)
            extra.unlink()
        (self.compose / self.path).unlink()
        with self.assertRaisesRegex(ValueError, "Missing"):
            evaluate(self.compose, self.rust, self.regions)

    def test_invalid_stems_and_rectangles(self):
        for regions in ({}, {"": [0, 0, 1, 1]}, {self.path: [0, 0, 1, 1]}, {"../a": [0, 0, 1, 1]}):
            with self.subTest(regions=regions), self.assertRaisesRegex(ValueError, "mapping|stem"):
                evaluate(self.compose, self.rust, regions)
        for bounds in ([0, 0, 1], [0, 0, 0, 1], [1, 2, 3, 1], [-1, 0, 1, 1],
                       [0, 0, 721, 1563], [0, 0, 720, 1564], [0, 0, 1.5, 2], [False, 0, 1, 2]):
            with self.subTest(bounds=bounds), self.assertRaisesRegex(ValueError, "region"):
                evaluate(self.compose, self.rust, {self.name: bounds})

    def test_invalid_png_does_not_replace_report(self):
        Image.new("RGB", (720, 1563)).save(self.compose / self.path)
        self.html.parent.mkdir()
        self.html.write_text("previous", encoding="utf-8")
        path = self.rust / self.path
        for fmt, mode, width in (("JPEG", "RGB", 720), ("PNG", "L", 720), ("PNG", "RGB", 721)):
            Image.new(mode, (width, 1563)).save(path, format=fmt)
            with self.subTest(fmt=fmt, mode=mode, width=width), self.assertRaisesRegex(ValueError, "PNG"):
                evaluate(self.compose, self.rust, self.regions, self.html)
        valid = (self.compose / self.path).read_bytes()
        for corrupt in (valid[:100], valid[:-1], valid + valid, valid[:50] + b"bad" + valid[53:]):
            path.write_bytes(corrupt)
            with self.assertRaisesRegex(ValueError, "PNG"):
                evaluate(self.compose, self.rust, self.regions, self.html)
        self.assertEqual(self.html.read_text(encoding="utf-8"), "previous")


if __name__ == "__main__":
    unittest.main()
