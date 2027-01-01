# SPDX-License-Identifier: GPL-3.0-only
"""Run the optional anchor diagnostic without invoking Java or touching recordings."""
import io
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

import control_anchors as probe


class AnchorTests(unittest.TestCase):
    def test_uses_original_pointer_traces_and_standard_preference_checks(self):
        c = probe.controls
        ordinary = [s for s in c.CASES if s.name in ("preference-field", "preference-disabled")]
        extras = [s for s in (*c.CASES, *c.BOUNDARIES) if s.name in ("glass-dialog", "color-hue")]
        expected, _, _ = c.batch(ordinary + extras)
        expected["scenes.tsv"] = c.batch(ordinary)[0]["scenes.tsv"]
        self.assertEqual(len(expected), 9)
        self.assertEqual(probe.traces(), expected)

    def test_redirected_diagnostic_forwards_both_streams_and_exit_status(self):
        args = ["java", "@anchors.args"]
        rows = "ANCHOR\tlight\t首页\r\nCHECKED\tlight\tHome\r\n".encode("utf8")
        for status in (0, 42):
            with (self.subTest(status=status), patch.object(probe.subprocess, "run") as run,
                  patch("sys.stdout", io.TextIOWrapper(io.BytesIO())) as out,
                  patch("sys.stderr", io.TextIOWrapper(io.BytesIO())) as err):
                run.return_value = subprocess.CompletedProcess(args, status, rows, b"diagnostic")
                if status:
                    with self.assertRaises(subprocess.CalledProcessError) as error:
                        probe.run_diagnostic(*args, cwd=Path("."))
                    self.assertEqual(error.exception.returncode, status)
                else:
                    probe.run_diagnostic(*args, cwd=Path("."))
                run.assert_called_once_with(args, cwd=Path("."), capture_output=True,
                                            creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
                self.assertEqual(out.buffer.getvalue(), rows)
                self.assertEqual(err.buffer.getvalue(), b"diagnostic")

    def test_runs_only_in_a_dedicated_build_and_disposable_folder(self):
        c = probe.capture
        with TemporaryDirectory() as tmp, patch.object(c, "TARGET", Path(tmp)):
            def prepare(source, build):
                self.assertEqual(source, Path(tmp).resolve())
                self.assertTrue(build.name.startswith("control-anchors-"))
                app = build / "example/shared"
                (app / "src/desktopMain/kotlin").mkdir(parents=True)
                (app / "gestures.args").write_text("-cp\nfoo\nGestureProbeKt\n", encoding="utf8")

            with (patch.object(c, "prepare", side_effect=prepare) as create,
                  patch.object(c, "check_prepared"), patch.object(c, "compile_reference") as compile_ref,
                  patch.object(probe, "run_diagnostic") as run):
                def launch(java, runtime, folder, *, cwd):
                    self.assertEqual((folder / "anchors.args").read_text(encoding="utf8"), "-cp\nfoo\nControlAnchors\n")
                    self.assertEqual(runtime, "@" + str(folder / "anchors.args"))
                    self.assertEqual((cwd / "gestures.args").read_text(encoding="utf8"), "-cp\nfoo\nGestureProbeKt\n")
                    self.assertEqual({p.name: p.read_bytes().decode("utf8") for p in folder.glob("*.tsv")},
                                     probe.traces())

                run.side_effect = launch
                probe.main(["--source", tmp, "--offline"])
                probe.main(["--reuse"])
                create.assert_called_once()
                compile_ref.assert_called_once()
                self.assertEqual(run.call_count, 2)
                for call in run.call_args_list:
                    self.assertFalse(call.args[2].exists())


if __name__ == "__main__":
    unittest.main()
