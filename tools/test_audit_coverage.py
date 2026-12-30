# SPDX-License-Identifier: GPL-3.0-only
"""Offline tests. No network, external checkout, Git, or generated index required."""
import contextlib
import io
from pathlib import Path
import runpy
import tempfile
import unittest
from unittest.mock import patch

HERE = Path(__file__).resolve().parent
audit = runpy.run_path(str(HERE / "audit-coverage.py"))
markdown = runpy.run_path(str(HERE / "line_links.py"))
BASE = "https://github.com/compose-miuix-ui/miuix/blob/" + "a" * 40 + "/"
A = "miuix-core/src/commonMain/kotlin/top/yukonga/miuix/kmp/widget/Entry.kt"
B = "miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/other/Entry.kt"
DECLS = {(B, 5): ("class", "Entry"), (A, 10): ("fun", "Modifier.add"),
         (A, 2): ("fun", "Modifier.add"), (A, 4): ("val", "Title")}


def row(path=A, n=2, target="../src/a.rs#L2", extra=""):
    return f"| [Entry.kt]({BASE}{path}#L{n}) | {extra}[API]({target}) | [Note](../src/note.rs#L1) |"


class CoverageTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        (self.root / "src").mkdir()
        self.docs = self.root / "docs"
        self.docs.mkdir()
        for p in ("a", "b", "note"):
            (self.root / f"src/{p}.rs").write_text("one\ntwo\nthree\n", encoding="utf-8")
        self.index = self.docs / "API_INDEX.md"

    def collect(self, **pages):
        for key, page in audit["PAGES"].items():
            (self.docs / (page + ".md")).write_text(pages.get(key, ""), encoding="utf-8")
        issues = []
        result = audit["collect_tables"](self.root, BASE, markdown, {A, B}, set(DECLS), issues)
        return issues, result

    def test_by_path_preserves_overloads_and_uses_only_rust_column(self):
        # A appears twice, with overlapping and complementary Rust targets.
        issues, result = self.collect(
            C=row(), P=row(target="../src/b.rs#L1", extra="[other](../src/a.rs#L3) "),
            A=row(B, 5, "../src/b.rs#L2", "`Entry` | "),
        )
        self.assertEqual(issues, [])
        rust = result[-1]
        self.assertEqual(rust[A], {"src/a.rs": "../src/a.rs#L2", "src/b.rs": "../src/b.rs#L1"})
        self.assertEqual(rust[B], {"src/b.rs": "../src/b.rs#L2"})
        index = audit["api_index"](BASE, DECLS, rust)
        self.assertIn("按文件对照", index.splitlines()[3])
        self.assertNotIn("100%", index)
        self.assertNotIn("note.rs", index)
        self.assertEqual(index.count("## miuix-"), 2)
        self.assertLess(index.index("#L2)"), index.index("#L10)"))
        self.assertIn("Modifier.add（2）", index)
        links = [url for _, _, url, _ in markdown["destinations"](index) if url.startswith(BASE)]
        self.assertEqual(links, [BASE + p + "#L" + str(n) for p, n in sorted(DECLS)])
        self.assertEqual(index, audit["api_index"](BASE, dict(reversed(list(DECLS.items()))), rust))

    def test_fences_prose_and_previous_index_cannot_supply_rows(self):
        self.index.write_text(row(B, 5), encoding="utf-8")
        issues, result = self.collect(C="```md\n" + row(B, 5) + "\n```\n" + row() +
                                      f"\nAlso [other]({BASE}{B}#L5) and `[code]({BASE}{B}#L50)`")
        self.assertEqual(issues, [])
        self.assertEqual(result[0]["C"], {A})
        self.assertIn((B, 5), result[4])
        self.assertNotIn((B, 50), result[4])
        with self.assertRaisesRegex(ValueError, "缺少文件对照"):
            audit["api_index"](BASE, DECLS, result[-1])

    def test_bad_rust_targets_do_not_fall_back_to_notes(self):
        for url in ("../src/a.rs#L0", "../src/b.rs#L4", "../src/a.rs#L3-L2",
                    "../src/missing.rs", "../src/../src/b.rs", "https://example.org/a.rs"):
            with self.subTest(url=url):
                issues, result = self.collect(C=row(target=url))
                self.assertTrue(issues)
                self.assertFalse(result[-1].get(A))
        issues, result = self.collect(C=row(target="../src/a.rs#L1-L3"))
        self.assertFalse(issues)
        self.assertEqual(result[-1][A]["src/a.rs"], "../src/a.rs#L1-L3")

    def test_duplicate_wrong_revision_and_invalid_kotlin_line(self):
        for contents in (row() + "\n" + row(), row().replace(BASE, BASE.replace("a"*40, "b"*40)),
                         row(n=3), row(n=0), row().replace("#L2)", ")")):
            with self.subTest(contents=contents):
                self.assertTrue(self.collect(C=contents)[0])

    def test_check_index_does_not_create_repair_or_rewrite(self):
        sync = audit["sync_index"]
        with self.assertRaises(ValueError):
            sync(self.root, "index\n", write=False)
        self.assertFalse(self.index.exists())
        sync(self.root, "索引\n", write=True)
        self.assertEqual(self.index.read_bytes(), "索引\n".encode())
        self.index.write_bytes("索引\r\n".encode())
        sync(self.root, "索引\n", write=False)
        sync(self.root, "索引\n", write=True)
        with self.assertRaises(ValueError):
            sync(self.root, "changed\n", write=False)
        self.assertEqual(self.index.read_bytes(), "索引\r\n".encode())

    def test_cli_never_replaces_index_on_structural_failure(self):
        main = audit["main"]
        args = ["--repo", str(self.root), "--upstream", str(self.root)]
        self.index.write_text("last good index", encoding="utf-8")
        with patch.dict(main.__globals__, {"audit": lambda *a, **k: ("", {}, ["drift"], None)}):
            with self.assertRaisesRegex(ValueError, "未写入"):
                main(args + ["--index"])
        self.assertEqual(self.index.read_text(encoding="utf-8"), "last good index")
        with contextlib.redirect_stderr(io.StringIO()):
            for flags in (["--index", "--check-index"], ["--check-index", "--out", str(self.root)]):
                with self.assertRaises(SystemExit):
                    main(args + flags)


if __name__ == "__main__":
    unittest.main()
