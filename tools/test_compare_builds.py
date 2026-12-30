# SPDX-License-Identifier: GPL-3.0-only
"""Test the build comparison without launching an executable or opening a window."""
from contextlib import redirect_stderr, redirect_stdout
import csv
import hashlib
import io
import json
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

import compare_builds


class ComparisonTest(unittest.TestCase):
    def setUp(self):
        temp = TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        root = Path(temp.name).resolve()
        self.old, self.new = root / "build old.exe", root / "build new.exe"
        self.old.write_bytes(b"old")
        self.new.write_bytes(b"new")
        self.output = root / "report and samples"
        self.summary = self.output / "metrics.json"
        self.args = [str(self.old), str(self.new), "--output", str(self.output),
                     "--scenes", "icons", "glass", "--frames", "4", "--rounds", "2"]
        mock = patch("compare_builds.subprocess.run", side_effect=self.sample)
        self.run_mock = mock.start()
        self.addCleanup(mock.stop)

    def sample(self, command, **options):
        binary, flag, file, frames, *scene = command
        self.assertEqual((flag, frames), ("--benchmark", "--frames=4"))
        self.assertEqual(options["creationflags"], getattr(subprocess, "CREATE_NO_WINDOW", 0))
        self.assertNotIn("--compare-blur", scene)
        self.assertFalse(file.exists())
        times = [1, 2, 3, 4] if "-0-" in file.name else [10, 10, 10, 100]
        times = [n * 1_000_000 for n in times]
        if binary == self.new:
            times = [500_000, 500_000, 16_666_666, 16_666_667]
        fields = ("frame ui_ns submit_ns wait_ns total_ns shapes uploads upload_pixels "
                  "frees repaint_ns passes managed_bytes full_first replay_draw_ns").split()
        with file.open("w", encoding="utf-8", newline="") as out:
            out.write("# GPU, compare_blur=false\n# warm, allocated_bytes=42\n")
            writer = csv.writer(out)
            if binary == self.new:
                fields.extend(["blur_texture_pixels", *compare_builds.benchmark.FILTER_FIELDS])
            writer.writerow(fields)
            for i, ns in enumerate(times):
                ui = ns // 4
                # The peak occurs mid-run and differs between rounds.
                peak = 128 if "-0-" in file.name else 256
                delay = [0, 10, compare_builds.benchmark.NO_REPAINT_NS, 0][i]
                row = [i, ui, 1, ns - ui - 1, ns, 1, int(i == 1), peak if i == 1 else 0,
                       0, delay, 1 + int(i == 0), peak if i == 1 else 32, 0, 0]
                if binary == self.new:
                    row.extend([1000, 1, 1, 1, 2, 1, 3, 1, 4])
                writer.writerow(row)
        return subprocess.CompletedProcess(command, 0, stderr=b"")

    def compare(self, *extra):
        with redirect_stdout(io.StringIO()), redirect_stderr(io.StringIO()):
            compare_builds.main([*self.args, *extra])
        return json.loads(self.summary.read_text(encoding="utf-8"))

    def test_alternation_pooled_latency_exact_budget_and_filter_coverage(self):
        result = self.compare()
        commands = [call.args[0] for call in self.run_mock.call_args_list]
        self.assertEqual([c[0] for c in commands],
                         [self.old, self.new, self.new, self.old,
                          self.new, self.old, self.old, self.new])
        self.assertEqual([c[4:] for c in commands],
                         [["--page=1", "--scroll"]] * 4 + [["--route=Glass Component"]] * 4)
        scene = result["scenes"]["icons"]
        self.assertEqual(scene["old"]["frame_ms"], {"median": 7, "p95": 100})
        self.assertEqual(scene["old"]["ui_ms"], {"median": 1.75, "p95": 25})
        self.assertEqual(scene["old"]["over_60hz_budget"], 1)
        self.assertIsNone(scene["old"]["filter_pixels"])
        self.assertEqual(scene["new"]["frames"], 8)
        self.assertEqual(scene["new"]["over_60hz_budget"], 2)
        self.assertEqual(scene["new"]["filter_pixels"], 80)
        self.assertEqual(result["sha256"]["new"], hashlib.sha256(b"new").hexdigest())
        folder = self.output / result["csv_dir"]
        self.assertEqual(len(list(folder.glob("*.csv"))), 8)
        for run in scene["runs"]:
            content = (folder / run["csv"]).read_bytes()
            self.assertEqual(run["sha256"], hashlib.sha256(content).hexdigest())

    def test_comparison_preserves_uploads_peak_bytes_repaints_and_timing_breakdown(self):
        scene = self.compare()["scenes"]["icons"]
        for build in ("old", "new"):
            report = scene[build]
            self.assertEqual(report["peak_managed_bytes"], 256)
            self.assertEqual(report["uploads"], 2)
            self.assertEqual(report["upload_pixels"], 384)
            self.assertEqual(report["multi_pass_frames"], 2)
            self.assertEqual(report["repaint_frames"],
                             {"immediate": 4, "delayed": 2, "sleeping": 2})
            self.assertEqual(report["submit_ms"]["median"], 1e-6)
        self.assertAlmostEqual(scene["old"]["wait_ms"]["median"], 5.249999)
        self.assertAlmostEqual(scene["old"]["wait_ms"]["p95"], 74.999999)

    def test_missing_or_failed_rerun_cannot_publish_or_reuse_old_csv(self):
        previous = self.compare()
        for status, error in [(0, FileNotFoundError), (1, RuntimeError)]:
            self.run_mock.side_effect = None
            self.run_mock.return_value = subprocess.CompletedProcess([], status, stderr=b"failed")
            with self.assertRaises(error):
                self.compare()
            self.assertEqual(json.loads(self.summary.read_text(encoding="utf-8")), previous)
            self.assertEqual({p.name for p in self.output.iterdir()},
                             {"metrics.json", previous["csv_dir"]})

    def test_invalid_sample_different_adapter_or_changed_executable_aborts(self):
        def altered(command, **options):
            result = self.sample(command, **options)
            if command[0] == self.new:
                file = command[2]
                text = file.read_text(encoding="utf-8")
                if case == "short":
                    file.write_text("\n".join(text.splitlines()[:-1]), encoding="utf-8")
                elif case == "adapter":
                    file.write_text(text.replace("GPU", "Other"), encoding="utf-8")
                else:
                    self.old.write_bytes(b"rebuilt")
            return result

        self.run_mock.side_effect = altered
        for case in ("short", "adapter", "rebuilt"):
            with self.subTest(case=case), self.assertRaises(ValueError):
                self.compare()
            self.assertFalse(self.summary.exists())
            self.assertEqual(list(self.output.iterdir()), [])

    def test_trace_cycles_must_be_complete_before_starting_any_scene(self):
        for name, frames in (("licenses-a11y", 12), ("icon-clear", 4)):
            with self.subTest(name=name), self.assertRaises(SystemExit):
                self.compare("--scenes", "icons", name, "--frames", str(frames))
        self.run_mock.assert_not_called()

    def test_invalid_arguments_do_not_start_measurement(self):
        for key, value in [("--rounds", "0"), ("--frames", "0"), ("--frames", "3601")]:
            with self.assertRaises(SystemExit):
                self.compare(key, value)
        self.run_mock.assert_not_called()


if __name__ == "__main__":
    unittest.main()
