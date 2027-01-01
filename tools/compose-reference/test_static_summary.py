# SPDX-License-Identifier: GPL-3.0-only
"""Offline integration with the real capture manifests and compare.py metrics."""
from contextlib import redirect_stdout
from io import StringIO
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

from PIL import Image

from capture import REVISION, digest, record
import compare
import static_summary as summary


class StaticSuiteTest(unittest.TestCase):
    def test_documented_samples_and_areas(self):
        self.assertEqual(len(summary.GROUPS), 12)
        for skip, expected in zip(summary.SCOPES.values(), [
                (274, 233380752), (260, 219589584), (248, 208049136)], strict=True):
            areas = [c["width"] * c["height"] for c in summary.GROUPS.values()
                     for _, key in summary.scenes(c) if key not in skip]
            self.assertEqual((len(areas), sum(areas)), expected)

    def test_navigation_regressions_are_independent_of_whole_image(self):
        row = dict(group="railMedium", mode="dark", key="1", mae=.5, nav=.15)
        after = dict(row, mae=.4, nav=.20)
        self.assertEqual(summary.compare_rows([row], [after], "mae")["improved"], 1)
        self.assertEqual(summary.compare_rows([row], [after], "nav")["regressed"], 1)
        for wrong in (dict(after, group="railWide"), dict(after, nav=None)):
            with self.assertRaisesRegex(ValueError, "不匹配"):
                summary.compare_rows([row], [wrong], "nav")


class StaticSummaryTest(unittest.TestCase):
    def setUp(self):
        tmp = TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        groups = {"main": summary.group(3, 2, 1), "details": summary.group(4, 2, 1, details=True, frame=120)}
        replace = patch.object(summary, "GROUPS", groups)
        replace.start()
        self.addCleanup(replace.stop)
        self.make_release("base32", "a", {"light-glass": 18})
        self.metrics = self.root / "main/metricsbase32.json"
        self.port = self.root / "main/rustbase32"

    def make_release(self, name, sha, errors, root=None):
        for label, c in summary.GROUPS.items():
            folder = (root or self.root) / label
            size = (c["width"], c["height"], c["density"])
            ref, port = folder / "compose", folder / f"rust{name}"

            def draw(path, changes):
                for mode, key in summary.scenes(c):
                    image = Image.new("RGB", size[:2], "black")
                    image.putpixel((0, 0), (changes.get(mode + key, 0), 0, 0))
                    image.save(path / f"{mode}{key}.png")

            if not ref.exists():
                record(ref, size, c["frame"], "compose", REVISION, lambda p: draw(p, {}), details=c["details"])
            record(port, size, c["frame"], "rust", sha * 64, lambda p: draw(p, errors), details=c["details"])
            with redirect_stdout(StringIO()):
                compare.main(["--reference", str(ref), "--rust", str(port),
                              "--json", str(folder / f"metrics{name}.json")])

    def test_multiple_roots_order_and_historical_baseline(self):
        archive = self.root / "archive"
        self.make_release("33b", "b", {"dark-License": 16}, archive)
        self.make_release("34a", "c", {"dark-License": 16, "light-glass": 6})
        data = summary.load(self.metrics)
        data["items"].reverse()
        self.metrics.write_text(json.dumps(data), encoding="utf-8")
        specs = ["--root", str(self.root), "base32", f"33b={archive}", "34a"]
        with redirect_stdout(StringIO()) as stream:
            summary.main([*specs, "--json", "-"])
        report = json.loads(stream.getvalue())
        self.assertEqual(report["upstream"], REVISION)
        first, second, _ = report["releases"]
        self.assertEqual(first["sha256"], "a" * 64)
        numbers = first["stats"]["全部"]
        self.assertEqual((numbers["pairs"], numbers["pixels"]), (22, 140))
        self.assertAlmostEqual(numbers["pairMae"], 1 / 22)
        self.assertAlmostEqual(numbers["pixelMae"], 6 / 140)
        self.assertAlmostEqual(numbers["changedPercent"], 100 / 140)
        self.assertAlmostEqual(numbers["over16Percent"], 100 / 140)
        self.assertEqual(second["stats"]["全部"]["over16Percent"], 0)
        self.assertEqual(second["stats"]["排除关于和第三方许可"]["pairMae"], 0)
        old, _, latest = report["comparisons"]
        self.assertEqual((old["before"], old["after"], old["identicalPng"]), ("base32", "33b", 20))
        self.assertEqual([old["whole"][k] for k in ("improved", "tied", "regressed")], [1, 20, 1])
        self.assertEqual(old["whole"]["regressions"][0]["key"], "-License")
        self.assertEqual((latest["before"], latest["after"]), ("33b", "34a"))
        self.assertEqual(latest["whole"]["regressions"][0]["key"], "-glass")
        with redirect_stdout(StringIO()) as stream:
            summary.table(report)
        self.assertIn("整页 MAE 下降 1 对，持平 20 对，上升 1 对", stream.getvalue())

    def test_duplicate_labels_and_binary_aliases(self):
        with self.assertRaisesRegex(ValueError, "重复版本"):
            summary.summary(["base32", "BASE32"], self.root)
        self.make_release("alias", "a", {})
        with self.assertRaisesRegex(ValueError, "同一 Rust 程序"):
            summary.summary(["base32", "alias"], self.root)

    def test_changed_reference_even_at_same_commit(self):
        other = self.root / "other"
        self.make_release("33b", "b", {}, other)
        ref = other / "main/compose"
        info = summary.load(ref / "manifest.json")
        info["sha256"]["light1.png"] = "f" * 64
        (ref / "manifest.json").write_text(json.dumps(info), encoding="utf-8")
        with self.assertRaisesRegex(ValueError, "参照 SHA-256"):
            summary.summary(["base32", f"33b={other}"], self.root)

    def test_missing_group_mixed_binary_or_cross_upstream(self):
        manifest = self.root / "details/rustbase32/manifest.json"
        info = summary.load(manifest)
        for changes, message in [({"revision": "b" * 64}, "混入"), ({"revision": "bad"}, "SHA-256"),
                                 ({"sha256": {}}, "缺样"), ({"frame": 5}, "frame")]:
            manifest.write_text(json.dumps(dict(info, **changes)), encoding="utf-8")
            with self.subTest(changes=changes), self.assertRaisesRegex(ValueError, message):
                summary.summary(["base32"], self.root)
        manifest.unlink()
        with self.assertRaises(FileNotFoundError):
            summary.summary(["base32"], self.root)
        ref = self.root / "main/compose/manifest.json"
        ref.write_text(json.dumps(dict(summary.load(ref), revision="0" * 40)), encoding="utf-8")
        with self.assertRaisesRegex(ValueError, "revision"):
            summary.summary(["base32"], self.root)

    def test_actual_png_hash_dimensions_and_stale_scores(self):
        manifest = self.port / "manifest.json"
        info = summary.load(manifest)
        image = self.port / "light-glass.png"
        for size, update, message in [((3, 2), False, "PNG SHA-256"), ((2, 3), True, "尺寸"),
                                      ((3, 2), True, "mae")]:
            Image.new("RGB", size, "white").save(image)
            if update:
                info["sha256"][image.name] = digest(image)
                manifest.write_text(json.dumps(info), encoding="utf-8")
            with self.subTest(message=message), self.assertRaisesRegex(ValueError, message):
                summary.summary(["base32"], self.root)

    def test_metrics_headers_and_exact_scene_set(self):
        original = summary.load(self.metrics)
        rows = original["items"]
        for changes, message in [
            ({"upstream": "0" * 40}, "upstream"), ({"rust": "b" * 64}, "rust"),
            ({"routes": 0}, "routes"), ({"items": rows[1:]}, "缺样"),
            ({"items": rows[:-1] + [rows[0]]}, "重复样本"),
            ({"items": [dict(rows[0], size=[2, 3]), *rows[1:]]}, "size"),
            ({"items": [dict(rows[0], difference={"changedPixels": 0}), *rows[1:]]}, "changedPixels"),
        ]:
            self.metrics.write_text(json.dumps(dict(original, **changes)), encoding="utf-8")
            with self.subTest(message=message), self.assertRaisesRegex(ValueError, message):
                summary.summary(["base32"], self.root)
        self.metrics.write_text('{"items": [], "items": []}', encoding="utf-8")
        with self.assertRaisesRegex(ValueError, "重复字段"):
            summary.summary(["base32"], self.root)


if __name__ == "__main__":
    unittest.main()
