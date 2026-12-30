# SPDX-License-Identifier: GPL-3.0-only
"""Unit tests for line_links.py. No Git checkout or network is required."""
from contextlib import redirect_stderr, redirect_stdout
from dataclasses import replace
from io import StringIO
from pathlib import Path
import unittest
from unittest.mock import patch

import line_links as ll


def link(label, n=1, path="theme.rs"):
    span = (n, n) if isinstance(n, int) else n
    return ll.Link("docs/widgets.md", 3, label, path, "", span, 0)


class SourceLinks(unittest.TestCase):
    def test_new_api_and_distinct_owners(self):
        lines = ("impl A {", "    pub fn show(&self) {}", "}", "impl<'a> B<'a> {",
                 "    pub async fn show(&self) {}", "}", "pub struct Menu;", "pub const SPEED: u8 = 0;")
        for label, line in [("B::show()", 5), ("A::show", 2), ("Menu", 7), ("SPEED", 8)]:
            self.assertEqual(ll.relocate(link(label), lines)[0], (line, line))
        with self.assertRaisesRegex(ValueError, "ambiguous"):
            ll.relocate(link("show"), lines)

    def test_changed_signature_after_two_edits(self):
        old = ("impl Nav {", "    pub fn go(&self) {}", "}")
        current = ("// header", "// extra", "impl Nav {", "    pub fn go(&mut self, animated: bool) {}", "}")
        prior = link("Nav::go", 2)
        for n in (2, 3, 4):
            self.assertEqual(ll.relocate(link("Nav::go", n), current, prior, old)[0], (4, 4))

    def test_new_kotlin_overload_and_filename(self):
        src = ("// example", "fun Modifier.widget() {}", "fun Modifier.widget(i: Int) {}", "data class Item(val n: Int)")
        for label, line in [("Modifier.widget（2）", 3), ("Item.kt", 4)]:
            self.assertEqual(ll.relocate(link(label, path="file.kt"), src)[0], (line, line))

    def test_does_not_turn_usage_into_type_definition(self):
        old = ("pub struct Widget;", "let w = Widget;")
        new = ("// imports", *old)
        ref = link("Widget", 2)
        self.assertEqual(ll.relocate(ref, new, ref, old)[0], (3, 3))

    def test_multi_line_range_and_explicit_retarget(self):
        old = ("first", "middle", "last")
        new = ("top", "first", "insert", "middle", "last")
        ref = link("details", (1, 3), "new/any.py")
        self.assertEqual(ll.relocate(ref, new, ref, old)[0], (2, 5))
        revised = replace(ref, span=(2, 4))
        self.assertEqual(ll.relocate(revised, new, ref, old)[0], (2, 4))

    def test_removal_never_falls_back_to_an_unrelated_line(self):
        ref = link("Old")
        with self.assertRaisesRegex(ValueError, "removed"):
            ll.relocate(ref, ("pub struct New;",), ref, ("pub struct Old;",))
        with self.assertRaisesRegex(ValueError, "outside"):
            ll.relocate(link("new prose", 9), ("one",))

    def test_markdown_and_fences(self):
        text = (
            "[`Item`](../src/file.rs#L5) `[Fake](q.rs#L1)` [pin](../tools/x.py#L3-L8)\n"
            "~~~rs\n[Ignored](bad.rs#L1)\n~~~\n[api]: <../other/my%20file.kt#L7>\n"
            "[chapter](notes.md#License)\n"
        )
        refs = list(ll.links("docs/sample.md", text))
        self.assertEqual([r.label for r in refs], ["Item", "pin", "api"])
        self.assertEqual([r.path for r in refs], ["src/file.rs", "tools/x.py", "other/my file.kt"])
        for ref in refs:
            self.assertTrue(text[ref.offset:].startswith(ll.anchor(ref.span)))

    def test_invalid_anchor_and_escape(self):
        for url in ("file.rs#L0", "bad.kt#L9-L5", "../x.rs#L1", "%2e%2e/x.rs#L1"):
            with self.assertRaises(ValueError):
                list(ll.links("guide.md", f"[x]({url})"))

    def test_new_document_untracked_file_revision_change_and_second_run(self):
        root = Path.cwd().resolve()
        old, new = "1" * 40, "2" * 40
        repo = {
            "README.md": f"[Go]({ll.UPSTREAM}{new}/Go.kt#L1)\n[step](x.py#L1) [step](x.py#L2)\n",
            "x.py": "new\nfirst\nsecond\n",
            "new/guide.md": "[New](new.rs#L1) [Foo](new.rs#L1)\n",
            "new/new.rs": "// newly added\npub struct New;\npub enum Foo {}\n",
        }
        history = {old + ":README.md": repo["README.md"].replace(new, old),
                   old + ":x.py": "first\nsecond\n",
                   old + ":Go.kt": "fun Go() {}", new + ":Go.kt": "// changed\nfun Go() {}"}

        def git(directory, *args, data=None):
            if args[0] == "rev-parse":
                self.assertEqual(args[-1], "HEAD~1^{commit}")
                return old.encode()
            if args[0] == "ls-files":
                self.assertIn("--others", args)
                return b"README.md\0new/guide.md\0"
            self.assertEqual(args, ("cat-file", "--batch"))
            parts = []
            for spec in data.decode().splitlines():
                if spec not in history:
                    parts.append(f"{spec} missing\n".encode())
                    continue
                text = history[spec].encode()
                parts.append(f"{old} blob {len(text)}\n".encode() + text + b"\n")
            return b"".join(parts)

        with (patch.object(ll, "git", git), patch.object(Path, "is_file", return_value=True),
              patch.object(Path, "read_text", lambda p, *a: repo[p.relative_to(root).as_posix()]),
              redirect_stdout(StringIO())):
            changes, rows = ll.audit(root, root, "HEAD~1")
            self.assertEqual(len(rows), 5)
            self.assertIn(f"+[Go]({ll.UPSTREAM}{new}/Go.kt#L2)", changes)
            self.assertIn("+[step](x.py#L2) [step](x.py#L3)", changes)
            self.assertIn("+[New](new.rs#L2) [Foo](new.rs#L3)", changes)
            repo["README.md"] = repo["README.md"].replace("#L2", "#L3").replace("#L1", "#L2")
            repo["new/guide.md"] = "[New](new.rs#L2) [Foo](new.rs#L3)\n"
            self.assertEqual(ll.audit(root, root, "HEAD~1")[0], "")




class LinkValidation(unittest.TestCase):
    def test_validate_rejects_output_options(self):
        for flag, path in (("--report", "tmp.tsv"), ("--patch", "tmp.patch")):
            with redirect_stderr(StringIO()), self.assertRaises(SystemExit) as failure:
                ll.main(["--validate", flag, path])
            self.assertEqual(failure.exception.code, 2)

    def test_heading_ids_and_fragments(self):
        text = ("# 介绍\n## 介绍\n## [Windows](guide.md) 上复现！\n"
                "### `Card::show` 和 _标题_\n~~~md\n## Not a heading\n~~~\n"
                "Setext title\n---\n<a name='custom'></a>\n")
        self.assertEqual(ll.heading_ids(text),
                         {"介绍", "介绍-1", "windows-上复现", "cardshow-和-标题", "setext-title", "custom"})
        self.assertEqual(ll.check_fragment("a.md", "介绍-1", text), "headings")
        self.assertEqual(ll.check_fragment("a.rs", "L1-L2", "x\ny\n"), "lines")
        for fragment in ("L0", "L1-L3", "L2-L1", "L4", "not-a-line"):
            with self.assertRaises(ValueError):
                ll.check_fragment("a.rs", fragment, "x\ny\n")

    def run_validation(self, markdown, remote=None):
        root = Path.cwd().resolve()
        files = {"README.md": markdown, "docs/pic.png": None,
                 "docs/Guide.md": "# 介绍\n", "src/example.rs": "pub struct A;\n"}
        paths = "\0".join(files).encode() + b"\0"
        output = StringIO()

        def run(repo, command, *args, data=None):
            if command == "ls-files":
                return paths
            if command == "cat-file" and remote:
                return remote(repo, args, data)
            raise AssertionError("unexpected baseline or GitHub lookup")

        def read(path, *args):
            content = files[path.relative_to(root).as_posix()]
            self.assertIsNotNone(content, "binary image should not be decoded")
            return content

        with (patch.object(ll, "git", run), patch.object(Path, "is_file", return_value=True),
              patch.object(Path, "exists", return_value=True), patch.object(Path, "read_text", read),
              patch.object(Path, "write_text", side_effect=AssertionError("unexpected write")),
              redirect_stdout(output)):
            ll.validate(root, root if remote else None)
        return output.getvalue()

    def test_local_files_html_and_chinese_fragments(self):
        text = ('# Example\n[here](#example) [guide](docs/Guide.md#%E4%BB%8B%E7%BB%8D)\n'
                '<img src="docs/pic.png"> [folder](docs) [a](src/example.rs#L1)\n'
                '[outside](https://example.org) `[ignored](missing.md)`\n')
        output = self.run_validation(text)
        for part in ("'headings': 2", "'lines': 1", "'files': 2", "'skipped external': 1"):
            self.assertIn(part, output)

    def test_aggregates_broken_targets_on_case_insensitive_hosts(self):
        text = ('[bad](docs/guide.md) [bad](docs/Guide.md#absent) [bad](src/example.rs#L2)\n'
                '<img src="wrong.png"> [bad](C:/dev/local.rs) [bad](../outside.md)\n'
                f'[bad]({ll.UPSTREAM}abcdef1/Widget.kt#L5-L2)\n')
        with self.assertRaises(ValueError) as caught:
            self.run_validation(text)
        errors = str(caught.exception)
        self.assertEqual(errors.count("README.md:"), 7)
        for part in ("wrong case", "missing heading", "outside source", "wrong.png", "invalid GitHub line range"):
            self.assertIn(part, errors)

    def test_missing_checkout_and_missing_objects_are_reported(self):
        text = f"[K]({ll.UPSTREAM}abcdef1/Widget.kt#L3)"
        with self.assertRaisesRegex(ValueError, "cannot check 1 GitHub"):
            self.run_validation(text, lambda *args: self.missing())
        with self.assertRaisesRegex(ValueError, "missing Git blob"):
            self.run_validation(text, lambda *args: b"abcdef1:Widget.kt missing\n")
        with self.assertRaisesRegex(ValueError, "outside source"):
            self.run_validation(text, lambda repo, args, data: b"blob\n" if "check" in args[0] else b"a blob 2\nx\n\n")

    @staticmethod
    def missing():
        raise FileNotFoundError("no local upstream checkout")


if __name__ == "__main__":
    unittest.main()
