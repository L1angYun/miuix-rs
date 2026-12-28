# SPDX-License-Identifier: GPL-3.0-only
"""Offline gesture CLI regressions. No Java, Rust executable, window or GPU needed."""
import base64
from contextlib import redirect_stderr, redirect_stdout
from io import BytesIO, StringIO
import json
from pathlib import Path
import re
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

from PIL import Image

import gestures as g


def png(color, size=g.SIZE[:2]):
    out = BytesIO()
    Image.new("RGB", size, color).save(out, format="PNG")
    return out.getvalue()


def sample(action, stage):
    if action in ("click", "hold") and stage in ("release", "early", "middle", "settled"):
        return "Icon", {"release": 0, "early": 180, "middle": 540, "settled": 720}[stage]
    return "Home", 0


def script(action):
    records = []
    for frame, kind in g.expected_events(action):
        x, y, dy = 237.5, 1478.5, 0
        if action == "scroll":
            x, y = 432.00003, 781.5
            if kind == "Scroll":
                dy = 3 if frame == 4 else -3
        elif action == "drag":
            x = 117.5 + 20 * max(0, min(frame - 9, 12))
        elif frame > g.STAGES[action]["settled"]:
            x = 117.5
        records.append((frame, f"event\t{frame}\t{g.nanos(frame) // 1_000_000}\t{kind}\t{x}\t{y}\t0\t{dy}"))
    for stage, frame in g.STAGES[action].items():
        page, pixels = sample(action, stage)
        records.append((frame, f"capture\t{frame}\t{g.nanos(frame)}\t{stage}"))
        records.append((frame, f"node\t{frame}\tnull\tRect.fromLTRB(0.0, 0.0, 1.0, 1.0)\tTitle"))
        records.append((frame, f"selected\t{frame}\t{stage}\t{page}"))
        records.append((frame, f"position\t{frame}\t{stage}\t{pixels}"))
        if stage == "idle":
            for i, label in enumerate(g.PAGES):
                records.append((frame, f"target\t{label}\tOffset({117.5 + 120 * i}, 1478.5)"))
    return "".join(line + "\n" for _, line in sorted(records, key=lambda r: r[0]))


def redraw(dest):
    for name in g.capture_names(dest.parent):
        (dest / name).write_bytes((dest.parent / name).read_bytes())


class GesturesTest(unittest.TestCase):
    def setUp(self):
        tmp = TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name).resolve()
        self.compose = self.root / "compose"
        self.rust = self.root / "rust"

    def test_protocol_covers_all_original_frames_in_temporal_order(self):
        names = [name for name, *_ in g.samples()]
        self.assertEqual(len(g.SCENES), 24)
        self.assertEqual(len(names), 174)
        self.assertEqual(len(set(names)), 174)
        for name in ["light-glass-idle", "dark-original-hold-held", "light-docked-drag-drag1",
                     "dark-glass-scroll-restored"]:
            self.assertIn(name, names)
        self.assertEqual(list(g.STAGES["hold"].values()), [3, 9, 46, 47, 52, 59, 107, 169])
        self.assertEqual(g.nanos(22), 366666667)

    def test_capture_selection_event_and_position_must_be_well_formed(self):
        path = self.root / "click.tsv"
        original = script("click")
        path.write_text(original, encoding="utf-8")
        parsed = g.trace(path, "click")
        self.assertEqual(parsed["idle"], ("Home", 0))
        self.assertEqual(parsed["release"], ("Icon", 0))
        self.assertEqual(parsed["early"], ("Icon", 180))
        for before, after in [
            ("50000000\tidle", "50000001\tidle"),
            ("selected\t3\tidle", "selected\t4\tidle"),
            ("selected\t3\tidle", "selected\t3\tnone"),
            ("event\t4\t66", "event\t4\t67"),
            ("Press\t237.5", "Move\t237.5"),
            ("237.5", "NaN"),
            ("early\t180", "early\tinf"),
            ("early\t180", "early\t-1"),
            ("early\t180", "early\t2881"),
            ("position\t15", "position\t16"),
            ("position\t15\tearly\t180\n", ""),
            ("position\t15\tearly\t180", "position\t15\tearly\t180\nposition\t15\tearly\t180"),
            ("selected\t15\tearly\tIcon", "selected\t15\tearly\tnull"),
            ("selected\t70\tsettled\tIcon", "selected\t70\tsettled\tHome"),
            ("node\t3", "node\t4"),
            ("selected\t3\tidle\tHome", "selected\t3\tidle\tHome\nselected\t3\tidle\tHome"),
        ]:
            with self.subTest(before=before), self.assertRaises(ValueError):
                self.assertIn(before, original)
                path.write_text(original.replace(before, after, 1), encoding="utf-8")
                g.trace(path, "click")

    def test_stale_or_out_of_order_traces_are_rejected(self):
        path = self.root / "click.tsv"
        lines = script("click").splitlines(keepends=True)
        path.write_text("".join(row for row in lines if not row.startswith("position")), encoding="utf-8")
        with self.assertRaisesRegex(ValueError, "Missing pager position"):
            g.trace(path, "click")
        release = next(i for i, line in enumerate(lines) if "\tRelease\t" in line)
        lines[release], lines[release + 1] = lines[release + 1], lines[release]
        path.write_text("".join(lines), encoding="utf-8")
        with self.assertRaisesRegex(ValueError, "Out-of-order"):
            g.trace(path, "click")

    def test_target_centers_drag_path_and_wheel_direction_are_checked(self):
        for action, before, after in [
            ("click", "target\tIcon", "target\tHome"),
            ("click", "target\tIcon\tOffset(237.5, 1478.5)\n", ""),
            ("click", "Offset(237.5", "Offset(99.0"),
            ("click", "Offset(237.5", "Offset(NaN"),
            ("click", "Offset(237.5, 1478.5)", "Offset(237.5, 0.0)"),
            ("click", "Press\t237.5", "Press\t117.5"),
            ("hold", "Release\t117.5", "Release\t237.5"),
            ("drag", "Move\t237.5", "Move\t237.8"),
            ("drag", "Release\t357.5", "Release\t358.5"),
            ("scroll", "Move\t432.00003", "Move\t431"),
            ("scroll", "\t0\t3\n", "\t0\t-3\n"),
            ("scroll", "\t0\t-3\n", "\t1\t-3\n"),
        ]:
            with self.subTest(action=action, before=before):
                path = self.root / f"{action}.tsv"
                original = script(action)
                self.assertIn(before, original)
                path.write_text(original.replace(before, after, 1), encoding="utf-8")
                with self.assertRaises(ValueError):
                    g.trace(path, action)

    def test_rust_origin_uses_float32_and_rounds_half_pixels_away_from_zero(self):
        self.assertEqual(g.pager_pixels(.03125), 23)
        self.assertEqual(g.pager_pixels(1.03125), 743)
        self.assertEqual(g.pager_pixels(.464979), 335)
        self.assertEqual(g.pager_pixels(1.8363379), 1322)

    def setup_capture(self, all_actions=False):
        # Keep one scene per gesture. Use real 720 x 1563 PNGs and the production crop.
        scenes = {prefix: scene for prefix, scene in g.SCENES.items()
                  if prefix == "light-original" or (all_actions and prefix.startswith("light-original-"))}
        subset = patch.object(g, "SCENES", scenes)
        subset.start()
        self.addCleanup(subset.stop)
        self.compose.mkdir()
        self.rust.mkdir()
        (self.compose / "timer.txt").write_text("press=100 timeout=500 fired=600 withTimeoutAt=500\n")
        a, b = png((1, 2, 3)), png((1, 2, 33))
        for prefix, (_, _, action) in scenes.items():
            (self.compose / (prefix + ".tsv")).write_text(script(action), encoding="utf-8")
        frames = ["name\tframe\tpage\tposition"]
        for name, _, _, action, stage, frame in reversed(list(g.samples())):
            (self.compose / (name + ".png")).write_bytes(a)
            (self.rust / (name + ".png")).write_bytes(b)
            page, pixels = sample(action, stage)
            frames.append(f"{name}\t{frame}\t{page}\t{pixels / 720}")
        (self.rust / "frames.tsv").write_text("\n".join(frames) + "\n", encoding="utf-8")
        ref = g.record(self.compose, "compose", g.REVISION, redraw)
        g.record(self.rust, "rust", "a" * 64, redraw, ref)
        return ref

    def test_modified_capture_wrong_pair_and_failed_recapture_are_rejected(self):
        reference = self.setup_capture()
        with self.assertRaisesRegex(ValueError, "reference"):
            g.load_manifest(self.rust, "rust", {**reference, "density": 2})
        for folder, file in [(self.compose, "light-original.tsv"), (self.compose, "timer.txt"),
                             (self.rust, "frames.tsv"), (self.rust, "light-original-idle.png")]:
            with self.subTest(file=file), self.assertRaisesRegex(ValueError, file):
                path = folder / file
                content = path.read_bytes()
                path.write_bytes(content + b"changed")
                try:
                    g.compare(self.root)
                finally:
                    path.write_bytes(content)
        def invalid_size(dest):
            redraw(dest)
            (dest / "light-original-idle.png").write_bytes(png("white", (2, 1)))

        with self.assertRaisesRegex(ValueError, "dimensions"):
            g.record(self.compose, "compose", g.REVISION, invalid_size)
        self.assertFalse((self.compose / "manifest.json").exists())

    def test_partial_recapture_cannot_inherit_old_images_or_traces(self):
        reference = self.setup_capture()
        for missing in ("frames.tsv", "light-original-idle.png"):
            def incomplete(dest):
                redraw(dest)
                (dest / missing).unlink()

            with self.subTest(missing=missing), self.assertRaisesRegex(ValueError, missing):
                g.record(self.rust, "rust", "b" * 64, incomplete, reference)
            self.assertFalse((self.rust / "manifest.json").exists())
            self.assertTrue((self.rust / missing).exists())

    def test_clock_check_and_missing_extra_or_misaligned_samples_fail_closed(self):
        self.setup_capture()
        path = self.rust / "frames.tsv"
        lines = path.read_text().splitlines()
        for bad in (lines[:-1], lines + [lines[-1]], [*lines[:-1], lines[-1].replace("\t3\t", "\t4\t")]):
            with self.assertRaises(ValueError):
                path.write_text("\n".join(bad))
                g.rust_frames(self.rust)
        for number in ("-0.1", "4.01", "1e300", "nan", "inf"):
            with self.subTest(position=number), self.assertRaises(ValueError):
                bad = [*lines[:-1], lines[-1].rsplit("\t", 1)[0] + "\t" + number]
                path.write_text("\n".join(bad))
                g.rust_frames(self.rust)
        for timeout, fired in [(500, 300), (100, 200), (800, 900)]:
            (self.compose / "timer.txt").write_text(f"press=100 timeout={timeout} fired={fired} withTimeoutAt=500\n")
            with self.subTest(timeout=timeout), self.assertRaisesRegex(ValueError, "clock"):
                g.reference_frames(self.compose)
        (self.compose / "other.png").write_bytes(b"extra")
        with self.assertRaisesRegex(ValueError, "other.png"):
            g.load_manifest(self.compose, "compose")
        (self.compose / "light-original-idle.png").unlink()
        with self.assertRaisesRegex(ValueError, "idle.png"):
            g.load_manifest(self.compose, "compose")

    def test_mismatch_keeps_all_reports_and_lossless_images_and_returns_failure(self):
        reference = self.setup_capture(all_actions=True)
        path = self.rust / "frames.tsv"
        name = "light-original-hold-held"
        path.write_text(path.read_text().replace(f"{name}\t46\tHome", f"{name}\t46\tIcon"))
        g.record(self.rust, "rust", "a" * 64, redraw, reference)
        html = self.root / "reports"
        with redirect_stderr(StringIO()) as err, redirect_stdout(StringIO()), patch.object(g, "run") as run:
            self.assertEqual(g.main(["--output", str(self.root), "--html", str(html)]), 1)
            run.assert_not_called()
        self.assertIn(name, err.getvalue())
        data = json.loads((self.root / "metrics.json").read_text(encoding="utf-8"))
        self.assertEqual(data["mismatches"], [name])
        self.assertEqual(data["positionMismatches"], [])
        self.assertEqual(data["summary"], dict(pairs=29, selectionMatches=28, positionMatches=29, maxAbsDeltaPixels=0))
        self.assertEqual(len(data["items"]), 29)
        self.assertNotIn("a", data["items"][0])
        for action, label in g.ACTIONS.items():
            page = (html / (action + ".html")).read_text(encoding="utf-8")
            payload = json.loads(re.search(r"const payload\s*=\s*([^\n]+);", page)[1])
            self.assertEqual((payload["gesture"], payload["actionLabel"]), (action, label))
            items = payload["items"]
            self.assertEqual(payload["mismatches"], [name] if action == "hold" else [])
            self.assertEqual(payload["summary"]["pairs"], len(items))
            self.assertEqual(payload["summary"]["selectionMatches"], len(items) - (action == "hold"))
            self.assertEqual([row["frame"] for row in items], list(g.STAGES[action].values()))
            self.assertEqual(items[0]["bounds"], [42, 1435, 678, 1526])
            self.assertEqual(items[0]["nav"], 10)
            self.assertEqual(items[0]["percent"], 100)
            self.assertEqual(items[0]["deltaPixels"], 0)
            early = next(row for row in items if row["stage"] == "early")
            expected = 180 if action in ("click", "hold") else 0
            self.assertEqual((early["pixels"], early["expectedPixels"], early["deltaPixels"]), (expected, expected, 0))
            self.assertTrue(early["match"])
            self.assertTrue(early["positionMatch"])
            for row in items:
                for field, folder in [("a", self.compose), ("b", self.rust)]:
                    self.assertEqual(base64.b64decode(row[field].split(",")[1]),
                                     (folder / (row["name"] + ".png")).read_bytes())

    def test_position_only_failure_preserves_selection_and_recomparison_is_reproducible(self):
        reference = self.setup_capture()
        args = ["--output", str(self.root)]
        metrics = self.root / "metrics.json"
        with redirect_stdout(StringIO()):
            self.assertEqual(g.main(args), 0)
            first = metrics.read_bytes()
            self.assertEqual(g.main(args), 0)
            self.assertEqual(metrics.read_bytes(), first)
        path = self.rust / "frames.tsv"
        path.write_text(path.read_text().replace("\t0.25\n", "\t0.03125\n"))
        info = g.record(self.rust, "rust", "a" * 64, redraw, reference)
        with redirect_stderr(StringIO()) as err, redirect_stdout(StringIO()):
            self.assertEqual(g.main(args), 1)
        self.assertIn("Position mismatch: light-original-early", err.getvalue())
        data = json.loads(metrics.read_text(encoding="utf-8"))
        self.assertEqual(data["reference"], info["reference"])
        self.assertEqual(data["mismatches"], [])
        self.assertEqual(data["positionMismatches"], ["light-original-early"])
        self.assertEqual(data["summary"], dict(pairs=7, selectionMatches=7, positionMatches=6, maxAbsDeltaPixels=157))
        early = next(row for row in data["items"] if row["stage"] == "early")
        self.assertTrue(early["match"])
        self.assertFalse(early["positionMatch"])
        self.assertEqual((early["pixels"], early["expectedPixels"], early["deltaPixels"]), (23, 180, -157))

    def test_rust_only_uses_verified_existing_reference_and_actual_executable_hash(self):
        self.setup_capture()
        exe = self.root / "fake.exe"
        exe.write_bytes(b"fixture")
        with patch.object(g, "run", side_effect=lambda *args: redraw(args[-1])) as run, \
                patch.object(g, "compare", return_value=False):
            self.assertEqual(g.main(["--output", str(self.root), "--rust", str(exe)]), 0)
            run.assert_called_once()
            self.assertEqual(run.call_args.args[:3], (exe, "--replay-bars", self.compose))
            self.assertEqual(run.call_args.args[3].parent, self.rust)
            info = g.load_manifest(self.rust, "rust", g.load_manifest(self.compose, "compose"))
            self.assertEqual(info["revision"], g.digest(exe))
            (self.compose / "timer.txt").write_bytes(b"changed")
            with self.assertRaisesRegex(ValueError, "timer.txt"):
                g.main(["--output", str(self.root), "--rust", str(exe)])
            self.assertEqual(run.call_count, 1)

    def test_source_preparation_and_reuse_call_the_dedicated_entry_point(self):
        self.setup_capture()
        build = self.root / "build"
        app = build / "example/shared"
        harness = app / "src/desktopMain/kotlin/GestureProbe.kt"
        harness.parent.mkdir(parents=True)
        harness.touch()
        with patch.object(g, "BUILD", build), patch.object(g, "prepare") as prepare, \
                patch.object(g, "check_prepared") as check, patch.object(g, "compile_reference") as compile_, \
                patch.object(g, "run", side_effect=lambda *args, **kw: redraw(args[2])) as run:
            args = ["--output", str(self.root), "--offline"]
            self.assertEqual(g.main([*args, "--source", str(self.root)]), 0)
            prepare.assert_called_once_with(self.root, build)
            check.assert_called_once_with(build)
            compile_.assert_called_once_with(build, None, True)
            (app / "gestures.args").touch()
            self.assertEqual(g.main([*args, "--reuse"]), 0)
            self.assertEqual(compile_.call_count, 1)
            self.assertEqual(check.call_count, 2)
            self.assertEqual(run.call_args.args[1], "@gestures.args")
            self.assertEqual(run.call_args.args[2].parent, self.compose)
            self.assertEqual(run.call_args.args[3:], (720, 1563, 1.75, "all", "all", "all"))
            self.assertEqual(run.call_args.kwargs, {"cwd": app})


if __name__ == "__main__":
    unittest.main()
