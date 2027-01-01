# SPDX-License-Identifier: GPL-3.0-only
"""Independent anchor log, physical trace and PNG readout fixtures. No JVM or GPU."""
import unittest

import numpy as np

import anchor_replay as a


def log():
    # Observed physical bounds in the 132b6d35 diagnostic. Both themes
    # reported the same anchors. Exercise the extra blank lines in redirected logs.
    lines = ["diagnostic startup"]
    for theme in ("light", "dark"):
        for route in ("ColorPicker", "ColorPalette", "Home", "Preferences", "Dialog"):
            def emit(frame, name, rect):
                lines.append("\t".join(map(str, ("ANCHOR", theme, route, frame, name, *rect))))

            if route.startswith("Color"):
                first, heading, switch = (112, 545, 1197) if route == "ColorPicker" else (57, 680, 1339)
                for i, (name, top, shift) in enumerate([
                    ("Alpha Slider", switch, -67), ("Color Preview", switch - 172, 0),
                    ("Alpha Slider", switch, 67), ("Color Preview", switch - 38, 0),
                ]):
                    emit(first + i * 52, name, (585, top, 671, top + 49))
                    emit(first + (i + 1) * 52, "Color Code", (49, heading + shift, 189, heading + 32 + shift))
            elif route == "Dialog":
                emit(57, "secure1", (63, 1187, 657, 1282))
                emit(57, "input", (91, 1099, 342, 1138))
                emit(57, "nested", (212, 1328, 509, 1367))
                emit(57, "toggle", (587, 1214, 629, 1256))
            elif route == "Home":
                emit(53, "secure1", (21, 246, 699, 341))
                emit(53, "secure2", (21, 362, 699, 457))
                emit(53, "toggle", (629, 389, 671, 431))
            else:
                for i in range(3):
                    emit(53, f"secure{i + 1}", (21, 892 + 98 * i, 699, 990 + 98 * i))
                emit(53, "toggle", (629, 920, 671, 962))
            lines.append(f"CHECKED\t{theme}\t{route}")
    return "\r\n\r\n".join(lines)


class AnchorReplayTests(unittest.TestCase):
    def test_incomplete_ambiguous_or_displaced_anchor_output_fails(self):
        text = log()
        for bad in [text.rsplit("\n", 1)[0], text + "\n" + text,
                    text.replace("112\tAlpha Slider", "113\tAlpha Slider", 1),
                    text.replace("585\t1197", "NaN\t1197", 1),
                    text.replace("49\t478", "49\t479", 1),
                    text.replace("587\t1214\t629\t1256", "587\t500\t629\t542", 1)]:
            with self.assertRaises(ValueError):
                a.parse(bad)

    def test_traces_preserve_hue_and_dialog_launch_then_use_measured_centers(self):
        files, regions, frames = a.batch(a.parse(log()))
        self.assertEqual(len(files), 7)
        self.assertEqual(len(regions), 2 * (16 + 16 + 7))
        self.assertEqual(frames.keys(), regions.keys())
        self.assertNotIn("Preferences", files["scenes.tsv"])
        for theme in ("light", "dark"):
            for slug, first, expected in [
                ("color-sections", 60, [(240, 258), (360, 459), (628, 1221.5), (628, 1049.5),
                                        (628, 1221.5), (628, 1183.5)]),
                ("palette-sections", 5, [(360, 594), (628, 1363.5), (628, 1191.5), (628, 1363.5), (628, 1325.5)]),
                ("glass-eye", 57, [(350, 438), (608, 1235), (608, 1235)]),
            ]:
                scene = f"{theme}-{slug}"
                rows = [line.split("\t") for line in files[scene + ".tsv"].splitlines()]
                self.assertEqual(frames[scene + "-idle"], first)
                self.assertEqual(frames[scene + "-restored"], first + (104 if slug == "glass-eye" else 260))
                releases = []
                for row in rows:
                    frame = int(row[1])
                    if row[0] == "capture":
                        self.assertEqual(int(row[2]), a.controls.nanos(frame))
                        self.assertEqual(frames[f"{scene}-{row[3]}"], frame)
                        continue
                    self.assertEqual(int(row[2]), a.controls.nanos(frame) // 1_000_000)
                    if row[3] == "Release":
                        releases.append(tuple(map(float, row[4:6])))
                        if frame > first:
                            self.assertEqual((frame - first) % 52, 4)
                self.assertEqual(releases, expected)

    def test_color_readout_distinguishes_static_heading_wrong_thumb_and_value_drift(self):
        items = a.parse(log())["light", "ColorPicker"]

        def frame(stage, problem=None):
            rgb = np.zeros((1563, 720, 3), dtype=np.uint8)
            dy = {"off": -67, "both": 67}.get(stage, 0)
            if stage == "off" and problem == "position":
                dy += 1
            rgb[549 + dy:571 + dy, 56:137] = 160
            # The antialiased edge is 14 px below the heading, above the HEX text.
            if stage == "off" or (stage == "idle" and problem == "edge_only"):
                rgb[591 + dy, 320:680] = 1
            rgb[610 + dy:630 + dy, 438:662] = 64 if stage == "idle" and problem != "edge_only" else 128
            rgb[729 + dy:749 + dy, 640:670] = 64 if stage == "idle" and problem != "no_alpha" else 128
            if stage == "both" and problem == "value":
                rgb[610 + dy, 460] = 42
            if stage == "both" and problem == "opacity":
                rgb[729 + dy, 658, 1] += 1
            if stage == "preview" and problem == "last_pixel":
                rgb[650 + dy, 670, 2] = 1
            for row, checked in [(1222, stage in ("alpha", "both", "restored")),
                                 (1116, stage in ("preview", "both"))]:
                x = 628 + (18 if checked else -18)
                if stage != "preview" or problem != "missing":
                    rgb[row + dy, x - 17:x + 18] = 255
            return rgb

        good = a.colors(frame, items)
        self.assertTrue(a.matches(dict(compose=good, rust=good)))
        self.assertEqual(good["hexChangedChannels"], 20 * (662 - 438) * 3)
        for problem in ("position", "missing", "edge_only", "no_alpha"):
            self.assertFalse(a.colors(lambda stage: frame(stage, problem), items)["geometryAndSwitchesMatch"])
        self.assertFalse(a.colors(lambda stage: frame(stage, "value"), items)["hexPixelsStable"])
        for problem, key in [("opacity", "opacityPixelsStable"), ("last_pixel", "hexPixelsStable")]:
            bad = a.colors(lambda stage: frame(stage, problem), items)
            self.assertFalse(bad[key])
            self.assertFalse(a.matches(dict(compose=good, rust=bad)))

    def test_value_windows_follow_the_heading_and_cover_the_complete_first_row_text(self):
        anchors = a.parse(log())
        for route, center in [("ColorPicker", 640), ("ColorPalette", 775)]:
            regions = a.color_regions(anchors["light", route])
            self.assertEqual(regions["hex"], [320, center - 43, 680, center + 43])
            self.assertEqual(regions["opacity"], [601, center + 55, 671, center + 141])

    def test_eye_excludes_hover_only_and_preserves_change_direction(self):
        def frame(stage):
            pixels = np.zeros((30, 30, 3), dtype=np.uint8)
            if stage != "idle":
                pixels[3:25, 3:25] = 12
            if stage == "shown":
                pixels[10:14, 9:16] = 6
            return pixels
        rect = (5, 5, 23, 23)
        result, delta = a.eye(frame, rect)
        self.assertEqual(result["changedPixels"], 28)
        self.assertEqual(int(delta.min()), -6)
        stationary, _ = a.eye(lambda stage: frame("idle" if stage == "idle" else "restored"), rect)
        self.assertEqual(stationary["changedPixels"], 0)


if __name__ == "__main__":
    unittest.main()
