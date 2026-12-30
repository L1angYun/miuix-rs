# SPDX-License-Identifier: GPL-3.0-only
"""Small switch scanner and recording-contract tests. No desktop process."""
from pathlib import Path
import unittest
from unittest.mock import patch

import numpy as np

import switch_readback as switch


def strip():
    rgb = np.zeros((843, 154, 3), dtype=np.uint8)
    rgb[772, 92] = (47, 119, 235)
    return rgb


class SwitchReadbackTests(unittest.TestCase):
    def test_diameter_in_physical_pixels_and_separate_track_sample(self):
        for length in (29, 30, 35, 42, 43):
            rgb = strip()
            rgb[794, 56:56+length] = (255, 250, 252)
            center = 56 + length / 2 if 30 <= length <= 42 else None
            self.assertEqual(switch.sample(rgb), (center, "2F77EB"))
        rgb[794, 63] = (255, 249, 255)
        self.assertIsNone(switch.sample(rgb)[0])  # total width is 42 but the run is split

    def test_two_unknowns_never_match_and_do_not_hide_the_region_error(self):
        empty = strip()
        valid = empty.copy()
        valid[794, 56:91] = 255
        mae = (35 * 255) / (124 * 98)
        rows = [switch.pair("a", 1, empty, empty, 0),
                switch.pair("b", 2, empty, valid, mae),
                switch.pair("c", 3, valid, valid, 0)]
        self.assertEqual(switch.summarize(rows), dict(
            total=3, paired=1, unresolved=["a", "b"], xMatches=1, trackMatches=1, maxDx=None))
        self.assertGreater(rows[1]["regionMae"], 0)
        with self.assertRaisesRegex(ValueError, "score"):
            switch.pair("a", 1, empty, valid, 0)

    def test_displacement_is_measured_even_with_identical_track_rgb(self):
        a, b = strip(), strip()
        a[794, 56:91], b[794, 62:97] = 255, 255
        row = switch.pair("test", 27, a, b, (12 * 255) / (124 * 98))
        stats = switch.summarize([row])
        self.assertEqual((stats["xMatches"], stats["maxDx"], stats["trackMatches"]), (0, 6, 1))
        self.assertIn("test\t27\t73.5\t2F77EB\t79.5\t2F77EB\t", switch.table([row]))

    def test_complete_suite_and_identifiers_are_required(self):
        _, regions, frames = switch.controls.batch(switch.controls.BOUNDARIES)
        meta = dict(reference="a" * 64, rust="b" * 64)
        items = [dict(name=n, region=area, regionMae=0) for n, area in regions.items()]
        report = dict(**meta, frames=frames, scoreTools=switch.controls.SCORE_TOOLS, items=items)
        self.assertEqual(len(switch.check_items(report, meta, regions, frames)), 76)
        name = "light-switch-back19-early"
        for change in (dict(rust="c" * 64), dict(reference="d" * 64), dict(scoreTools={}),
                       dict(frames={**frames, name: 28}), dict(items=items[:-1]),
                       dict(items=items[:-1] + items[:1]),
                       dict(items=[dict(items[0], regionMae=float("nan")), *items[1:]])):
            with self.subTest(key=next(iter(change))), self.assertRaises(ValueError):
                switch.check_items({**report, **change}, meta, regions, frames)

    def test_png_bytes_and_duplicate_json_keys_are_checked(self):
        with patch.object(switch, "read_frame", return_value=(strip(), b"new")):
            with self.assertRaisesRegex(ValueError, "Image changed"):
                switch.checked_image(Path("."), "test.png", {"test.png": "0" * 64})
        with self.assertRaisesRegex(ValueError, "Duplicate"):
            switch.unique([("rust", "a"), ("rust", "b")])


if __name__ == "__main__":
    unittest.main()
