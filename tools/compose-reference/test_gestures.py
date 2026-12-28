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
        if action == "scroll":
            y = 260 if stage in ("early", "middle", "settled") else 360
            rect = f"Rect.fromLTRB(49.0, {y}.0, 270.0, {y+32}.0)"
            records.append((frame, f"node\t{frame}\tnull\t{rect}\tBasic Component"))
        records.append((frame, f"selected\t{frame}\t{stage}\t{page}"))
        records.append((frame, f"position\t{frame}\t{stage}\t{pixels}"))
        if stage == "idle":
            for i, label in enumerate(g.PAGES):
                records.append((frame, f"target\t{label}\tOffset({117.5 + 120 * i}, 1478.5)"))
    return "".join(line + "\n" for _, line in sorted(records, key=lambda r: r[0]))


def redraw(dest):
    for name in g.capture_names(dest.parent):
        (dest / name).write_bytes((dest.parent / name).read_bytes())


def timeline_text(compose):
    # Exercise distinct font bearings with the same displacement at each frame.
    lines = ["scene\tframe\tpage\tposition\tbodyTopPx"]
    for prefix, (_, _, action) in g.SCENES.items():
        stages = {frame: stage for stage, frame in g.STAGES[action].items()}
        for i in range(3, max(stages) + 1):
            if i in stages:
                page, pixels = sample(action, stages[i])
            top = ""
            if action == "scroll":
                top = (360 if compose else 368) - (100 if 5 <= i <= 64 else 0)
            position = pixels if compose else pixels / 720
            lines.append(f"{prefix}\t{i}\t{page}\t{position}\t{top}")
    return "\n".join(lines) + "\n"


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
        timeline = timeline_text(True).splitlines()[1:]
        self.assertEqual(len(timeline), 3000)
        self.assertEqual(sum("-scroll\t" in row for row in timeline), 738)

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

    def setup_capture(self, all_actions=False, continuous=False):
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
        if continuous:
            for folder in (self.compose, self.rust):
                (folder / g.TIMELINE).write_text(timeline_text(folder == self.compose), encoding="utf-8")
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

    def test_new_recordings_require_a_matching_timeline_on_both_sides(self):
        legacy = self.setup_capture()
        with self.assertRaisesRegex(ValueError, "timeline.tsv"):
            g.record(self.compose, "compose", g.REVISION, redraw, require_timeline=True)
        (self.compose / g.TIMELINE).write_text(timeline_text(True))
        reference = g.record(self.compose, "compose", g.REVISION, redraw, require_timeline=True)
        self.assertIn(g.TIMELINE, reference["sha256"])
        with self.assertRaisesRegex(ValueError, "timeline.tsv"):
            g.record(self.rust, "rust", "a" * 64, redraw, reference)
        (self.rust / g.TIMELINE).write_text(timeline_text(False))
        with self.assertRaisesRegex(ValueError, "timeline.tsv"):
            g.record(self.rust, "rust", "a" * 64, redraw, legacy)
        g.record(self.rust, "rust", "a" * 64, redraw, reference)
        (self.rust / g.TIMELINE).write_text(timeline_text(False) + "\n")
        with self.assertRaisesRegex(ValueError, "timeline.tsv"):
            g.compare(self.root)

    def test_timeline_requires_ordered_frames_valid_body_anchors_and_agreement_with_png_samples(self):
        self.setup_capture(all_actions=True, continuous=True)
        path = self.compose / g.TIMELINE
        original = path.read_text()
        captures = g.reference_frames(self.compose)
        for before, after in [
            ("bodyTopPx", "unused"),
            ("light-original\t4\tHome\t0\t\n", ""),
            ("light-original\t4", "light-original\t3"),
            ("light-original\t4", "light-docked\t4"),
            ("\t4\tHome\t0\t", "\t4\tHome\t0\t360"),
            ("\t4\tHome\t0", "\t4\tHome\tNaN"),
            ("\t4\tHome\t0", "\t4\tMissing\t0"),
            ("\t10\tIcon\t0", "\t10\tHome\t0"),
            ("\t15\tIcon\t180", "\t15\tIcon\t181"),
            ("\t5\tHome\t0\t260", "\t5\tHome\t0\t"),
            ("\t5\tHome\t0\t260", "\t5\tHome\t0\t1563"),
            ("\t5\tHome\t0\t260", "\t5\tHome\t0\t360.5"),
            ("\t9\tHome\t0\t260", "\t9\tHome\t0\t259"),
            ("\t64\tHome\t0\t260", "\t64\tHome\t0\t360"),
            ("\t125\tHome\t0\t360", "\t125\tHome\t0\t361"),
            ("\t125\tHome\t0\t360", "\t125\tHome\t0\t360\nextra"),
        ]:
            with self.subTest(before=before, after=after):
                self.assertIn(before, original)
                path.write_text(original.replace(before, after, 1))
                with self.assertRaisesRegex(ValueError, "timeline.tsv"):
                    g.timeline(self.compose, "compose", captures)

    def test_no_scroll_cannot_pass_even_with_matching_selected_page_and_pager(self):
        self.setup_capture(all_actions=True, continuous=True)
        expected = g.timeline(self.compose, "compose", g.reference_frames(self.compose))
        replay = g.timeline(self.rust, "rust", g.rust_frames(self.rust))
        exact = g.timeline_summary(list(g.timeline_rows(expected, replay)))
        self.assertEqual(exact["mismatches"], [])
        self.assertEqual(exact["frames"], 500)
        self.assertEqual(exact["verticalMatches"], 123)
        for key, (page, pos, y) in replay.items():
            if y is not None:
                replay[key] = page, pos, 0
        actual = g.timeline_summary(list(g.timeline_rows(expected, replay)))
        self.assertEqual(actual["selectionMatches"], actual["frames"])
        self.assertEqual(actual["positionMatches"], actual["frames"])
        self.assertEqual(actual["verticalMatches"], 63)
        self.assertEqual(actual["maxAbsDeltaVerticalPixels"], 100)
        self.assertEqual(actual["mismatches"][0]["frame"], 5)

    def test_reverse_endpoint_is_measured_not_forced_to_idle(self):
        self.setup_capture(all_actions=True, continuous=True)
        records = self.compose / "light-original-scroll.tsv"
        track = self.compose / g.TIMELINE
        node_text, track_text = records.read_text(), track.read_text()
        for top in (359, 260):
            records.write_text(node_text.replace("125\tnull\tRect.fromLTRB(49.0, 360.0, 270.0, 392.0)",
                                                 f"125\tnull\tRect.fromLTRB(49.0, {top}.0, 270.0, {top+32}.0)"))
            track.write_text(track_text.replace("125\tHome\t0\t360", f"125\tHome\t0\t{top}"))
            captures = g.reference_frames(self.compose)
            if top == 260:
                with self.assertRaisesRegex(ValueError, "Reverse wheel"):
                    g.timeline(self.compose, "compose", captures)
                continue
            expected = g.timeline(self.compose, "compose", captures)
            replay = g.timeline(self.rust, "rust", g.rust_frames(self.rust))
            wrong = g.timeline_summary(list(g.timeline_rows(expected, replay)))["mismatches"]
            self.assertEqual([(row["frame"], row["deltaVerticalPixels"]) for row in wrong], [(125, -1)])

    def test_transient_errors_fail_even_when_all_png_samples_agree(self):
        reference = self.setup_capture(all_actions=True, continuous=True)
        path = self.rust / g.TIMELINE
        path.write_text(path.read_text()
                        .replace("light-original\t11\tIcon", "light-original\t11\tHome")
                        .replace("light-original\t12\tIcon\t0.0", "light-original\t12\tIcon\t0.25")
                        .replace("-scroll\t65\tHome\t0.0\t368", "-scroll\t65\tHome\t0.0\t367"))
        g.record(self.rust, "rust", "a" * 64, redraw, reference)
        html = self.root / "reports"
        with redirect_stdout(StringIO()), redirect_stderr(StringIO()) as err:
            self.assertEqual(g.main(["--output", str(self.root), "--html", str(html)]), 1)
        self.assertIn("light-original-scroll frame 65", err.getvalue())
        report = json.loads((self.root / "metrics.json").read_text(encoding="utf-8"))
        self.assertEqual(report["mismatches"], [])
        self.assertEqual(report["positionMismatches"], [])
        stats = report["timeline"]
        self.assertEqual((stats["selectionMatches"], stats["positionMatches"]), (499, 499))
        self.assertEqual((stats["verticalMatches"], stats["verticalFrames"]), (122, 123))
        self.assertEqual((stats["maxAbsDeltaPixels"], stats["maxAbsDeltaVerticalPixels"]), (180, 1))
        self.assertEqual([row["frame"] for row in stats["mismatches"]], [11, 12, 65])
        self.assertNotIn("trajectory", report)
        for action, wrong in [("click", [11, 12]), ("scroll", [65]), ("drag", []), ("hold", [])]:
            page = (html / (action + ".html")).read_text(encoding="utf-8")
            payload = json.loads(re.search(r"const payload\s*=\s*([^\n]+);", page)[1])
            self.assertEqual([row["frame"] for row in payload["timeline"]["mismatches"]], wrong)
            track = payload["trajectory"]
            self.assertEqual(track["failures"], {"click": 2, "hold": 0, "drag": 0, "scroll": 1})
            self.assertEqual(track["overall"]["mismatchFrames"], 3)
            self.assertEqual(track["overall"]["frames"], 500)
            self.assertNotIn("mismatches", track["overall"])
            self.assertEqual(len(track["scenes"]), 1)
            frames = track["scenes"][0]["rows"]
            self.assertEqual(g.timeline_summary(frames), payload["timeline"])
            self.assertEqual([r["frame"] for r in frames], list(range(3, max(g.STAGES[action].values())+1)))
            self.assertEqual([r for r in frames if r["frame"] in wrong], payload["timeline"]["mismatches"])
            self.assertFalse(set(wrong).intersection(item["frame"] for item in payload["items"]))
            for control in ("inspect", "stateRows", "ktLine", "rsLine", "problem", "nearShot"):
                self.assertEqual(page.count(f'id="{control}"'), 1)
            self.assertNotIn("<!--GESTURE_TIMELINE-->", page)
            self.assertNotIn("<script src=", page)
            early = next(row for row in payload["items"] if row["stage"] == "early")
            if action == "scroll":
                self.assertEqual((early["expectedVerticalPixels"], early["verticalPixels"]), (100, 100))
                self.assertEqual(early["deltaVerticalPixels"], 0)
                self.assertEqual(next(r for r in frames if r["frame"] == 65)["deltaVerticalPixels"], 1)
            else:
                self.assertNotIn("verticalPixels", early)

    def test_track_splits_all_frames_across_actions_and_scenes_without_changing_strict_data(self):
        # The full 24-scene schedule, independent of the large original PNGs.
        frames, items = [], []
        for prefix, (mode, key, action) in g.SCENES.items():
            for i in range(3, max(g.STAGES[action].values()) + 1):
                row = dict(scene=prefix, frame=i, expected="Home", page="Home",
                           expectedPixels=0, pixels=0, deltaPixels=0)
                if action == "scroll":
                    y = int(i == 5 and mode == "dark" and key == "-glass")
                    row.update(expectedVerticalPixels=0, verticalPixels=y, deltaVerticalPixels=y)
                frames.append(row)
            for stage in g.STAGES[action]:
                items.append(dict(name=prefix+"-"+stage, gesture=action, mode=mode, key=key,
                                  match=True, positionMatch=True, deltaPixels=0))
        data = dict(items=items, timeline=g.timeline_summary(frames))
        before = json.dumps(data, sort_keys=True)
        folder = self.root / "reports"
        with patch.object(g, "embed", return_value="fixture"):
            g.report(folder, data, self.compose, self.rust, frames)
        self.assertEqual(json.dumps(data, sort_keys=True), before)
        recovered = {}
        for action in g.ACTIONS:
            page = (folder / (action + ".html")).read_text(encoding="utf-8")
            payload = json.loads(re.search(r"const payload\s*=\s*([^\n]+);", page)[1])
            track = payload["trajectory"]
            self.assertEqual(track["overall"]["frames"], 3000)
            self.assertEqual(track["overall"]["verticalMatches"], 737)
            self.assertEqual(len(track["scenes"]), 6)
            for scene in track["scenes"]:
                self.assertEqual(g.SCENES[scene["scene"]], (scene["mode"], scene["key"], action))
                for row in scene["rows"]:
                    key = (scene["scene"], row["frame"])
                    self.assertNotIn(key, recovered)
                    recovered[key] = row
        self.assertEqual(recovered, {(r["scene"], r["frame"]): r for r in frames})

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
            self.assertNotIn("trajectory", payload)
            self.assertNotIn('id="track"', page)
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
        self.setup_capture(continuous=True)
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
