# SPDX-License-Identifier: GPL-3.0-only
"""Offline CLI tests. Mock both renderers and check their capture contracts."""
from contextlib import redirect_stderr
from io import StringIO
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

import capture as c


class CaptureTest(unittest.TestCase):
    def setUp(self):
        tmp = TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name).resolve()
        self.binary = self.root / "desktop.exe"
        self.binary.write_bytes(b"fixture")

    def test_rail_selection_precedes_the_kotlin_route_list_and_reaches_every_rust_page(self):
        size = (1024, 768, 1.25)
        for rail, routes in [("glass", False), ("original", False), ("original", True)]:
            reference = self.root / "compose"
            rust = self.root / "rust"
            with self.subTest(rail=rail, routes=routes), patch.object(c, "run") as run:
                c.capture_reference(self.root, reference, size, 5, routes, rail)
                keys = [name[1:] for name in c.ROUTES] if routes else []
                self.assertEqual(run.call_args.args[1:],
                                 ("@reference.args", reference, *size, 5, f"--rail={rail}", *keys))
                self.assertEqual(run.call_args.kwargs, {"cwd": self.root / "example/shared"})
                run.reset_mock()
                c.capture_rust(self.binary, rust, size, 5, routes, rail)
                if routes:
                    cases = [(key, f"--route={name}") for key, name in c.ROUTES.items()]
                elif rail == "original":
                    cases = [("-home", "--page=0")] + [(str(i), f"--page={i}") for i in range(1, 7)]
                else:
                    cases = [("-" + style, "--bar=" + style) for style in ("glass", "original", "docked")]
                    cases.extend((str(i), f"--page={i}") for i in range(1, 7))
                self.assertEqual(run.call_count, len(cases) * 2)
                for index, call in enumerate(run.call_args_list):
                    key, case = cases[index % len(cases)]
                    mode = "dark" if index >= len(cases) else "light"
                    self.assertEqual(call.args[:3], (self.binary, "--snapshot", rust / f"{mode}{key}.png"))
                    self.assertEqual("--dark" in call.args, mode == "dark")
                    self.assertIn(f"--rail={rail}", call.args)
                    self.assertIn(case, call.args)
                    self.assertIn("--fixed-theme", call.args)
                    self.assertIn("--viewport=1024x768@1.25", call.args)

    def license_inventory(self):
        source = self.root / "example/desktop/src/desktopMain/resources/aboutlibraries.json"
        source.parent.mkdir(parents=True, exist_ok=True)
        source.write_text(json.dumps({"libraries": [{"uniqueId": "a"}, {"uniqueId": "b"}]}), encoding="utf-8")

    def test_detail_deep_links_keep_a_separate_set_and_their_parent_routes(self):
        out = self.root / "details"
        self.license_inventory()
        out.mkdir()
        for mode in ("light", "dark"):
            (out / f"{mode}-License.keys").write_text("a\nb", encoding="utf-8")
        with patch.object(c, "run") as run:
            c.capture_reference(self.root, out, (720, 1563, 1.75), 90, details=True)
            self.assertEqual(run.call_args.args[-3:], ("--rail=glass", "ExpansionDetail", "License"))

        def render(binary, flag, path, *args):
            self.assertIn("--page=7" if "License" in path.name else "--route=Expansion detail", args)
            path.write_bytes(b"fixture")

        with patch.object(c, "TARGET", self.root), patch.object(c, "run", side_effect=render):
            c.main(["--rust", str(self.binary), "--details"])
        info = json.loads((out / "rust/manifest.json").read_text(encoding="utf-8"))
        self.assertEqual((info["routes"], info["details"]), (False, True))
        self.assertEqual(set(info["sha256"]), {f"{mode}{key}.png"
                                              for mode in ("light", "dark") for key in c.DETAILS})
        with redirect_stderr(StringIO()), self.assertRaises(SystemExit):
            c.main(["--rust", str(self.binary), "--routes", "--details"])

    def test_license_images_without_both_ordered_key_sets_do_not_publish(self):
        self.license_inventory()
        output = self.root / "compose"
        size = (720, 1563, 1.75)
        for bad in (None, "", "a", "b\na", "a\nb\nc"):
            def render(java, args, dest, *flags, **kwargs):
                for mode in ("light", "dark"):
                    for suffix in c.DETAILS:
                        (dest / f"{mode}{suffix}.png").write_bytes(b"fixture")
                (dest / "light-License.keys").write_text("a\nb", encoding="utf-8")
                if bad is not None:
                    (dest / "dark-License.keys").write_text(bad, encoding="utf-8")

            with self.subTest(bad=bad), patch.object(c, "run", side_effect=render):
                with self.assertRaisesRegex(ValueError, "dark at frame 120"):
                    c.record(output, size, 120, "compose", c.REVISION,
                             lambda tmp: c.capture_reference(self.root, tmp, size, 120, details=True),
                             details=True)
                self.assertFalse((output / "manifest.json").exists())

    def test_original_capture_uses_a_separate_directory_and_records_the_style(self):
        def render(binary, flag, path, *args):
            self.assertIn("--rail=original", args)
            path.write_bytes(b"fixture")

        with patch.object(c, "TARGET", self.root), patch.object(c, "run", side_effect=render):
            c.main(["--rust", str(self.binary), "--rail=original", "--size", "1280", "800", "1"])
        self.assertFalse((self.root / "comparison").exists())
        folder = self.root / "comparison-original" / "rust"
        info = json.loads((folder / "manifest.json").read_text(encoding="utf-8"))
        self.assertEqual(info["rail"], "original")
        self.assertFalse(info["routes"])
        self.assertEqual(len(info["sha256"]), 14)
        for mode in ("light", "dark"):
            self.assertIn(f"{mode}-home.png", info["sha256"])
            self.assertNotIn(f"{mode}-original.png", info["sha256"])

    def test_no_ordinary_rail_on_a_compact_layout(self):
        for size in [("720", "1563", "1.75"), ("600", "720", "1"), ("599", "400", "1")]:
            with self.subTest(size=size), patch.object(c, "run") as run, redirect_stderr(StringIO()) as errors:
                with self.assertRaises(SystemExit):
                    c.main(["--rail=original", "--rust", str(self.binary), "--size", *size])
                self.assertIn("--rail=original requires", errors.getvalue())
                run.assert_not_called()


if __name__ == "__main__":
    unittest.main()
