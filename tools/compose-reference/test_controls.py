# SPDX-License-Identifier: GPL-3.0-only
"""The two engines must receive exactly the same physical input and frame schedule."""
from contextlib import redirect_stderr, redirect_stdout
from io import BytesIO, StringIO, TextIOWrapper
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

import numpy as np
from PIL import Image

import controls as c


class ControlTests(unittest.TestCase):
    def test_boundary_inputs_are_independent_of_the_standard_scenes(self):
        files, regions, frames = c.batch(c.BOUNDARIES)
        self.assertEqual(set(regions), set(frames))
        self.assertEqual(len(frames), 2 * (6 + 2 * 12 + 8))
        self.assertTrue({s.name for s in c.BOUNDARIES}.isdisjoint(s.name for s in c.CASES))
        for case in c.BOUNDARIES:
            self.assertEqual(files[f"light-{case.name}.tsv"], files[f"dark-{case.name}.tsv"])
        switch = [files[f"light-switch-back{n}.tsv"].splitlines() for n in (18, 19)]
        diffs = [(a.split("\t"), b.split("\t")) for a, b in zip(*switch, strict=True) if a != b]
        self.assertEqual([row[0][3] for row in diffs], ["Move", "Release"])
        for a, b in diffs:
            self.assertEqual(a[:4] + a[5:], b[:4] + b[5:])
            self.assertEqual(int(b[4]) - int(a[4]), 1)
        self.assertEqual(frames["dark-sheet-lock-blocked"], 153)
        self.assertEqual(frames["light-sheet-lock-reopened"], 258)
        self.assertEqual(frames["dark-color-hue-settled"], 60)

    def test_batch_has_one_capture_per_name_and_shared_clock(self):
        files, regions, frames = c.batch(c.CASES)
        scenes = files.pop("scenes.tsv").splitlines()
        self.assertEqual(scenes[0], "scene\tpage\troute")
        self.assertEqual(len(files), 2 * len(c.CASES))
        self.assertEqual(len(files), len(scenes) - 1)
        self.assertEqual(regions.keys(), frames.keys())
        seen = set()
        for scene in scenes[1:]:
            name, page, route = scene.split("\t")
            self.assertIn(int(page), range(7))
            self.assertTrue(route)
            last, down = -1, False
            rows = files[name + ".tsv"]
            for line in rows.splitlines():
                kind, f, stamp, stage, *args = line.split("\t")
                frame = int(f)
                self.assertGreaterEqual(frame, last)
                last = frame
                if kind == "capture":
                    self.assertEqual(int(stamp), c.nanos(frame))
                    key = f"{name}-{stage}"
                    self.assertNotIn(key, seen)
                    seen.add(key)
                    self.assertEqual(frames[key], frame)
                    continue
                self.assertEqual(kind, "event")
                self.assertEqual(len(args), 4)
                self.assertEqual(int(stamp), c.nanos(frame) // 1_000_000)
                if stage in ("Press", "Release"):
                    self.assertEqual(stage == "Release", down)
                    down = not down
            self.assertFalse(down)
            self.assertEqual(rows, files[name.replace("light-", "dark-", 1) + ".tsv"])
        self.assertEqual(seen, frames.keys())

    def test_transform_buttons_capture_handoff_and_two_rebound_samples(self):
        from math import cos, exp, sin, tau

        def progress(ms, response):
            # Unit displacement at rest, damping 0.8 in GlassMotion.
            t = tau * ms / (1000 * response)
            return exp(-0.8 * t) * (cos(0.6 * t) + 0.8 / 0.6 * sin(0.6 * t))

        phases = ("handoff", "rebound", "recenter")
        self.assertTrue({"menu", "popup"} <= {case.name for case in c.CASES})
        for case in c.CASES:
            text, stages = c.trace(case)
            if case.name not in ("menu", "popup"):
                self.assertTrue(stages.keys().isdisjoint(phases))
                continue
            with self.subTest(case=case.name):
                rows = (line.split("\t") for line in text.splitlines())
                _, up = [int(row[1]) for row in rows if row[3] == "Release"]
                start = up + (2 if case.name == "menu" else 1)
                handoff = stages["handoff"]
                for frame, active in [(handoff - 1, True), (handoff, False)]:
                    ms = (c.nanos(frame) - c.nanos(start)) // 1_000_000
                    self.assertEqual(max(progress(ms, r) for r in (0.28, 0.4)) > 0.0015, active)
                zero = c.nanos(handoff + 1)
                self.assertEqual([(c.nanos(stages[p]) - zero) // 1_000_000
                                  for p in ("rebound", "recenter")], [66, 200])
                self.assertEqual((stages["leaving"], stages["restored"]), (up + 6, up + 48))

    def test_editor_traces_focus_commit_then_delete_via_the_actual_control(self):
        for name, launch, field in [
            ("sheet-field", (350, 311), (360, 1270)),
            ("half-sheet-field", (350, 565), (360, 857)),
            ("search-clear", None, (177, 286)),
        ]:
            with self.subTest(name=name):
                case = next(c for c in c.CASES if c.name == name)
                text, stages = c.trace(case)
                events = [line.split("\t") for line in text.splitlines() if line.startswith("event\t")]
                taps = [(int(r[1]), (int(r[4]), int(r[5]))) for r in events if r[3] == "Release"]
                self.assertEqual(case.page, "BottomSheet" if launch else 0)
                if launch:
                    opened, point = taps.pop(0)
                    self.assertEqual(point, launch)
                    self.assertGreater(stages["idle"], opened)
                focused, point = taps.pop(0)
                self.assertEqual(point, field)
                self.assertTrue(stages["idle"] < focused < stages["settled"])
                commit, = [r for r in events if r[3] == "Commit"]
                self.assertEqual(commit[4:], ["米", "0", "0", "0"])
                self.assertTrue(stages["settled"] < int(commit[1]) < stages["typing"] < stages["floating"] < stages["filled"])
                if launch:
                    self.assertFalse(taps)
                    self.assertEqual(events[-1][3:], ["Backspace", "0", "0", "0", "0"])
                else:
                    self.assertEqual([pos for _, pos in taps], [(529, 286)])
                    self.assertLess(stages["cleardown"], taps[0][0])
                    self.assertFalse(any(r[3] == "Backspace" for r in events))
                self.assertTrue(stages["filled"] < int(events[-1][1]) < stages["deleting"] < stages["cleared"])

    def test_preference_rows_use_the_real_route_and_edit_only_router(self):
        cases = [case for case in c.CASES if case.name in ("preference-field", "preference-disabled")]
        files, regions, frames = c.batch(cases)
        for theme in ("light", "dark"):
            for case, y in (("preference-field", 393), ("preference-disabled", 748)):
                name = f"{theme}-{case}"
                self.assertIn(f"{name}\t0\tPreferences", files["scenes.tsv"].splitlines())
                idle = frames[name + "-idle"]
                self.assertEqual(idle, 5 + 48)
                rows = [r.split("\t") for r in files[name + ".tsv"].splitlines() if r.startswith("event\t")]
                self.assertGreater(int(rows[0][1]), idle)
                self.assertEqual([r[3] for r in rows[:3]], ["Move", "Press", "Release"])
                self.assertTrue(all(r[4:6] == ["608", str(y)] for r in rows[:3]))
                x0, y0, x1, y1 = regions[name + "-idle"]
                self.assertTrue(x0 <= 608 < x1 and y0 <= y < y1)
                if case == "preference-disabled":
                    self.assertEqual(len(rows), 3)
                    self.assertNotIn(name + "-filled", frames)
                else:
                    self.assertEqual([r[3:5] for r in rows[3:]], [["Commit", "米"], ["Backspace", "0"]])
                    self.assertTrue(frames[name + "-settled"] < int(rows[3][1]) < frames[name + "-filled"]
                                    < int(rows[4][1]) < frames[name + "-cleared"])

    def test_dense_picker_is_opt_in_and_separate_from_the_default_batch(self):
        for args, directory, count in [
            ([], "controls", 478),
            (["--cases", "picker", "picker-drag"], "controls", 22),
            (["--picker-dense"], "picker-dense", 770),
            (["--picker-dense", "regrab", "both"], "picker-dense", 388),
        ]:
            with self.subTest(args=args), patch.object(c, "validate", side_effect=RuntimeError) as check:
                with self.assertRaises(RuntimeError):
                    c.main(args)
                dest, _, images, _ = check.call_args.args
                self.assertEqual((dest, len(images)), (c.TARGET / directory / "compose", count))
        with redirect_stderr(StringIO()), self.assertRaises(SystemExit):
            c.main(["--picker-dense", "--cases", "picker"])

    def test_dense_picker_samples_each_tick_and_reuses_the_official_inputs(self):
        files, regions, frames = c.batch(c.DENSE_PICKERS)
        normal, _, _ = c.batch(c.CASES)
        ends = {"tap": 57, "drag": 62, "boundary": 84, "regrab": 93, "both": 109}
        for name, end in ends.items():
            scene = "light-picker-" + name
            text = files[scene + ".tsv"]
            self.assertEqual(text, files[f"dark-picker-{name}.tsv"])
            rows = [s.split("\t") for s in text.splitlines()]
            ticks = [int(row[1]) for row in rows]
            self.assertEqual(ticks, sorted(ticks))
            self.assertEqual([int(r[1]) for r in rows if r[0] == "capture"], list(range(5, end + 1)))
            pressed = []
            for kind, f, stamp, stage, *args in rows:
                ns = c.nanos(int(f))
                if kind == "capture":
                    self.assertEqual((int(stamp), frames[f"{scene}-{stage}"]), (ns, int(f)))
                else:
                    self.assertEqual(int(stamp), ns // 1_000_000)
                    if stage == "Press":
                        pressed.append((int(f), int(args[0])))
            expected = {"regrab": [(7, 188), (20, 188)], "both": [(7, 188), (18, 532)]}
            self.assertEqual(pressed, expected.get(name, [(7, 188)]))
            self.assertTrue(all(regions[scene + "-idle"][0] <= x < regions[scene + "-idle"][2]
                                for _, x in pressed))
            if name in ("tap", "drag"):
                sparse = normal["light-picker.tsv" if name == "tap" else "light-picker-drag.tsv"]
                self.assertEqual([s for s in text.splitlines() if s.startswith("event\t")],
                                 [s for s in sparse.splitlines() if s.startswith("event\t")])

    def test_dense_picker_requires_all_readings_and_only_the_pressed_wheels_may_change(self):
        scenes = [case for case in c.DENSE_PICKERS if case.name in ("picker-both", "picker-regrab")]
        files, _, frames = c.batch(scenes)
        images = [name + ".png" for name in frames]
        rows = [c.PICKER_HEADER]
        for name, frame in frames.items():
            selected = "16∶30" if frame < 10 else "17∶31" if "-both-" in name and frame > 18 else "17∶30"
            rows.append(f"{name}\t{selected}\t49\t652\t671\t767")
        folder = Path("recording")
        data = {**files, **dict.fromkeys(images, "png"), c.PICKER_FILE: "\n".join(rows)}
        meta = c.reference_metadata(scenes)
        with (patch.object(Path, "iterdir", return_value=[folder / name for name in data]),
              patch.object(Path, "read_text", autospec=True, side_effect=lambda p, **kw: data[p.name]),
              patch.object(Path, "read_bytes", autospec=True, side_effect=lambda p: data[p.name].encode())):
            data["manifest.json"] = json.dumps(dict(meta, sha256=c.fingerprints(folder, list(data))))
            self.assertEqual(c.validate(folder, files, images, meta), meta)
            data[c.PICKER_FILE] = data[c.PICKER_FILE].replace("17∶31", "17∶32")
            with self.assertRaisesRegex(ValueError, "Stale"):
                c.validate(folder, files, images, meta)
        text = "\n".join(rows)
        for bad in (text.rsplit("\n", 1)[0], text + "\n" + rows[-1],
                    text.replace("both-t17\t17∶30", "both-t17\t17∶31"),
                    text.replace("regrab-t23\t17∶30", "regrab-t23\t17∶31")):
            with patch.object(Path, "read_text", return_value=bad), self.assertRaises(ValueError):
                c.picker_values(folder, images)

    def test_picker_readings_cover_both_themes_and_are_fingerprinted(self):
        cases = [case for case in c.CASES if case.page == "NumberPicker"]
        files, regions, _ = c.batch(cases)
        self.assertEqual(len(regions), 22)
        self.assertEqual({tuple(region) for region in regions.values()}, {(20, 205, 345, 619)})
        images = [name + ".png" for name in regions]
        rows = [c.PICKER_HEADER]
        for name in regions:
            value = "17∶30" if name.endswith("-drag-settled") else "16∶30"
            rows.append(f"{name}\t{value}\t50\t650\t670\t780")
        data = dict(files, **{image: "frame" for image in images})
        data[c.PICKER_FILE] = "\n".join(rows)
        folder = Path("recording")
        meta = c.reference_metadata(cases)
        with (patch.object(Path, "iterdir", return_value=[folder / name for name in data]),
              patch.object(Path, "read_text", autospec=True, side_effect=lambda p, **kw: data[p.name]),
              patch.object(Path, "read_bytes", autospec=True, side_effect=lambda p: data[p.name].encode())):
            data["manifest.json"] = json.dumps(dict(meta, sha256=c.fingerprints(folder, list(data))))
            self.assertEqual(c.validate(folder, files, images, meta), meta)
            data[c.PICKER_FILE] = data[c.PICKER_FILE].replace("17∶30", "18∶30")
            with self.assertRaisesRegex(ValueError, "Stale"):
                c.validate(folder, files, images, meta)

    def test_rust_picker_table_is_optional_but_bound_to_every_picker_capture(self):
        first, last = "light-picker-idle", "dark-picker-digits-up-settled"
        images = [first + ".png", last + ".png", "light-slider-idle.png"]
        header = "capture\tselected"
        rows = [last + "\t23∶59", first + "\t00∶01"]
        table = "\n".join([header, *rows])
        folder = Path("native")
        data = dict.fromkeys(images, "png")
        base = {"reference": "d" * 64}
        meta = dict(base, rust="a" * 64)

        def sign():
            keys = set(data) - {"manifest.json"}
            data["manifest.json"] = json.dumps(dict(meta, sha256=c.fingerprints(folder, keys)))

        with (patch.object(Path, "iterdir", side_effect=lambda: [folder / name for name in data]),
              patch.object(Path, "read_text", autospec=True, side_effect=lambda p, **kw: data[p.name]),
              patch.object(Path, "read_bytes", autospec=True, side_effect=lambda p: data[p.name].encode())):
            native = {}
            sign()
            self.assertEqual(c.validate(folder, {}, images, base, readings=native), meta)
            self.assertEqual(native, {})
            data[c.PICKER_FILE] = table
            with self.assertRaisesRegex(ValueError, "Stale"):
                c.validate(folder, {}, images, base)
            sign()
            self.assertEqual(c.validate(folder, {}, images, base, readings=native), meta)
            self.assertEqual(native, {first: "00∶01", last: "23∶59"})
            data[c.PICKER_FILE] = table.replace("23∶59", "23∶58")
            with self.assertRaisesRegex(ValueError, "Changed picker"):
                c.picker_values(folder, images, rust=True,
                                checksum=json.loads(data["manifest.json"])["sha256"][c.PICKER_FILE])
            with self.assertRaisesRegex(ValueError, "Stale"):
                c.validate(folder, {}, images, base)
            del data[c.PICKER_FILE]
            with self.assertRaisesRegex(ValueError, "Stale"):
                c.validate(folder, {}, images, base)
            for bad in (header, table.splitlines()[0] + "\n" + rows[0], table + "\n" + rows[0],
                        table.replace(first, first + ".png"), table.replace(first, "light-slider-idle"),
                        table.replace(header, c.PICKER_HEADER), table + "\t0",
                        table.replace("00∶01", "00:01"), table.replace("23∶59", "24∶00"),
                        table.replace("23∶59", "23∶60")):
                data[c.PICKER_FILE] = bad
                sign()
                with self.subTest(table=bad), self.assertRaises(ValueError):
                    c.validate(folder, {}, images, base)

    def test_png_only_replay_keeps_compose_scores_and_rejects_partial_replacement(self):
        case = next(case for case in c.CASES if case.name == "picker")
        files, regions, frames = c.batch([case])
        images = [name + ".png" for name in regions]
        frame = BytesIO()
        Image.new("RGB", (720, 1563)).save(frame, format="PNG")

        def draw(folder):
            for name in images:
                (folder / name).write_bytes(frame.getvalue())

        def reference(folder):
            draw(folder)
            rows = [f"{name}\t16∶30\t50\t650\t670\t780" for name in frames]
            (folder / c.PICKER_FILE).write_text("\n".join([c.PICKER_HEADER, *rows]), encoding="utf8")

        with TemporaryDirectory() as tmp, redirect_stdout(StringIO()) as output:
            root = Path(tmp)
            compose, rust = root / "compose", root / "rust"
            meta = c.reference_metadata([case])
            c.record(compose, files, images, reference, meta)
            native = dict(meta, rust="a" * 64, reference=c.digest(compose / "manifest.json"))
            c.record(rust, {}, images, draw, native)
            self.assertEqual(c.main(["--output", tmp, "--cases", case.name]), 0)
            result = json.loads((root / "metrics.json").read_text(encoding="utf8"))
            self.assertNotIn("pickerSelection", result)
            self.assertNotIn("Picker selections matched", output.getvalue())
            self.assertEqual(result["scoreTools"], {
                name: c.digest(Path(c.__file__).with_name(name))
                for name in ("controls.py", "control_compare.py")
            })
            for row in result["items"]:
                value = row["pickerValue"]
                self.assertNotIn("match", value)
                self.assertNotIn("rust", value)
                self.assertEqual((value["compose"], value["mae"]), ("16∶30", 0.0))

            # Historical PNGs remain readable, but newly invoking --rust must
            # never silently downgrade a picker recording to an image-only run.
            binary = root / "mock"
            binary.write_bytes(b"old executable")
            previous = {p: p.read_bytes() for p in (root / "metrics.json", rust / "manifest.json")}
            with (patch.object(c, "run", side_effect=lambda *args: draw(args[-1])),
                  self.assertRaisesRegex(ValueError, "--rust.*picker-values")):
                c.main(["--output", tmp, "--cases", case.name, "--rust", str(binary)])
            self.assertEqual({p: p.read_bytes() for p in previous}, previous)

            def broken(folder):
                draw(folder)
                (folder / c.PICKER_FILE).write_text(c.RUST_PICKER_HEADER, encoding="utf8")

            with self.assertRaisesRegex(ValueError, "Missing picker"):
                c.record(rust, {}, images, broken, native)
            self.assertFalse((rust / c.PICKER_FILE).exists())
            self.assertEqual(c.validate(rust, {}, images, native), native)

    def test_picker_readout_change_during_png_checks_preserves_previous_recording(self):
        name = "light-picker-idle"
        images = [name + ".png"]
        frame = BytesIO()
        Image.new("RGB", (720, 1563)).save(frame, format="PNG")
        with TemporaryDirectory() as tmp:
            for side in ("compose", "rust"):
                dest = Path(tmp) / side
                traces = {"scenes.tsv": "scene"} if side == "compose" else {}
                header = c.PICKER_HEADER if traces else c.RUST_PICKER_HEADER
                extra = "\t50\t650\t670\t780" if traces else ""
                table = f"{header}\n{name}\t16∶30{extra}\n"

                def draw(folder):
                    (folder / images[0]).write_bytes(frame.getvalue())
                    (folder / c.PICKER_FILE).write_bytes(table.encode())

                def changed(path, *, validate_only):
                    # A different, still valid TSV cannot be signed as the checked one.
                    result = read_frame(path, validate_only=validate_only)
                    replacement = table.replace("650", "651") if traces else table.replace("16∶30", "16∶31")
                    (path.parent / c.PICKER_FILE).write_bytes(replacement.encode())
                    return result

                c.record(dest, traces, images, draw, {"run": 1})
                saved = {p.name: p.read_bytes() for p in dest.iterdir()}
                read_frame = c.read_frame
                with self.subTest(side=side), patch.object(c, "read_frame", changed):
                    with self.assertRaisesRegex(ValueError, "Changed picker"):
                        c.record(dest, traces, images, draw, {"run": 2})
                    self.assertEqual({p.name: p.read_bytes() for p in dest.iterdir()}, saved)

    def test_picker_replay_reports_actual_values_for_deduplicated_images(self):
        case = next(case for case in c.CASES if case.name == "picker")
        files, regions, frames = c.batch([case])
        images = [name + ".png" for name in regions]
        last = list(frames)[-1]
        image = Image.new("RGB", (720, 1563))

        def draw(dest, header, rows):
            for name in images:
                image.save(dest / name)
            (dest / c.PICKER_FILE).write_text("\n".join([header, *rows]), encoding="utf8")

        def reference(dest):
            draw(dest, c.PICKER_HEADER, [f"{name}\t16∶30\t50\t650\t670\t780" for name in frames])

        def replay(_binary, _mode, _source, dest):
            draw(dest, "capture\tselected", [name + ("\t16∶31" if name == last else "\t16∶30")
                                               for name in reversed(frames)])

        with TemporaryDirectory() as tmp, patch.object(c, "run", replay), redirect_stdout(StringIO()) as output:
            root = Path(tmp)
            binary, html = root / "mock", root / "picker.html"
            binary.write_bytes(b"mock replay")
            c.record(root / "compose", files, images, reference, c.reference_metadata([case]))
            self.assertEqual(c.main(["--output", tmp, "--cases", case.name, "--rust", str(binary),
                                     "--html", str(html)]), 0)
            report = json.loads((root / "metrics.json").read_text(encoding="utf8"))
            self.assertEqual(report["pickerSelection"], dict(
                matched=len(frames) - 1, total=len(frames), mismatches=[
                    dict(name=last, frame=frames[last], compose="16∶30", rust="16∶31")]))
            self.assertIn(f"{last} frame {frames[last]}", output.getvalue())
            self.assertIn(f"{len(frames)-1}/{len(frames)}", output.getvalue())
            payload = html.read_text(encoding="utf8").split("const items=", 1)[1].split(";\nconst $", 1)[0]
            final = json.loads(payload)[-1]
            self.assertEqual(final["imagesAt"], 0)
            self.assertEqual(final["pickerValue"], report["items"][-1]["pickerValue"])
            self.assertEqual(final["pickerValue"]["rust"], "16∶31")
            self.assertFalse(final["pickerValue"]["match"])

            # Recompute without a program, even with a redirected non-Unicode console.
            args = ["--output", tmp, "--cases", case.name, "--html", str(html)]
            original = {p: p.read_bytes() for p in (root / "metrics.json", html)}
            with TextIOWrapper(BytesIO(), encoding="ascii") as stream, redirect_stdout(stream):
                self.assertEqual(c.main(args), 0)
                stream.seek(0)
                self.assertIn("Compose 16:30, Rust 16:31", stream.read())
            self.assertEqual({p: p.read_bytes() for p in original}, original)

            # An incomplete native TSV must fail even when its manifest is current.
            rust = root / "rust"
            table = rust / c.PICKER_FILE
            table.write_text(c.RUST_PICKER_HEADER + "\n", encoding="utf8")
            manifest = rust / "manifest.json"
            data = json.loads(manifest.read_text(encoding="utf8"))
            data["sha256"][c.PICKER_FILE] = c.digest(table)
            manifest.write_text(json.dumps(data), encoding="utf8")
            with self.assertRaisesRegex(ValueError, "Missing picker"):
                c.main(args)
            self.assertEqual({p: p.read_bytes() for p in original}, original)

    def test_picker_comparison_keeps_every_frame_even_for_identical_pngs(self):
        a, b = "light-picker-idle", "light-picker-pressed"
        frames = {a: 5, "light-switch-idle": 5, b: 9}
        readings = {name: dict(compose="16∶30", region=[0, 0, 1, 1]) for name in (a, b)}
        self.assertIsNone(c.compare_selections(readings, {}, frames))
        self.assertNotIn("rust", readings[a])
        with self.assertRaises(ValueError):
            c.compare_selections(readings, {a: "16∶30"}, frames)
        result = c.compare_selections(readings, {b: "16∶31", a: "16∶30"}, frames)
        self.assertEqual(result, dict(matched=1, total=2, mismatches=[
            dict(name=b, frame=9, compose="16∶30", rust="16∶31")]))
        image = (np.zeros((1, 1, 3), dtype=np.uint8), b"png")
        with (patch("control_compare._validate"),
              patch("control_compare._pair", return_value=(image, image))):
            report = c.evaluate(Path("a"), Path("b"), dict.fromkeys(frames, [0, 0, 1, 1]),
                                readings=readings)
        first, other, last = report["items"]
        self.assertTrue(first["pickerValue"]["match"])
        self.assertNotIn("pickerValue", other)
        self.assertFalse(last["pickerValue"]["match"])
        self.assertEqual(last["pickerValue"]["rust"], "16∶31")
        self.assertEqual(last["pickerValue"]["mae"], 0.0)

    def test_picker_rejects_missed_drag_moved_tap_wrong_minute_and_bad_bounds(self):
        tap = "light-picker-settled\t16∶30\t50\t650\t670\t780"
        drag = "light-picker-drag-settled\t17∶30\t50\t650\t670\t780"
        images = ["light-picker-settled.png", "light-picker-drag-settled.png"]
        for rows in ([tap], [tap, tap, drag], [tap, drag.replace("17∶30", "16∶30")],
                     [tap.replace("16∶30", "17∶30"), drag], [tap, drag.replace("17∶30", "17∶31")],
                     [tap, drag.replace("670", "721")]):
            with self.subTest(rows=rows), patch.object(Path, "read_text",
                    return_value="\n".join([c.PICKER_HEADER, *rows])), self.assertRaises(ValueError):
                c.picker_values(Path("recording"), images)

    def test_stale_revision_probe_and_scoring_regions_are_rejected_before_comparison(self):
        meta = c.reference_metadata(c.CASES[:1])
        for key in ("upstream", "harness", "regions"):
            stale = {k: v for k, v in meta.items() if k != key}
            with self.subTest(key=key), patch.object(Path, "read_text", return_value=json.dumps(stale)):
                with self.assertRaisesRegex(ValueError, key):
                    c.validate(Path("old"), {}, [], meta)

    def test_picker_value_is_scored_separately_from_the_wheel(self):
        name = "light-picker-idle"
        a = np.zeros((2, 2, 3), dtype=np.uint8)
        b = a.copy()
        b[1, 1] = [30, 60, 0]
        readings = {name: {"compose": "16∶30", "region": [1, 1, 2, 2]}}
        with patch("control_compare._validate"), patch("control_compare._pair", return_value=((a, b""), (b, b""))):
            report = c.evaluate(Path("a"), Path("b"), {name: [0, 0, 2, 1]}, readings=readings)
        item = report["items"][0]
        self.assertEqual(item["regionMae"], 0.0)
        self.assertEqual(item["pickerValue"], dict(readings[name], mae=30.0, changedPixels=1, maxDelta=60))

    def test_full_sheet_uses_its_own_close_button_after_reselection(self):
        case = next(c for c in c.CASES if c.name == "glass-sheet")
        text, stages = c.trace(case)
        presses = [line.split("\t")[4:6] for line in text.splitlines() if "\tPress\t" in line]
        self.assertEqual(presses[-1], ["59", "91"])
        self.assertLess(stages["reselected"], stages["leaving"])
        self.assertLess(stages["leaving"], stages["restored"])

    def test_sheet_handle_traces_cover_distance_and_velocity_in_both_directions(self):
        for name, handle_y, far, direction in [
            ("sheet-dismiss", 705, True, 0),
            ("half-sheet-rebound", 680, False, 0),
            ("half-sheet-fling", 680, False, 1),
            ("glass-sheet-reverse", 21, True, -1),
        ]:
            with self.subTest(name=name):
                case = next(case for case in c.CASES if case.name == name)
                self.assertEqual(case.page, "BottomSheet")
                text, stages = c.trace(case)
                rows = (line.split("\t") for line in text.splitlines())
                events = [row for row in rows if row[0] == "event" and int(row[1]) > stages["settled"]]
                move, down, *drag, up = events
                self.assertEqual([move[3], down[3], up[3]], ["Move", "Press", "Release"])
                self.assertEqual(down[4:6], ["360", str(handle_y)])
                self.assertEqual(move[4:6], down[4:6])
                self.assertEqual(up[4:6], drag[-1][4:6])
                self.assertTrue(all(row[3:5] == ["Move", "360"] for row in drag))
                self.assertEqual([int(row[1]) for row in drag],
                                 list(range(stages["grip"] + 1, stages["drag"] + 1)))
                self.assertEqual(stages["release"], int(up[1]))
                self.assertEqual(stages["release"] - stages["drag"], 1 if direction else 8)
                self.assertEqual(stages["result"] - stages["release"], 48)
                ys = [handle_y] + [int(row[5]) for row in drag]
                self.assertTrue(all(case.bounds[1] <= y < case.bounds[3] for y in ys))
                self.assertEqual(ys[-1] - handle_y > 150 * 1.75, far)
                if direction:
                    self.assertGreater(direction * (ys[-1] - ys[-2]) * 60, 800 * 1.75)
                if direction < 0:
                    self.assertLess(stages["turn"], stages["drag"])
                    self.assertGreater(max(ys), ys[-1])

    def test_duplicate_scene_is_refused(self):
        with self.assertRaises(ValueError):
            c.batch([c.CASES[0]] * 2)

    def test_glass_action_opens_the_row_holds_move_and_restores_navigation(self):
        case = next(case for case in c.CASES if case.name == "glass-action")
        text, stages = c.trace(case)
        self.assertEqual((case.page, case.bounds), ("Glass Component", c.BAR))
        events = [line.split("\t") for line in text.splitlines() if line.startswith("event\t")]
        wheels = [(int(row[1]), int(row[7])) for row in events if row[3] == "Scroll"]
        self.assertEqual([lines for _, lines in wheels], [3, 3])
        self.assertGreater(wheels[1][0] - wheels[0][0], 6)
        toggles = [(int(row[1]), tuple(map(int, row[4:6]))) for row in events
                   if row[3] in ("Press", "Release")]
        (enable, first), (enabled, _), (down, point), (up, end), (disable, last), (off, _) = toggles
        self.assertEqual(first, (627, 1233))
        self.assertEqual(last, first)
        self.assertEqual(point, (288, 1478))
        self.assertEqual(end, point)
        self.assertGreaterEqual(up - down, 18)
        self.assertEqual(stages["release"], up)
        timeline = [wheels[1][0], stages["navigation"], enable, enabled, stages["closing"],
                    stages["entering"], stages["idle"], down, stages["pressing"],
                    stages["pressed"], up, stages["early"], stages["middle"], stages["settled"],
                    disable, off, stages["leaving"], stages["restored"]]
        self.assertEqual(timeline, sorted(set(timeline)))

    def test_hashes_cover_traces_and_reject_stale_results(self):
        with TemporaryDirectory() as tmp:
            dest = Path(tmp)
            traces, images = {"light-s.tsv": "original"}, ["light-s-idle.png"]
            meta = {"rev": "one"}
            frame = Image.new("RGB", (720, 1563))
            c.record(dest, traces, images, lambda d: frame.save(d / images[0]), meta)
            c.validate(dest, traces, images, meta)
            with self.assertRaises(ValueError):
                c.validate(dest, traces, images, {"rev": "two"})
            with self.assertRaises(ValueError):
                c.validate(dest, {"light-s.tsv": "another"}, images, meta)
            (dest / images[0]).write_bytes(b"changed")
            with self.assertRaises(ValueError):
                c.validate(dest, traces, images, meta)

    def test_invalid_last_frame_or_mutated_input_preserves_previous_recording(self):
        with TemporaryDirectory() as tmp:
            dest = Path(tmp)
            names = ["light-s-idle.png", "light-s-settled.png"]
            traces = {"light-s.tsv": "original"}
            frame = Image.new("RGB", (720, 1563))

            def draw(folder):
                for name in names:
                    frame.save(folder / name)

            c.record(dest, traces, names, draw, {"rev": "one"})
            before = {p.name: p.read_bytes() for p in dest.iterdir()}
            for filename, message in ((names[-1], "PNG"), ("light-s.tsv", "trace")):
                def faulty(folder):
                    draw(folder)
                    (folder / filename).write_bytes(b"changed")

                with self.subTest(file=filename), self.assertRaisesRegex(ValueError, message):
                    c.record(dest, traces, names, faulty, {"rev": "two"})
                self.assertEqual({p.name: p.read_bytes() for p in dest.iterdir()}, before)

    def test_reuse_checks_the_binary_hash_format_and_trace_inventory(self):
        with TemporaryDirectory() as tmp:
            dest = Path(tmp)
            name = "light-s-idle.png"
            frame = Image.new("RGB", (720, 1563))
            base = {"reference": "b" * 64}
            info = dict(base, rust="a" * 64)
            c.record(dest, {}, [name], lambda d: frame.save(d / name), info)
            self.assertEqual(c.validate(dest, {}, [name], base), info)
            with self.assertRaisesRegex(ValueError, "Stale"):
                c.validate(dest, {}, [name], dict(base, rust="f" * 64))
            extra = dest / "obsolete.TSV"
            extra.touch()
            with self.assertRaisesRegex(ValueError, "unexpected"):
                c.validate(dest, {}, [name], base)
            extra.unlink()
            path = dest / "manifest.json"
            stored = json.loads(path.read_text(encoding="utf8"))
            for malformed in (None, 1, "", "z" * 64):
                path.write_text(json.dumps(dict(stored, rust=malformed)), encoding="utf8")
                with self.subTest(rust=malformed), self.assertRaisesRegex(ValueError, "fingerprint"):
                    c.validate(dest, {}, [name], base)

    def test_changed_replay_inputs_are_not_published(self):
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            binary = root / "mock"
            binary.write_bytes(b"dummy")
            files, regions, _ = c.batch(c.CASES[:1])
            images = [stem + ".png" for stem in regions]
            frame = Image.new("RGB", (720, 1563))

            def draw(folder):
                for name in images:
                    frame.save(folder / name)

            compose = root / "compose"
            meta = c.reference_metadata(c.CASES[:1])
            c.record(compose, files, images, draw, meta)

            def replay(_binary, _mode, source, dest):
                draw(dest)
                (source / "scenes.tsv").write_bytes(b"changed")

            with patch.object(c, "run", replay), self.assertRaisesRegex(ValueError, "trace"):
                c.main(["--output", tmp, "--rust", str(binary), "--cases", c.CASES[0].name])
            self.assertFalse((root / "rust/manifest.json").exists())
            self.assertFalse((root / "metrics.json").exists())

    def test_report_cannot_overwrite_inputs_or_metrics(self):
        with TemporaryDirectory() as tmp, redirect_stderr(StringIO()):
            for name in ("compose/scenes.tsv", "rust/manifest.json", "metrics.json"):
                with self.subTest(path=name), self.assertRaises(SystemExit) as error:
                    c.main(["--output", tmp, "--html", str(Path(tmp) / name)])
                self.assertEqual(error.exception.code, 2)

    def test_report_cannot_overwrite_programs_or_add_untracked_recording_files(self):
        with TemporaryDirectory() as tmp, redirect_stderr(StringIO()):
            root = Path(tmp)
            binary = root / "desktop.exe"
            gradle = root / "gradle.bat"
            for output in (binary, gradle, root / "compose/extra.TSV", root / "rust/extra.tsv"):
                with self.subTest(output=output), self.assertRaises(SystemExit) as error:
                    c.main(["--output", tmp, "--rust", str(binary), "--gradle", str(gradle),
                            "--html", str(output)])
                self.assertEqual(error.exception.code, 2)
            self.assertEqual(list(root.iterdir()), [])

    def test_partial_capture_does_not_publish_a_manifest(self):
        with TemporaryDirectory() as tmp:
            dest = Path(tmp)
            with self.assertRaises(ValueError):
                c.record(dest, {}, ["bad.png"], lambda d: None, {})
            self.assertFalse((dest / "manifest.json").exists())


if __name__ == "__main__":
    unittest.main()
