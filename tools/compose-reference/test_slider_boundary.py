# SPDX-License-Identifier: GPL-3.0-only
"""Trace integrity and comparison checks without running Rust, Java or Gradle."""

from contextlib import redirect_stdout
from io import StringIO
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

import slider_boundary as s


def sample():
    lines = ["\t".join(s.HEADER)]
    for c in s.cases():
        size = ["28", "128"] if c["kind"] == "v" else ["128", "28"]
        lines.append("\t".join([c["name"], *size, c["x"], c["y"], c["x"], c["y"], "finish"]))
    return "\n".join(lines) + "\n"


class SliderBoundaryTests(unittest.TestCase):
    def setUp(self):
        tmp = TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.folder = self.root / "compose"
        self.folder.mkdir()
        self.trace = self.folder / "trace.tsv"
        self.data = sample()
        self.trace.write_text(self.data, encoding="utf-8")
        manifest = dict(**s.versions(), tsv=s.capture.digest(self.trace))
        (self.folder / "manifest.json").write_text(json.dumps(manifest), encoding="utf-8")

    def test_order_geometry_and_completion(self):
        lines = self.data.splitlines(keepends=True)
        for bad in (self.data.replace("102\t14", "101\t14", 1),
                    self.data.replace("128\t28", "28\t128", 1),
                    self.data.replace("finish", "", 1),
                    self.data.replace("finish", "finish,finish", 1),
                    "".join(lines[:-1]), self.data + lines[1],
                    "".join([lines[0], lines[2], lines[1], *lines[3:]])):
            self.trace.write_text(bad, encoding="utf-8")
            with self.assertRaises(ValueError):
                s.load(self.trace)

    def test_callback_shape_and_finite_bits(self):
        for event in ("change:7fc00000", "change:00", "change:00000000:00000000",
                      "change:7f800000", "change:3f80000Z", "unexpected:00000000"):
            self.trace.write_text(self.data.replace("finish", event + ",finish", 1), encoding="utf-8")
            with self.assertRaises(ValueError):
                s.load(self.trace)
        row = next(r for r in self.data.splitlines() if r.startswith("range-rtl-out\t"))
        paired = row.replace("finish", "change:3e800000:3f59999a,finish")
        self.trace.write_text(self.data.replace(row, paired), encoding="utf-8")
        self.assertEqual(s.load(self.trace)["range-rtl-out"], ["change:3e800000:3f59999a", "finish"])

    def test_exact_callback_sequence_including_one_ulp(self):
        before = {"tap": ["change:3f800000", "finish"]}
        for events in (["finish"], ["change:3f800001", "finish"],
                       ["change:3f800000", "change:3f800000", "finish"]):
            report = s.compare(before, {"tap": events})
            self.assertEqual(report["identical"], 0)
            self.assertEqual(report["differences"][0]["compose"][0]["values"], [1.])

    def test_stale_recordings(self):
        info = s.versions()
        s.check_reference(self.folder, info)
        for field in ("upstream", "kotlin", "inputs", "runner", "harness"):
            with self.assertRaises(ValueError):
                s.check_reference(self.folder, {**info, field: "modified"})
        self.trace.write_text(self.data + "extra", encoding="utf-8")
        with self.assertRaises(ValueError):
            s.check_reference(self.folder, info)

    def test_recorded_mode_uses_only_the_supplied_executable(self):
        binary = self.root / "fake"
        binary.write_bytes(b"rust")
        for status in (0, 1):
            out = self.root / f"result-{status}"
            def run(argv, stdout, **kwargs):
                self.assertEqual(argv, [binary.resolve(), s.INPUT])
                stdout.write(self.data.replace("finish", "change:41400000,finish", status).encode())
            with patch.object(s.subprocess, "run", side_effect=run) as called, redirect_stdout(StringIO()):
                result = s.main(["--recorded", str(self.folder), "--rust", str(binary), "--output", str(out)])
                called.assert_called_once()
            self.assertEqual(result, status)
            report = json.loads((out / "metrics.json").read_text(encoding="utf-8"))
            self.assertEqual(report["identical"], 13-status)
            self.assertEqual(report["rustTsv"], s.capture.digest(out / "rust/trace.tsv"))

    def test_source_mode_uses_a_separate_probe_and_checks_its_digest(self):
        def prepare(source, build):
            self.assertNotEqual(source, build)
            (build / "example/shared/src/desktopMain/kotlin").mkdir(parents=True)

        def compile_reference(build, gradle, offline):
            self.assertTrue(offline)
            app = build / "example/shared"
            self.assertEqual((app / "src/desktopMain/kotlin" / s.PROBE.name).read_bytes(), s.PROBE.read_bytes())
            (app / "reference.args").write_text("-cp\napp.jar\nDesktopReferenceKt\n", encoding="utf-8")

        def launch(java, argfile, cases, tsv, cwd):
            self.assertEqual(cases, s.INPUT)
            args = (cwd / argfile[1:]).read_text(encoding="utf-8").splitlines()
            self.assertEqual(args, ["-cp", "app.jar", "SliderBoundaryProbe"])
            tsv.write_text(self.data, encoding="utf-8")

        out = self.root / "result"
        args = ["--source", str(self.root), "--offline", "--output"]
        with (patch.object(s.capture, "TARGET", self.root / "target"),
              patch.object(s.subprocess, "check_output", return_value=s.capture.REVISION),
              patch.object(s.capture, "prepare", side_effect=prepare),
              patch.object(s.capture, "check_prepared"),
              patch.object(s.capture, "compile_reference", side_effect=compile_reference),
              patch.object(s.capture, "run", side_effect=launch),
              redirect_stdout(StringIO())):
            self.assertEqual(s.main([*args, str(out)]), 0)
            s.check_reference(out / "compose", s.versions())
            next((self.root / "target").rglob(s.PROBE.name)).write_text("stale", encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "Modified"):
                s.main([*args, str(self.root / "stale")])


if __name__ == "__main__":
    unittest.main()
