# SPDX-License-Identifier: GPL-3.0-only
"""Check static difference reports against direct per-pixel calculations."""
import base64
from contextlib import redirect_stdout
from io import StringIO
import json
from pathlib import Path
import re
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

import numpy as np
from PIL import Image

import capture
import compare


def scalar(a, b, bounds):
    """Independent reference with absolute, zero-based, half-open coordinates."""
    x0, y0, x1, y1 = bounds
    area = (x1 - x0) * (y1 - y0)
    changed, high = [], []
    total, peak, location, rgb = 0, 0, None, None
    for y in range(y0, y1):
        for x in range(x0, x1):
            delta = [abs(int(left) - int(right)) for left, right in zip(a[y, x], b[y, x])]
            total += sum(delta)
            if max(delta):
                changed.append((x, y))
            if max(delta) > 16:
                high.append((x, y))
            if max(delta) > peak:
                peak, location, rgb = max(delta), [x, y], delta

    def box(points):
        if not points:
            return None
        xx, yy = zip(*points)
        return [min(xx), min(yy), max(xx) + 1, max(yy) + 1]

    return dict(mae=total / (3 * area), changedPixels=len(changed), changedPercent=100 * (len(changed) / area),
                over16Pixels=len(high), percent=100 * (len(high) / area), changedBounds=box(changed),
                over16Bounds=box(high), maxDelta=peak, maxAt=location, maxRGB=rgb)


class DiffRegionsTest(unittest.TestCase):
    def test_odd_dimensions_and_noncontiguous_inputs_match_every_scalar_statistic(self):
        rng = np.random.default_rng(13)
        a, b = [rng.integers(0, 256, (19, 74, 3), dtype=np.uint8)[:, ::2] for _ in range(2)]
        a[:3, 2:10] = b[:3, 2:10]
        before = a.copy(), b.copy()
        report = compare.measure(a, b, "1", 1.25, localize=True)
        self.assertEqual(report, compare.measure(b, a, "1", 1.25, localize=True))
        d = report.pop("difference")
        self.assertEqual(report, compare.measure(a, b, "1", 1.25))
        expected = scalar(a, b, [0, 0, 37, 19])
        self.assertEqual(report["mae"], expected.pop("mae"))
        self.assertEqual({k: d[k] for k in expected}, expected)
        self.assertTrue(d["regions"])
        for tile in d["regions"]:
            self.assertEqual(tile, {"bounds": tile["bounds"], **scalar(a, b, tile["bounds"])})
        for src, saved in zip((a, b), before):
            np.testing.assert_array_equal(src, saved)

    def test_exact_match_has_no_misleading_peak_or_region(self):
        for shape in [(1, 1, 3), (19, 1, 3), (1, 50, 3)]:
            a = np.full(shape, 128, dtype=np.uint8)
            d = compare.measure(a, a, "-Dialog", 1, localize=True)["difference"]
            self.assertEqual(d["regions"], [])
            self.assertEqual(d["maxDelta"], 0)
            for field in ("maxAt", "maxRGB", "changedBounds", "over16Bounds"):
                self.assertIsNone(d[field])
            for field in ("changedPixels", "changedPercent", "over16Pixels", "percent"):
                self.assertEqual(d[field], 0)
        with self.assertRaisesRegex(ValueError, "nonempty RGB"):
            compare.measure(a[:, :0], a[:, :0], "1", 1, localize=True)

    def test_maximum_is_row_major_and_threshold_is_strict_per_pixel(self):
        a = np.zeros((7, 9, 3), dtype=np.uint8)
        b = a.copy()
        b[1, 7] = (16, 16, 16)
        b[5, 1] = (16, 0, 0)
        d = compare.measure(a, b, "1", 1, localize=True)["difference"]
        self.assertEqual(d["changedPixels"], 2)
        self.assertEqual(d["changedBounds"], [1, 1, 8, 6])
        self.assertEqual(d["maxAt"], [7, 1])
        self.assertEqual(d["maxRGB"], [16, 16, 16])
        self.assertIsNone(d["over16Bounds"])
        b[6, 8] = (255, 17, 255)
        d = compare.measure(a, b, "1", 1, localize=True)["difference"]
        self.assertEqual(d["over16Pixels"], 1)
        self.assertEqual(d["over16Bounds"], [8, 6, 9, 7])
        self.assertEqual(d["maxAt"], [8, 6])
        self.assertEqual(d["maxDelta"], 255)

    def test_isolated_peak_is_kept_even_outside_the_highest_mae_tiles(self):
        a = np.zeros((48, 48, 3), dtype=np.uint8)
        b = a.copy()
        b[:4, :] = 64
        b[-1, -1, 1] = 255
        tiles = compare.measure(a, b, "-Dialog", 1, localize=True)["difference"]["regions"]
        self.assertEqual([r["bounds"] for r in tiles[:5]], [[x, 0, x + 4, 4] for x in range(0, 20, 4)])
        self.assertEqual(tiles[-1]["bounds"], [44, 44, 48, 48])
        self.assertEqual(tiles[-1]["maxAt"], [47, 47])
        self.assertEqual(tiles[-1]["mae"], 255 / 48)

    def test_static_json_console_and_embedded_viewer_use_the_same_images(self):
        with TemporaryDirectory() as directory:
            dest = Path(directory) / "comparison"
            for engine in ("compose", "rust"):
                def render(folder):
                    image = Image.new("RGB", (31, 17), (3, 4, 5))
                    if engine == "rust":
                        image.putpixel((30, 16), (20, 4, 5))
                    for mode in ("light", "dark"):
                        for key in capture.CASES:
                            image.save(folder / (mode + key + ".png"))

                capture.record(dest / engine, (31, 17, 1), 5, engine,
                               capture.REVISION if engine == "compose" else "b" * 64, render)
            page, metrics = dest / "offline.html", dest / "metrics.json"
            with patch.object(compare, "TARGET", dest.parent), patch.object(compare, "read", wraps=compare.read) as read, \
                    redirect_stdout(StringIO()) as output:
                compare.main(["--json", str(metrics), "--html", str(page)])
            self.assertIn("17 (30, 16)", output.getvalue())
            self.assertEqual(read.call_count, 4 * len(capture.CASES))
            data = json.loads(metrics.read_text(encoding="utf-8"))
            html = page.read_text(encoding="utf-8")
            self.assertIn("差异定位", html)
            self.assertNotIn("<script src=", html)
            payload = json.loads(re.search(r"const payload\s*=\s*([^\n]+);", html)[1])
            for item in payload["items"]:
                self.assertEqual(item["difference"]["maxAt"], [30, 16])
                for tag, engine in [("a", "compose"), ("b", "rust")]:
                    png = dest / engine / (item["mode"] + item["key"] + ".png")
                    self.assertEqual(base64.b64decode(item.pop(tag).split(",")[1]), png.read_bytes())
            self.assertEqual(payload, data)


if __name__ == "__main__":
    unittest.main()
