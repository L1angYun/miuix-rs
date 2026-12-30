# SPDX-License-Identifier: GPL-3.0-only
import unittest

from touch_variants import groups, profile


class Variants(unittest.TestCase):
    def test_keep_runs_intact_when_every_frame_has_a_match(self):
        result = profile([(0, 1), (1, 0)], (0, 0))
        self.assertEqual(result["matchingRuns"], [])
        self.assertEqual(result["trajectoryGroups"], [[1], [2]])
        self.assertEqual(result["unseenFrames"], [])
        self.assertEqual(result["stableMismatches"], [])
        self.assertEqual([r["frame"] for r in result["details"]], [3, 4])

    def test_stable_mismatch_and_unobserved_variable_value(self):
        result = profile([(2, 2, 3), (2, 2, 4), (2, 2, 3)], (2, 1, 5))
        self.assertEqual(result["stableFrames"], 2)
        self.assertEqual(result["variableFrames"], 1)
        self.assertEqual(result["trajectoryGroups"], [[1, 3], [2]])
        self.assertEqual(result["stableMismatches"], [4])
        self.assertEqual(result["unseenFrames"], [4, 5])

    def test_shorter_timeline_rejected(self):
        with self.assertRaises(ValueError):
            profile([(0, 1), (1,)], (0, 1))

    def test_group_entire_recording(self):
        self.assertEqual(groups([((3,), (2,)), ((3,), (1,)), ((3,), (2,))]), [[1, 3], [2]])
