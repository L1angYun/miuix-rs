# SPDX-License-Identifier: GPL-3.0-only
"""Small numerical and archive-contract checks without an application or fixtures."""
from pathlib import Path
import unittest
from unittest.mock import patch

import numpy as np

import slider_readback as slider


class ReadbackTests(unittest.TestCase):
    def test_position_and_size_vary_independently(self):
        # Synthetic strips only. The idle hint gives a count but no valid location.
        for vertical in (False, True):
            name = 'vertical-free' if vertical else 'slider'
            scene = slider.Scene(name, vertical, 26, {}, [], [], dict(idle=[0]))
            y, x = np.ogrid[:52, :1545 if vertical else 720]
            blue = np.array([28, 119, 244])
            for offset, radius in ((117.35, 15.25), (117.35, 19.65), (209.9, 15.25)):
                center = offset + (1265 if vertical else 0)
                with self.subTest(name=name, center=center, radius=radius):
                    d = np.hypot(x + .5 - center, y - 26)
                    # Opaque vertical core vs. subpixel coverage on the free track.
                    w = (d <= radius) if vertical else np.clip(radius + .5 - d, 0, 1)
                    rgb = np.rint(blue + w[..., None] * (255 - blue)).astype(np.uint8)
                    sample = (slider.additional(rgb.swapaxes(0, 1), scene) if vertical
                              else slider.horizontal(rgb, scene))
                    self.assertIsNone(sample['ambiguity'])
                    core, = sample['cores']
                    self.assertAlmostEqual(core['axis'], center, delta=.15 if vertical else .05)
                    self.assertAlmostEqual(core['radius'], radius, delta=.05)

    def test_partial_overlap_but_not_single_disk(self):
        x, y = np.arange(80) + .5, np.arange(54) + .5
        def disk(cx, radius):
            return (x-cx)**2 + (y[:, None]-27)**2 <= radius**2
        def fit(mask):
            span = mask.sum(axis=0) >= 4
            return slider.fit_pair(mask[:, span], x[span], y)
        self.assertIsNone(fit(disk(25, 19)))
        for left, right in (((25, 19), (52, 19)), ((25.35, 16.35), (50.9, 19.5))):
            pair = fit(disk(*left) | disk(*right))
            self.assertIsNotNone(pair)
            for p, (center, radius) in zip(pair, (left, right), strict=True):
                self.assertAlmostEqual(p['axis'], center, delta=.2)
                self.assertAlmostEqual(p['radius'], radius, delta=.2)

    def test_press_must_hit_both_axes_and_have_a_response(self):
        c = slider.Scene('vertical-free', True, 106, {}, [], [], {})
        initial = dict(cores=[dict(axis=1452, cross=106, radius=15)], ambiguity=None)
        self.assertEqual(slider.press_geometry(c, initial, (7, 'Press', 1452, 106)), [True])
        self.assertEqual(slider.press_geometry(c, initial, (7, 'Press', 1452, 156)), [False])
        self.assertFalse(slider.early_response(initial, initial, 0))

    def test_missing_core_keeps_region_error_and_suppresses_partial_mean(self):
        good = dict(cores=[dict(axis=20, radius=17)], ambiguity=None)
        bad = dict(cores=[], ambiguity='missing')
        a, b = np.array([0], dtype=np.uint8), np.array([255], dtype=np.uint8)
        missing = slider.compare(good, bad, a, b)
        self.assertEqual(missing['error'], 'unpaired_geometry')
        stats = slider.summary([missing, slider.compare(good, good, a, a)], True)
        self.assertEqual(stats, dict(captures=2, paired=1, regionMae=127.5))

    def test_first_handle_summary_is_distinct_from_all_visible_handles(self):
        pair = dict(center=[.1, .3], radius=[.2, .6], regionMae=.25)
        self.assertEqual(slider.summary([pair], True)['centerMaePx'], .1)
        self.assertEqual(slider.summary([pair], False)['centerMaePx'], .2)

    def test_reject_unknown_inputs_and_wrong_reference(self):
        with self.assertRaisesRegex(ValueError, 'partial'):
            slider.plan(Path('.'), {})
        a, b = Path('reference'), Path('replay')
        inputs = [({'upstream': 'd'*40}, {}, 'a'*64), ({'rust': 'b'*64, 'reference': 'c'*64}, {}, 'd'*64)]
        with (
            patch.object(slider, 'metadata', side_effect=inputs),
            patch.object(slider, 'plan', return_value=('horizontal', {}, set())),
            self.assertRaisesRegex(ValueError, 'Unpaired'),
        ):
            slider.inspect(a, [b], inventory=True)


if __name__ == '__main__':
    unittest.main()
