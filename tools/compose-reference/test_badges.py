# SPDX-License-Identifier: GPL-3.0-only
import csv
import tempfile
import unittest
from pathlib import Path

import badges
import glass_badges as glass


class Badges(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.path = Path(folder.name) / "badges.tsv"
        self.fields = ["density", "fontScale", "label", *badges.SIZE, *badges.PLACEMENT,
                       *badges.INK, "lines", "outsidePx", "fontPx", "maskA8"]
        self.rows = [[d, s, label, 2, 1, 20, 0, -1, 0, 0, 1, 0, 2, 1, 1, 1, 0, 12, "00ff"]
                     for d, s, label in sorted(badges.KEYS)]

    def write(self):
        with self.path.open("w", newline="", encoding="utf-8-sig") as out:
            csv.writer(out, delimiter="\t").writerows([self.fields, *self.rows])

    def test_geometry_and_glyphs_are_independent(self):
        self.write()
        expected, actual = badges.read(self.path), badges.read(self.path)
        self.assertEqual(badges.compare(expected, actual)["identical"], 45)
        actual[1.0, 2., "88"]["freeXPx"] = "3"
        actual[2., 1., "1"]["maskA8"] = "01ff"
        actual[1.75, 1.2, "0"]["inkLeftPx"] = "0"
        report = badges.compare(expected, actual)
        self.assertEqual(report["geometry"], 44)
        self.assertEqual(report["ink"], 44)
        self.assertEqual(report["masks"], 44)
        self.assertEqual(report["identical"], 42)

    def test_missing_duplicate_and_unexpected_labels_fail(self):
        tail = self.rows.pop()
        for extra in ([], [self.rows[0]], [[*tail[:2], "unseen", *tail[3:]]]):
            with self.subTest(extra=extra):
                original = self.rows.copy()
                self.rows.extend(extra)
                self.write()
                with self.assertRaises(ValueError):
                    badges.read(self.path)
                self.rows = original

    def test_mask_has_exactly_one_byte_per_pixel(self):
        for mask in ("00", "ffff00", "0000/0000", "xxff", "  ff"):
            self.rows[0][-1] = mask
            self.write()
            with self.assertRaises(ValueError):
                badges.read(self.path)

    def test_glass_keeps_rtl_and_ltr_complete(self):
        cases = [(*case, 220, 54, 12, 0, 28, 16) for case in glass.CASES]
        for data, valid in ((cases, True), (cases[:-1], False), (cases + cases[:1], False)):
            with self.path.open("w", newline="", encoding="utf-8") as out:
                csv.writer(out, delimiter="\t").writerows([glass.KEY + glass.FIELDS, *data])
            if valid:
                self.assertEqual(len(glass.load(self.path)), 36)
            else:
                with self.assertRaises(ValueError):
                    glass.load(self.path)
