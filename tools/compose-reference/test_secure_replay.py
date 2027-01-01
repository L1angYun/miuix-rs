# SPDX-License-Identifier: GPL-3.0-only
"""Keyed trace checks without launching Compose, a native window or a GPU."""
import unittest

import secure_replay as s
from test_anchor_replay import log


class SecureReplay(unittest.TestCase):
    def test_each_theme_uses_its_own_measured_center_and_matching_clock(self):
        measured = s.anchors.parse(log())
        measured["dark", "Home"][-1] = (630, 390, 673, 433)
        files, regions, frames = s.batch(measured)
        self.assertEqual(len(frames), 36)
        self.assertEqual(regions.keys(), frames.keys())
        self.assertEqual(files["scenes.tsv"].splitlines(), [
            "scene\tpage\troute", "light-home-eye\t0\t-", "light-preference-eye\t0\tPreferences",
            "dark-home-eye\t0\t-", "dark-preference-eye\t0\tPreferences",
        ])
        for scene, point, bounds in [
            ("light-home-eye", (650, 410), [21, 246, 699, 457]),
            ("dark-home-eye", (651.5, 411.5), [21, 246, 699, 457]),
            ("light-preference-eye", (650, 941), [21, 892, 699, 1186]),
            ("dark-preference-eye", (650, 941), [21, 892, 699, 1186]),
        ]:
            inputs = []
            for line in files[scene + ".tsv"].splitlines():
                row = line.split("\t")
                frame = int(row[1])
                ns = s.controls.nanos(frame)
                if row[0] == "event":
                    self.assertEqual(int(row[2]), ns // 1_000_000)
                    self.assertEqual(tuple(map(float, row[4:6])), point)
                    inputs.append((frame, row[3]))
                else:
                    self.assertEqual(int(row[2]), ns)
                    self.assertEqual(frames[scene + "-" + row[3]], frame)
                    self.assertEqual(regions[scene + "-" + row[3]], bounds)
            self.assertEqual(inputs, [(54, "Move"), (55, "Press"), (57, "Release"),
                                      (106, "Move"), (107, "Press"), (109, "Release")])
            self.assertEqual([frames[scene + "-" + stage] for stage in ("idle", "shown", "restored")],
                             [53, 105, 157])

    def test_overlapping_secure_rows_are_rejected(self):
        measured = s.anchors.parse(log())
        measured["light", "Home"][0] = (21, 246, 699, 363)
        with self.assertRaisesRegex(ValueError, "field order"):
            s.batch(measured)


if __name__ == "__main__":
    unittest.main()
