# SPDX-License-Identifier: GPL-3.0-only
"""Overlay observation and archive tests. No JVM, Git checkout or network."""
from contextlib import redirect_stdout
from hashlib import sha256
import io
import json
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

import overlay_opening as opening


TSV = """scene\tstage\telapsedMs\tinput\tLoading\tReady\tComplete
dialog\tbefore\t32\tLoading\t0\t0\t0
dialog\tfirst\t48\tReady\t0\t1\t0
dialog\tidle\t480\tReady\t0\t1\t0
dialog\tafter\t512\tComplete\t0\t0\t1
bottomSheet\tbefore\t32\tLoading\t0\t0\t0
bottomSheet\tfirst\t48\tReady\t0\t1\t0
bottomSheet\tidle\t768\tReady\t0\t1\t0
bottomSheet\tafter\t800\tComplete\t0\t0\t1
listPopup\tbefore\t48\tLoading\t0\t0\t0
listPopup\tfirst\t64\tReady\t0\t1\t0
listPopup\tidle\t512\tReady\t0\t1\t0
listPopup\tafter\t544\tComplete\t0\t0\t1
"""


class OpeningTests(unittest.TestCase):
    def test_check_rejects_changed_upstream_before_gradle(self):
        with TemporaryDirectory() as tmp, patch.object(opening.capture, "check_prepared"), \
                patch.object(opening.capture, "run") as run:
            test = Path(tmp) / opening.TEST
            test.parent.mkdir(parents=True)
            test.write_bytes(b"changed")
            with self.assertRaisesRegex(ValueError, "upstream test"):
                opening.main(["--build", tmp, "--check"])
            run.assert_not_called()

    def test_utf8_bom_crlf_and_different_test_order(self):
        lines = TSV.splitlines()
        reordered = lines[:1] + lines[9:] + lines[1:9]
        data = "\r\n".join(reordered).encode("utf-8-sig")
        result = opening.trace(data)
        self.assertEqual(result["observations"], 12)
        self.assertEqual(result["elapsedMs"]["listPopup"]["first"], 64)
        self.assertEqual(result["trace"], sha256(data).hexdigest())

    def test_missing_duplicate_reordered_unknown(self):
        lines = TSV.splitlines()
        for data in [lines[1:], lines[:-1], lines + lines[1:2],
                     lines[:1] + lines[2:4] + lines[1:2] + lines[4:],
                     TSV.replace("dialog", "popup").splitlines()]:
            with self.subTest(data=data), self.assertRaises(ValueError):
                opening.trace("\n".join(data).encode())

    def test_clock_and_semantics(self):
        for old, new in [("before\t32", "before\t16"), ("first\t64", "first\t80"),
                         ("idle\t480", "idle\t528"), ("first\t48\tReady", "first\t48\tLoading"),
                         ("Ready\t0\t1", "Ready\t1\t1"), ("Complete\t0\t0\t1", "Complete\t0\t0\t0")]:
            with self.subTest(new=new), self.assertRaises(ValueError):
                opening.trace(TSV.replace(old, new, 1).encode())

    def test_archive_roundtrip_and_stale_report(self):
        with TemporaryDirectory() as tmp, redirect_stdout(io.StringIO()), \
                patch.object(opening.capture, "check_prepared") as check, \
                patch.object(opening, "build_source", return_value=b"test"), \
                patch.object(opening, "PROBE_ID", sha256(b"test").hexdigest()):
            build = Path(tmp).resolve() / "checkout"
            build.mkdir()
            dest = build.parent / "中文 目录"

            def gradle(*args, cwd, env):
                self.assertEqual(cwd, build)
                self.assertIn("--offline", args)
                self.assertIn("-Dmiuix.overlay.output=" + str(dest), args)
                self.assertEqual(args[-3:], (":miuix-ui:desktopTest", "--tests",
                                              "top.yukonga.miuix.kmp.overlay.OverlayOpeningTraceTest"))
                self.assertEqual((dest / "nodes.tsv").read_bytes(), TSV.splitlines(True)[0].encode())
                (dest / "nodes.tsv").write_bytes(TSV.encode())

            with patch.object(opening.capture, "run", side_effect=gradle) as run:
                opening.main(["--build", str(build), "--output", str(dest), "--offline"])
                self.assertEqual(check.call_count, 2)
                manifest = json.loads((dest / "result.json").read_bytes())
                self.assertEqual(manifest["upstream"], opening.capture.REVISION)
                opening.main(["--verify", str(dest)])
                self.assertEqual(check.call_count, 2)
                run.assert_called_once()
                (dest / "nodes.tsv").write_bytes(TSV.replace("480", "496").encode())
                opening.main(["--trace", str(dest / "nodes.tsv")])
                with self.assertRaisesRegex(ValueError, "Stale"):
                    opening.main(["--verify", str(dest)])
                (dest / "nodes.tsv").write_bytes(TSV.encode())
                (dest / "probe.gradle").write_bytes(b"")
                with self.assertRaisesRegex(ValueError, "init script"):
                    opening.main(["--verify", str(dest)])

    def test_failed_task_does_not_publish_or_overwrite(self):
        with TemporaryDirectory() as tmp, patch.object(opening.capture, "run",
                side_effect=subprocess.CalledProcessError(1, "gradle")) as run:
            build = Path(tmp) / "checkout"
            build.mkdir()
            dest = build.parent / "trace"
            with self.assertRaises(subprocess.CalledProcessError):
                opening.record(build, dest, "gradle", False, b"test")
            self.assertFalse((dest / "result.json").exists())
            for bad in [dest, build / "nested"]:
                with self.assertRaises(ValueError):
                    opening.record(build, bad, "gradle", False, b"test")
            run.assert_called_once()


if __name__ == "__main__":
    unittest.main()
