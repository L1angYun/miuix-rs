# SPDX-License-Identifier: GPL-3.0-only
import unittest

import touch_rebound as r


class Rebound(unittest.TestCase):
    def test_sweep_changes_only_the_second_press_and_stride(self):
        forward = r.plan("forward")
        reverse = r.plan("reverse")
        self.assertEqual(list(forward), list(reversed(reverse)))
        self.assertEqual(forward, reverse)
        self.assertEqual(sum(len(r.plan(k)) for k in r.SWEEPS), 140)
        for group, (distances, stride) in r.SWEEPS.items():
            for delta in distances:
                trace = r.plan(group)[f"probe{delta}"]
                self.assertEqual(trace[:r.SECOND], list(r.REDRAG[:r.SECOND]))
                self.assertEqual(trace[r.SECOND][1:], ("Press", delta))
                self.assertEqual(trace[r.SECOND + 1][2], -stride)
                self.assertEqual(trace[-1], (r.RELEASE, "Release", trace[-2][2]))

    def test_packet_bound_keeps_order(self):
        for group in r.SWEEPS:
            rows = r.index(r.plan(group), "light", "glass")
            batches = list(r.batches(rows))
            self.assertTrue(all(1 <= len(b) <= 32 for b in batches))
            self.assertEqual([row for batch in batches for row in batch], rows)
        self.assertEqual(list(map(len, r.batches(list(range(34))))), [17, 17])

    def test_same_release_and_end_are_insufficient(self):
        a = [0] * r.COUNT
        b = a.copy()
        a[r.RELEASE - 2] = -1
        b[r.RELEASE - 1] = -1
        result = r.summary([dict(compose=a, rust=b)])
        self.assertEqual(result["releaseMatches"], 1)
        self.assertEqual(result["endMatches"], 1)
        self.assertEqual(result["reboundMismatches"], 2)
        self.assertEqual(result["exactVisibleRebounds"], 0)
        self.assertEqual(result["firstMismatch"], r.RELEASE + 1)

    def test_one_sided_overshoot_and_positive_body_lag(self):
        a = [0] * r.COUNT
        b = a.copy()
        b[-4:-2] = [10, -1]
        result = r.summary([dict(compose=a, rust=b)])
        self.assertEqual(result["visibleCases"], 1)
        self.assertEqual(result["composeRebounds"], 0)
        self.assertEqual(result["rustRebounds"], 1)
        self.assertEqual(result["reboundFrames"], 1)
        self.assertEqual(result["matches"], r.COUNT - 2)

    def test_reverse_order_is_diagnostic_only(self):
        a = [0] * r.COUNT
        b, c = a.copy(), a.copy()
        b[24], c[25] = 5, 8
        result = r.report({"forward": {"x": dict(compose=a, rust=c)},
                           "reverse": {"x": dict(compose=b, rust=c)}})
        self.assertEqual(result["total"]["frames"], 2 * r.COUNT)
        self.assertEqual(result["total"]["matches"], 2 * r.COUNT - 3)
        self.assertEqual(result["order"]["variableComposeFrames"], 1)
        self.assertEqual(result["order"]["stableMismatchEitherOrder"], 1)
