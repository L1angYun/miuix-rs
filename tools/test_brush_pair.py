# SPDX-License-Identifier: GPL-3.0-only
"""Check the BRUSH1 protocol, paired measurements and offline replay without a GPU."""
from contextlib import redirect_stderr, redirect_stdout
import csv
import io
import json
import os
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

import brush_pair


def transcript(case="scan33", frames=64, new=False):
    sources, draws, replace = brush_pair.CASES[case]
    lines = [
        "running 1 test",
        "test gpu::pressure::brush_pressure ... ",
        'BRUSH1 adapter AdapterInfo { name: "GPU", device_type: DiscreteGpu, backend: Vulkan }',
        f"BRUSH1 case {case} {sources} {draws} {replace} 64 {frames}",
    ]
    calls = max(replace, 1 if new else draws)
    for index in range(frames):
        elapsed = 2_000_000 if new else 4_000_000
        lines.append(f"BRUSH1 row {index} {calls} {65536*calls} 0 500000 500000 900000 {elapsed}")
    lines.extend(["ok", "", "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; "
                  "123 filtered out; finished in 0.42s"])
    return "\r\n".join(lines) + "\r\n"


class PressureTest(unittest.TestCase):
    def setUp(self):
        temp = TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        root = Path(temp.name).resolve()
        self.old, self.new = root / "old build", root / "new build.exe"
        self.old.write_bytes(b"old")
        self.new.write_bytes(b"new")
        self.dest = root / "raw samples"
        self.args = [str(self.old), str(self.new), "--output", str(self.dest),
                     "--rounds", "2", "--frames", "64", "--cases", "scan33"]
        run = patch("brush_pair.subprocess.run", side_effect=self.record)
        self.run = run.start()
        self.addCleanup(run.stop)

    def record(self, command, **options):
        self.assertEqual(command[1:6], ["gpu::pressure::brush_pressure", "--exact",
                                       "--ignored", "--nocapture", "--test-threads=1"])
        self.assertEqual(options["creationflags"], getattr(subprocess, "CREATE_NO_WINDOW", 0))
        env = options["env"]
        self.assertEqual(env["MIUIX_BRUSH_FRAMES"], "64")
        raw = transcript(env["MIUIX_BRUSH_CASE"], new=command[0] == self.new)
        return subprocess.CompletedProcess(command, 0, stdout=raw.encode(), stderr=b"")

    @staticmethod
    def invoke(args):
        with redirect_stdout(io.StringIO()), redirect_stderr(io.StringIO()):
            brush_pair.main(args)

    def test_balanced_order_throughput_and_phase_counts(self):
        self.invoke(self.args + ["pulse64"])
        self.assertEqual([call.args[0][0] for call in self.run.call_args_list],
                         [self.old, self.new, self.new, self.old,
                          self.new, self.old, self.old, self.new])
        folder = next(self.dest.iterdir())
        meta = json.loads((folder / "metrics.json").read_text(encoding="utf-8"))
        case = meta["cases"]["scan33"]
        self.assertEqual(case["by_order"]["AB"]["pairs"], 1)
        self.assertEqual(case["by_order"]["BA"]["pairs"], 1)
        self.assertEqual(case["pooled_frames"]["B"]["frames"], 128)
        self.assertEqual(case["pooled_frames"]["B"]["draws_s"], 16500)
        self.assertEqual(case["pooled_frames"]["B"]["payload_MiB_s"], 31.25)
        self.assertEqual(case["pooled_frames"]["B"]["other_ms"], .1)
        change = case["all_pairs"]["median_paired_delta"]
        self.assertEqual(change["mean_ms_saved"], 2)
        self.assertEqual(change["draws_s_gain_pct"], 100)
        self.assertEqual(change["uploads_frame_saved"], 32)
        with (folder / "phases.csv").open(encoding="utf-8", newline="") as f:
            pulse = {r["phase"]: int(r["frames"]) for r in csv.DictReader(f)
                     if r["case"] == "pulse64" and r["build"] == "A" and r["repeat"] == "1"}
        self.assertEqual(pulse, {"pulse": 2, "restore": 2, "settle": 2, "post": 58})

    def test_pooled_tail_uses_individual_frames(self):
        def alternating(command, **options):
            result = self.record(command, **options)
            if self.run.call_count > 2:
                result.stdout = result.stdout.replace(b" 4000000", b" 2000000")
            return result

        self.run.side_effect = alternating
        self.invoke(self.args)
        meta = json.loads(next(self.dest.glob("*/metrics.json")).read_text(encoding="utf-8"))
        report = meta["cases"]["scan33"]["pooled_frames"]["A"]
        self.assertEqual(report["p95_ms"], 4)
        self.assertEqual(report["p50_ms"], 3)
        self.assertEqual(report["draws_s"], 11000)

    def test_case_matrix_and_exact_percentiles(self):
        for case in brush_pair.CASES:
            _, rows = brush_pair.parse(transcript(case), case, 64)
            if case == "reverse33":
                self.assertEqual([r["phase"] for r in rows[:2]], ["forward", "reverse"])
            rows[-3]["total_ns"] = 8_000_000
            rows[-2]["total_ns"] = rows[-1]["total_ns"] = 9_000_000
            self.assertEqual(brush_pair.stats(rows)["p95_ms"], 4)
            rows[-4]["total_ns"] = 7_000_000
            self.assertEqual(brush_pair.stats(rows)["p95_ms"], 7)

    def test_malformed_or_failed_samples_are_rejected(self):
        valid = transcript()
        row = "0 33 2162688 0 500000 500000 900000 4000000"
        for old, new in [
            ("ok. 1 passed; 0 failed", "FAILED. 0 passed; 1 failed"),
            ("gpu::pressure::brush_pressure", "another_test"),
            ("DiscreteGpu", "Cpu"), ("BRUSH1 case", "BRUSH2 case"),
            ("scan33 33 33 0 64 64", "scan33 33 33 0 1 64"),
            ("row 63 ", "row 62 "), ("BRUSH1 row 0", "skipped row 0"),
            (row, "0 33 2162688 0 0 0 0 0"), (row, "0 33 2162688 0 0 1 1 1"),
            (row, "0 33 2162687 0 0 1 1 2"), (row, "0 34 2228224 0 0 1 1 2"),
            (row, "0 33 2162688 0 -1 1 1 1"), (row, "0 33 2162688 0 0 1 2"),
        ]:
            with self.subTest(old=old, new=new), self.assertRaises(ValueError):
                brush_pair.parse(valid.replace(old, new, 1), "scan33", 64)
        with self.assertRaises(ValueError):
            brush_pair.parse(valid + "BRUSH1 row 64 0 0 0 0 0 0 1\n", "scan33", 64)
        with self.assertRaises(ValueError):
            brush_pair.parse(transcript("replace1").replace("32 2097152", "0 0"), "replace1", 64)

    def test_invalid_options_do_not_launch(self):
        for extra in [["--rounds", "1"], ["--rounds", "34"], ["--frames", "65"],
                      ["--frames", "0"], ["--frames", "3648"], ["scan33"]]:
            with self.subTest(extra=extra), self.assertRaises(SystemExit):
                self.invoke(self.args + extra)
        with self.assertRaises(SystemExit):
            self.invoke([str(self.old), str(self.old), *self.args[2:]])
        demo = self.old.parent / "miuix-desktop.exe"
        demo.write_bytes(b"demo")
        with self.assertRaises(SystemExit):
            self.invoke([str(demo), *self.args[1:]])
        self.run.assert_not_called()

    def test_drift_or_changed_build_does_not_publish(self):
        def altered(command, **kwargs):
            result = self.record(command, **kwargs)
            if command[0] == self.new:
                if reason == "adapter":
                    result.stdout = result.stdout.replace(b"Vulkan", b"Metal")
                elif reason == "short":
                    result.stdout = result.stdout[:300]
                else:
                    self.old.write_bytes(b"rebuilt")
            return result

        self.run.side_effect = altered
        for reason in ("adapter", "short", "rebuilt"):
            with self.subTest(reason=reason), self.assertRaises(ValueError):
                self.invoke(self.args)
        self.assertFalse(list(self.dest.glob("*/metrics.json")))

    def test_failure_keeps_diagnostics_and_does_not_replace_prior_result(self):
        self.invoke(self.args)
        original = next(self.dest.glob("*/metrics.json"))
        saved = original.read_bytes()
        for failure in [subprocess.CompletedProcess([], 1, stdout=b"partial", stderr=b"error"),
                        subprocess.TimeoutExpired([], 600, output=b"partial", stderr=b"error")]:
            self.run.side_effect = [failure]
            with self.assertRaises(RuntimeError):
                self.invoke(self.args)
        self.assertEqual(list(self.dest.glob("*/metrics.json")), [original])
        self.assertEqual(original.read_bytes(), saved)
        self.assertEqual([p.read_bytes() for p in self.dest.glob("*/*.stderr")], [b"error"] * 2)

    def test_offline_verification_never_executes_and_detects_edits(self):
        self.invoke([str(self.old), str(self.old), *self.args[2:], "--allow-self"])
        folder = next(self.dest.iterdir())
        self.run.reset_mock()
        self.old.unlink()
        verify = ["--verify", str(folder)]
        self.invoke(verify)
        for name in ("scan33-01-A.log", "scan33-01-A.csv", "runs.csv", "phases.csv", "pairs.csv"):
            path = folder / name
            saved = path.read_bytes()
            path.write_bytes(saved + b"\n")
            with self.subTest(name=name), self.assertRaises(ValueError):
                self.invoke(verify)
            path.write_bytes(saved)
        summary = folder / "metrics.json"
        meta = json.loads(summary.read_text(encoding="utf-8"))
        self.assertTrue(meta["self_check"])
        meta["cases"]["scan33"]["pooled_frames"]["A"]["uploads"] += 1
        summary.write_text(json.dumps(meta), encoding="utf-8")
        with self.assertRaises(ValueError):
            self.invoke(verify)
        self.run.assert_not_called()


if __name__ == "__main__":
    unittest.main()
