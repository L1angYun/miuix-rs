# SPDX-License-Identifier: GPL-3.0-only
"""Exercise paired timing and offline verification without invoking Rust."""
from contextlib import redirect_stdout
import csv
import io
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

import easing_bench as bench


def record(args, *, stdout, **kwargs):
    if args[1:] == ["--audit"]:
        stdout.write(b"x_bits,y_bits\n")
        for bits in bench.audit_grid():
            stdout.write(f"{bits},{bits}\n".encode())
        return
    ns = {"A": 100, "B": 75, "C": 50}[args[0].name]
    stdout.write((bench.FIELDS + "\n").encode())
    for key, counts in bench.WORK.items():
        widget = key == "widget90"
        fields = ",".join(map(str, counts))
        inputs = "frames3to22" if widget else "a" * 16
        for i in range(9):
            elapsed = counts[0] * (ns if i else 10000)
            stdout.write(f"{key},{i},{fields},{inputs},{'c'*16},{12 if widget else ''},{elapsed}\n".encode())


class EasingBenchTest(unittest.TestCase):
    def test_paired_medians_and_verification(self):
        with TemporaryDirectory() as temp, redirect_stdout(io.StringIO()):
            root = Path(temp)
            for name in "ABC":
                (root / name).write_bytes(name.encode())
            argv = ["bench", *(str(root / name) for name in "ABC"), "--output", temp]
            with patch("sys.argv", argv), patch("subprocess.run", record):
                bench.main()
            folder, = root.glob("easing-*")
            bench.verify(folder)
            with (folder / "summary.csv").open(encoding="utf-8") as f:
                rows = list(csv.DictReader(f))
            self.assertEqual(len(rows), 33)
            self.assertEqual(rows[0]["paired_runs"], "12")
            self.assertEqual(float(rows[0]["median_delta_pct"]), -25)
            self.assertEqual(float(rows[2]["median_delta_pct"]), -50)
            # Changing one outlier preserves the medians but invalidates the recording.
            raw = folder / "000-A.csv"
            raw.write_bytes(raw.read_bytes().replace(b"327680000", b"327680001", 1))
            with self.assertRaisesRegex(ValueError, "raw samples"):
                bench.verify(folder)

    def test_balanced_order(self):
        self.assertEqual(bench.schedule("AB", 4), ["AB", "BA", "BA", "AB"])
        with self.assertRaises(ValueError):
            bench.schedule("ABC", 10)

    def test_endpoints_keep_their_bits(self):
        rows = [{"x_bits": x, "y_bits": x} for x in bench.audit_grid()]
        rows[1]["y_bits"] = "00000000"  # -0.0 changed to +0.0
        with self.assertRaisesRegex(ValueError, "endpoint"):
            bench.audit(rows)
