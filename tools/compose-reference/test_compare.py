# SPDX-License-Identifier: GPL-3.0-only
"""Offline tests. No Kotlin build, display or GPU is needed."""
import base64
from contextlib import redirect_stdout
from io import StringIO
import json
from pathlib import Path
import re
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

from PIL import Image

from capture import CASES, DETAILS, RAIL_CASES, REVISION, ROUTES, record
from compare import check_pair, load_manifest, main, measure, read, region


class CompareTest(unittest.TestCase):
    def setUp(self):
        tmp = TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.path = Path(tmp.name)

    def draw(self, folder, cases=CASES):
        for mode in ("light", "dark"):
            for key in cases:
                Image.new("RGB", (3, 2), (0, 1, 255)).save(folder / f"{mode}{key}.png")

    def test_mismatched_captures_are_rejected(self):
        info = dict(width=720, height=1563, density=1.75, frame=5)
        for field in info:
            with self.subTest(field=field), self.assertRaisesRegex(ValueError, field):
                check_pair(info, {**info, field: info[field] + 1})
        self.assertFalse(check_pair(info, dict(info, routes=False)))
        for a, b in [(True, False), (False, True), (True, None), (False, "false"), (True, 1)]:
            with self.subTest(a=a, b=b), self.assertRaisesRegex(ValueError, "routes"):
                check_pair(dict(info, routes=a), dict(info, routes=b))
        with self.assertRaisesRegex(ValueError, "routes"):
            check_pair(info, dict(info, routes=True))

    def test_detail_pairs_keep_the_license_data_and_reject_mixed_routes(self):
        for engine, version in [("compose", REVISION), ("rust", "fixture")]:
            record(self.path / engine, (3, 2, 1), 120, engine, version,
                   lambda tmp: self.draw(tmp, DETAILS), details=True)
        html = self.path / "details.html"
        with redirect_stdout(StringIO()):
            main(["--details", "--reference", str(self.path / "compose"), "--rust",
                  str(self.path / "rust"), "--html", str(html)])
        report = html.read_text(encoding="utf-8")
        self.assertIn("-ExpansionDetail", report)
        self.assertIn("-License", report)
        self.assertIn("实际依赖", report)
        self.assertEqual(report.count("data:image/png;base64,"), 8)
        detail = load_manifest(self.path / "compose", "compose")
        for invalid in [dict(detail, details=False), dict(detail, details=1),
                        dict(detail, routes=True), dict(detail, details="true")]:
            with self.subTest(invalid=invalid), self.assertRaisesRegex(ValueError, "details|routes"):
                check_pair(detail, invalid)

    def test_only_wide_views_replace_the_bottom_bar(self):
        for width, height, density, wide in [(720, 1563, 1.75, False), (1024, 768, 1.25, True),
                                              (600, 720, 1, False), (600, 719, 1, True),
                                              (840, 1200, 1, True)]:
            data = dict(width=width, height=height, density=density, frame=0)
            self.assertEqual(check_pair(data, data), wide)
        self.assertIsNone(region("-glass", 720, 1563, 1))
        self.assertIsNone(region("6", 720, 1563, 1.75))
        self.assertEqual(region("-docked", 720, 1563, 1.75), (0, 1460, 720, 1563))
        for key in ROUTES:
            self.assertIsNone(region(key, 720, 1563, 1.75), key)

    def test_legacy_rail_defaults_to_glass_and_never_matches_original(self):
        for routes in (False, True):
            legacy = dict(width=1024, height=768, density=1.25, frame=5, routes=routes)
            glass = dict(legacy, rail="glass")
            original = dict(legacy, rail="original")
            self.assertTrue(check_pair(legacy, glass))
            self.assertTrue(check_pair(original, original))
            for left, right in [(legacy, original), (original, legacy), (original, glass)]:
                with self.subTest(routes=routes, left=left), self.assertRaisesRegex(ValueError, "rail"):
                    check_pair(left, right)
            for invalid in (None, False, 1, "docked", ["original"]):
                bad = dict(legacy, rail=invalid)
                with self.subTest(invalid=invalid), self.assertRaisesRegex(ValueError, "rail"):
                    check_pair(bad, bad)

    def test_original_rail_region_tracks_density_and_expansion(self):
        for width, height, density, pixels in [
            (1024, 768, 1.25, 100),
            (1280, 800, 1, 240),
            (1799, 1024, 1.5, 120),
            (1800, 1024, 1.5, 360),
            (1200, 840, 1.00625, 81),
        ]:
            for key in ("-home", "6", "-Dialog"):
                with self.subTest(width=width, density=density, key=key):
                    self.assertIsNone(region(key, width, height, density))
                    self.assertEqual(region(key, width, height, density, "original"), (0, 0, pixels, height))

    def test_original_rail_report_measures_only_the_left_column_and_keeps_all_pages(self):
        for routes, cases, name, width, pixels in [
            (False, RAIL_CASES, "comparison-original", 600, 80),
            (True, ROUTES, "routes-original", 1200, 240),
        ]:
            dest = self.path / name
            for engine in ("compose", "rust"):
                def draw(folder):
                    image = Image.new("RGB", (width, 4), "black")
                    if engine == "rust":
                        image.paste((60, 0, 0), (0, 0, pixels, 4))
                    for mode in ("light", "dark"):
                        for key in cases:
                            image.save(folder / f"{mode}{key}.png")

                record(dest / engine, (width, 4, 1), 5, engine,
                       REVISION if engine == "compose" else "a" * 64, draw, routes, "original")
            metrics, page = dest / "metrics.json", dest / "offline.html"
            direct = ["--reference", str(dest / "compose"), "--rust", str(dest / "rust")]
            with patch("compare.TARGET", self.path), redirect_stdout(StringIO()) as output:
                main(["--rail=original", "--json", str(metrics)] + (["--routes"] if routes else []))
                main([*direct, "--html", str(page)])
                with self.assertRaisesRegex(ValueError, "--rail=glass"):
                    main([*direct, "--rail=glass"])
            self.assertIn("Rail RGB MAE", output.getvalue())
            data = json.loads(metrics.read_text(encoding="utf-8"))
            self.assertEqual((data["wide"], data["rail"], data["railExpanded"]), (True, "original", width >= 1200))
            self.assertEqual([item["key"] for item in data["items"]], list(cases) * 2)
            if not routes:
                self.assertEqual(data["items"][0]["label"], "首页")
            html = page.read_text(encoding="utf-8")
            payload = json.loads(re.search(r"const payload\s*=\s*([^\n]+);", html)[1])
            for row in payload["items"]:
                self.assertEqual(row["bounds"], [0, 0, pixels, 4])
                self.assertEqual(row["nav"], 20)
                self.assertAlmostEqual(row["mae"], 20 * pixels / width)
                for field, engine in (("a", "compose"), ("b", "rust")):
                    path = dest / engine / (row["mode"] + row["key"] + ".png")
                    self.assertEqual(base64.b64decode(row.pop(field).split(",")[1]), path.read_bytes())
            self.assertEqual(payload, data)
            # Main captures have distinct keys. Route names are shared, so
            # their manifest flag must independently prevent mixed comparisons.
            manifest = dest / "rust" / "manifest.json"
            info = json.loads(manifest.read_text(encoding="utf-8"))
            del info["rail"]
            manifest.write_text(json.dumps(info), encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "rail" if routes else "manifest entries"):
                main(direct)

    def test_interrupted_overwrite_invalidates_the_old_manifest(self):
        def fail(folder):
            self.assertEqual(folder.parent, self.path)
            raise OSError("interrupted")

        record(self.path, (3, 2, 1), 0, "compose", REVISION, self.draw)
        self.assertEqual(load_manifest(self.path, "compose")["width"], 3)
        with self.assertRaises(OSError):
            record(self.path, (3, 2, 1), 1, "compose", REVISION, fail)
        self.assertFalse((self.path / "manifest.json").exists())

    def test_incomplete_draw_cannot_reuse_a_png_from_an_earlier_frame(self):
        for routes, cases in [(False, CASES), (True, ROUTES)]:
            dest = self.path / ("routes" if routes else "comparison")
            missing = f"dark{next(iter(cases))}.png"

            def draw(folder):
                self.draw(folder, cases)

            def incomplete(folder):
                draw(folder)
                (folder / missing).unlink()

            with self.subTest(routes=routes):
                record(dest, (3, 2, 1), 0, "compose", REVISION, draw, routes=routes)
                self.assertTrue((dest / missing).is_file())
                with self.assertRaisesRegex((FileNotFoundError, ValueError), re.escape(missing)):
                    record(dest, (3, 2, 1), 1, "compose", REVISION, incomplete, routes=routes)
                self.assertFalse((dest / "manifest.json").exists())
                self.assertTrue((dest / missing).is_file())

    def test_route_manifest_requires_every_key_in_both_themes(self):
        record(self.path, (3, 2, 1), 1, "compose", REVISION,
               lambda folder: self.draw(folder, ROUTES), routes=True)
        info = load_manifest(self.path, "compose")
        manifest = self.path / "manifest.json"
        for bad in [dict(info, routes=False), dict(info, routes="true"),
                    dict(info, sha256={**info["sha256"], "light1.png": "unrelated"})]:
            with self.assertRaises(ValueError):
                manifest.write_text(json.dumps(bad), encoding="utf-8")
                load_manifest(self.path, "compose")
        manifest.write_text(json.dumps(info), encoding="utf-8")
        (self.path / "dark-Dialog.png").unlink()
        with self.assertRaisesRegex(ValueError, "dark-Dialog.png"):
            load_manifest(self.path, "compose")

    def test_route_report_includes_all_originals_and_selects_the_manifest_type(self):
        dest = self.path / "routes"
        for engine in ("compose", "rust"):
            def draw(folder):
                for i, key in enumerate(ROUTES):
                    for mode in ("light", "dark"):
                        rgb = (i, 32 if mode == "dark" else 0, 255 if engine == "compose" else 0)
                        Image.new("RGB", (3, 2), rgb).save(folder / f"{mode}{key}.png")

            record(dest / engine, (3, 2, 1), 5, engine, REVISION if engine == "compose" else "a" * 64,
                   draw, routes=True)
        page = dest / "offline.html"
        metrics = dest / "metrics.json"
        with patch("compare.TARGET", self.path), redirect_stdout(StringIO()) as output:
            main(["--routes", "--json", str(metrics)])
            main(["--reference", str(dest / "compose"), "--rust", str(dest / "rust"),
                  "--html", str(page)])
        self.assertNotIn("Bar RGB MAE", output.getvalue())
        data = json.loads(metrics.read_text(encoding="utf-8"))
        html = page.read_text(encoding="utf-8")
        payload = json.loads(re.search(r"const payload\s*=\s*([^\n]+);", html)[1])
        self.assertTrue(data["routes"])
        self.assertEqual(len(data["items"]), 34)
        self.assertEqual([(r["mode"], r["key"], r["label"]) for r in data["items"]],
                         [(mode, key, label) for mode in ("light", "dark")
                          for key, label in ROUTES.items()])
        for item in payload["items"]:
            self.assertIsNone(item["bounds"])
            self.assertIsNone(item["nav"])
            self.assertEqual(item["mae"], 85)
            self.assertEqual(item["percent"], 100)
            file = item["mode"] + item["key"] + ".png"
            for field, engine in [("a", "compose"), ("b", "rust")]:
                png = base64.b64decode(item.pop(field).split(",")[1])
                self.assertEqual(png, (dest / engine / file).read_bytes())
        self.assertEqual(payload, data)

    def test_default_report_accepts_legacy_main_capture(self):
        dest = self.path / "comparison"
        record(dest / "compose", (3, 2, 1), 5, "compose", REVISION, self.draw)
        record(dest / "rust", (3, 2, 1), 5, "rust", "a" * 64, self.draw)
        manifest = dest / "compose" / "manifest.json"
        info = json.loads(manifest.read_text(encoding="utf-8"))
        del info["routes"]
        del info["rail"]
        manifest.write_text(json.dumps(info), encoding="utf-8")
        metrics = dest / "metrics.json"
        with patch("compare.TARGET", self.path), redirect_stdout(StringIO()) as output:
            main(["--json", str(metrics)])
            with self.assertRaisesRegex(ValueError, "routes"):
                main(["--routes", "--reference", str(dest / "compose"), "--rust", str(dest / "rust")])
        self.assertIn("Bar RGB MAE", output.getvalue())
        data = json.loads(metrics.read_text(encoding="utf-8"))
        self.assertFalse(data["routes"])
        self.assertEqual(data["rail"], "glass")
        self.assertEqual([row["key"] for row in data["items"]], list(CASES) * 2)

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
        self.draw(self.path)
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
