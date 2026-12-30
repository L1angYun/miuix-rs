# SPDX-License-Identifier: GPL-3.0-only
"""Check Markdown source links against a Git baseline and the working tree.

python -B tools/line_links.py --validate --local-only
python -B tools/line_links.py --validate --upstream ../miuix-upstream
python -B tools/line_links.py --base HEAD --upstream ../miuix-upstream
python -B tools/line_links.py --base 6050739 --patch links.patch --report links.tsv

Default mode is read-only. Exit 1 means a patch is needed, 2 means manual
review is needed. With --patch, success means the requested diff was written.
No source files, Markdown files, or Git indexes are modified.
"""
import argparse
from collections import Counter, defaultdict, deque
import csv
from dataclasses import dataclass
from difflib import SequenceMatcher, unified_diff
from functools import lru_cache
from io import BytesIO
from html import unescape
import os
from pathlib import Path, PurePosixPath
import posixpath
import re
import subprocess
import sys
from urllib.parse import unquote, urlsplit

UPSTREAM = "https://github.com/compose-miuix-ui/miuix/blob/"
LINK = re.compile(
    r"(?:\[([^\]\n]*)\]\(\s*|^ {0,3}\[([^\]\n]+)\]:[ \t]*)"
    r"(?:<([^>\n]+)>|([^\s()<>]+))"
)
FENCE = re.compile(r"^ {0,3}(`{3,}|~{3,})")
ANCHOR = re.compile(r"L([1-9]\d*)(?:-L([1-9]\d*))?")
RUST = re.compile(
    r'^\s*pub\s+(?:(?:async|const|unsafe|default|extern(?: "[^"]*")?)\s+)*'
    r'(?:(?:fn|struct|union|enum|trait|type|mod|const|static(?: mut)?)\s+'
    r'(?:r#)?(\w+)\b|(\w+)\s*:(?!:))'
)
OWNER = re.compile(r"^(?:impl(?:<.*?>)?\s+(?:.*?\s+for\s+)?|pub\s+(?:struct|enum|trait)\s+)(\w+)")
KOTLIN = re.compile(
    r"^\s*(?:(?:public|open|const|data|enum|value|sealed|inline|annotation|operator|expect|"
    r"actual|abstract|suspend|infix|external|tailrec|fun(?= interface))\s+)*"
    r"(?:fun|val|var|object|interface|typealias|class)\s+(?:<[^>]+>\s+)?([\w.]+)"
)


def git(root, *args, data=None):
    result = subprocess.run(
        ["git", "-C", str(root), *args], input=data, capture_output=True,
        env={**os.environ, "GIT_NO_LAZY_FETCH": "1", "GIT_OPTIONAL_LOCKS": "0", "GIT_ALLOW_PROTOCOL": "file"},
    )
    if result.returncode:
        raise ValueError(result.stderr.decode(errors="replace").strip())
    return result.stdout


def blobs(root, specs):
    """Read only the requested objects, in one batch. New files may not exist yet."""
    if not specs:
        return {}
    ordered = sorted(specs)
    data = "".join(spec + "\n" for spec in ordered).encode()
    stream = BytesIO(git(root, "cat-file", "--batch", data=data))
    result = {}
    for spec in ordered:
        header = stream.readline().split()
        if header[-1] == b"missing":
            continue
        if header[1] != b"blob":
            raise ValueError(f"Not a file: {spec}")
        result[spec] = stream.read(int(header[2])).decode("utf-8")
        if stream.read(1) != b"\n":
            raise ValueError(f"Truncated Git response for {spec}")
    return result


@dataclass(frozen=True)
class Link:
    doc: str
    number: int
    label: str
    path: str
    revision: str
    span: tuple
    offset: int

    @property
    def key(self):
        # A changed upstream pin should map the old lines to the new object.
        return self.doc, self.label, self.path, bool(self.revision)

    @property
    def spec(self):
        return self.revision + ":" + self.path


def visible_lines(text):
    fence, offset = "", 0
    for number, line in enumerate(text.splitlines(keepends=True), 1):
        origin, offset = offset, offset + len(line)
        marker = FENCE.match(line.lstrip("\ufeff"))
        if fence:
            if marker and marker[1].startswith(fence) and not line[marker.end():].strip():
                fence = ""
            continue
        if marker:
            fence = marker[1]
            continue
        yield number, origin, line


HTML_LINK = re.compile(r"""<(?:a|img|source)\b[^>]*?\s(?:href|src)\s*=\s*(["'])([^"']+)\1""", re.I)


def destinations(text, html=False):
    """Share Markdown parsing between baseline comparison and read-only checks."""
    for number, origin, line in visible_lines(text):
        code = [m.span() for m in re.finditer(r"(`+).*?\1", line)]
        for match in LINK.finditer(line):
            if any(i <= match.start() < j for i, j in code):
                continue
            label = (match[1] or match[2] or "").strip("`")
            yield number, label, match[3] or match[4], origin + match.start(3 if match[3] else 4)
        if html:
            for match in HTML_LINK.finditer(line):
                if not any(i <= match.start() < j for i, j in code):
                    yield number, "", unescape(match[2]), origin + match.start(2)


def links(doc, text, local_only=False):
    """Inline links and reference definitions. Ignore fenced examples and inline code."""
    for number, label, url, offset in destinations(text):
        raw, _, fragment = url.partition("#")
        if not re.match(r"L\d", fragment) and not raw.endswith((".kt", ".rs")):
            continue
        if not raw:
            continue
        revision = ""
        if raw.startswith(UPSTREAM):
            if local_only:
                continue
            revision, _, target = raw[len(UPSTREAM):].partition("/")
            if not re.fullmatch("[a-f0-9]{7,40}", revision):
                raise ValueError(f"{doc}:{number}: expected a pinned commit in {raw}")
            path = unquote(target)
        elif urlsplit(raw).scheme or raw.startswith("//"):
            continue
        else:
            target = unquote(urlsplit(raw).path)
            path = posixpath.normpath(posixpath.join(posixpath.dirname(doc), target))
        if (not path or path.startswith("/") or ".." in PurePosixPath(path).parts
                or re.search(r"[\x00-\x1f\\:]", path)):
            raise ValueError(f"{doc}:{number}: invalid path {path!r}")
        span = ()
        if fragment:
            anchor = ANCHOR.fullmatch(fragment)
            if not anchor or int(anchor[2] or anchor[1]) < int(anchor[1]):
                raise ValueError(f"{doc}:{number}: invalid line range #{fragment}")
            span = int(anchor[1]), int(anchor[2] or anchor[1])
        start = offset + len(raw)
        yield Link(doc, number, label, path, revision, span, start)


def symbol_lines(lines, suffix, label):
    """Resolve simple public Rust and Kotlin declarations without guessing between owners."""
    label = re.sub(r"\(.*\)$", "", label).lstrip(".")
    if suffix == ".rs" and re.fullmatch(r"\w+(?:::\w+)*", label):
        owner, _, name = label.rpartition("::")
        owner = owner.rsplit("::", 1)[-1]
        scope, hits = "", []
        for n, line in enumerate(lines, 1):
            if line.startswith("}"):
                scope = ""
            if match := OWNER.match(line):
                scope = match[1]
            if match := RUST.match(line):
                if (match[1] or match[2]) == name and (not owner or owner == scope):
                    hits.append(n)
        return hits
    if suffix == ".kt":
        name, _, ordinal = label.removesuffix(".kt").rstrip("）").partition("（")
        hits = [n for n, line in enumerate(lines, 1) if (match := KOTLIN.match(line)) and match[1] == name]
        if ordinal.isdigit() and 0 < int(ordinal) <= len(hits):
            return [hits[int(ordinal)-1]]
        return hits
    return []


@lru_cache(maxsize=256)
def line_map(before, after):
    """Match unchanged blocks, including both endpoints of multiline ranges."""
    blocks = SequenceMatcher(None, before, after, autojunk=False).get_matching_blocks()
    return {a+i+1: b+i+1 for a, b, n in blocks for i in range(n)}


def relocate(link, lines, previous=None, old=()):
    """Prefer the recorded target over its caption: some API labels point to usage examples."""
    start, end = link.span
    suffix = PurePosixPath(link.path).suffix
    if previous:
        a, b = previous.span
        if not 1 <= a <= b <= len(old):
            raise ValueError("invalid baseline range")
        if old == lines:
            mapped = (a, b)
            if mapped == link.span:
                return mapped, "unchanged"
        else:
            positions = line_map(old, lines)
            mapped = positions.get(a), positions.get(b)
        # A partial update may have moved a declaration again since the
        # first patch. Only use the caption if it named the old target.
        if start == end and a == b and a in symbol_lines(old, suffix, link.label):
            hits = symbol_lines(lines, suffix, link.label)
            if len(hits) == 1:
                target = hits[0], hits[0]
                return target, "unchanged" if link.span == target else "declaration"
            if mapped[0] not in hits:
                raise ValueError("declaration removed or ambiguous")
        if link.span == mapped:
            return mapped, "unchanged"
        if link.span == previous.span:
            if None in mapped:
                raise ValueError("target edited or removed, check the new range")
            return mapped, "diff"
        # A deliberately retargeted link must not be reset to the former range.
        if not 1 <= start <= end <= len(lines):
            raise ValueError("edited range outside file")
        return link.span, "edited range"
    if start == end:
        hits = symbol_lines(lines, suffix, link.label)
        if len(hits) == 1:
            return (hits[0], hits[0]), "new declaration"
        if len(hits) > 1 and start not in hits:
            raise ValueError(f"ambiguous declaration at {hits}")
    if not 1 <= start <= end <= len(lines):
        raise ValueError("new range outside file")
    return link.span, "new range"


def anchor(span):
    a, b = span
    return f"#L{a}" + (f"-L{b}" if a != b else "")


def diff(doc, before, after):
    for line in unified_diff(before.splitlines(True), after.splitlines(True), "a/" + doc, "b/" + doc):
        yield line if line.endswith("\n") else line + "\n\\ No newline at end of file\n"


@lru_cache(maxsize=64)
def heading_ids(text):
    """GitHub-style IDs for ATX/Setext headings, repeated names and explicit HTML anchors."""
    seen = set()
    previous = ""
    for _, _, raw in visible_lines(text):
        line = raw.lstrip("\ufeff").rstrip()
        for target in re.finditer(r"""<a\s+(?:name|id)=["']([^"']+)["']""", line, re.I):
            seen.add(unescape(target[1]))
        heading = re.match(r"^ {0,3}#{1,6}\s+(.+?)\s*$", line)
        if heading:
            label = re.sub(r"\s+#+$", "", heading[1])
        elif previous and re.fullmatch(r" {0,3}(?:=+|-+)", line):
            label = previous
        else:
            previous = line.strip()
            continue
        previous = ""
        label = re.sub(r"!?\[([^\]]*)\]\([^)]*\)", r"\1", label)
        label = re.sub(r"(?<!\w)_{1,2}([^_]+)_{1,2}(?!\w)", r"\1", label)
        label = unescape(re.sub(r"<[^>]+>", "", label)).lower()
        base = re.sub(r"[^\w -]", "", label).replace(" ", "-")
        slug, index = base, 0
        while slug in seen:
            index += 1
            slug = f"{base}-{index}"
        seen.add(slug)
    return seen


def check_fragment(path, fragment, text):
    if anchor_match := ANCHOR.fullmatch(fragment):
        a = int(anchor_match[1])
        b = int(anchor_match[2] or a)
        size = len(text.splitlines())
        if not 1 <= a <= b <= size:
            raise ValueError(f"range outside source ({size} lines)")
        return "lines"
    if path.lower().endswith((".md", ".markdown")):
        if fragment not in heading_ids(text):
            raise ValueError("missing heading")
        return "headings"
    raise ValueError("invalid source line reference")


def validate(root, upstream):
    """Inspect current links only. No baseline, generated files or network."""
    paths = set(git(root, "ls-files", "--cached", "--others", "--exclude-standard", "-z").decode().split("\0"))
    paths.discard("")
    # Windows filesystems often accept case variants which GitHub rejects.
    directories = {p.as_posix() for name in paths for p in PurePosixPath(name).parents}
    documents = sorted(p for p in paths if p.lower().endswith((".md", ".markdown")) and (root / p).is_file())
    errors, counts, pending = [], Counter(), defaultdict(list)

    @lru_cache(maxsize=None)
    def local(path):
        target = (root / path).resolve()
        if not target.is_relative_to(root):
            raise ValueError("target outside repository")
        if path not in paths and path not in directories:
            raise ValueError("missing path or wrong case")
        if not target.exists():
            raise ValueError("missing file")
        return target

    @lru_cache(maxsize=None)
    def content(path):
        return local(path).read_text("utf-8")

    for doc in documents:
        for number, _, url, _ in destinations(content(doc), html=True):
            where = f"{doc}:{number}: {url}"
            try:
                parts = urlsplit(url)
                fragment = unquote(parts.fragment)
                path = unquote(parts.path)
                if re.search(r"[\x00-\x1f\\]", path) or parts.scheme == "file" or len(parts.scheme) == 1:
                    raise ValueError("invalid path")
                if parts.scheme or parts.netloc:
                    pin = re.fullmatch(r"/(compose-miuix-ui/miuix|L1angYun/miuix-rs)/(blob|tree|commit)/"
                                       r"([^/]+)(?:/(.*))?", path)
                    if parts.netloc != "github.com" or not pin:
                        counts["skipped external"] += 1
                        continue
                    project, kind, revision, target = pin.groups()
                    if not re.fullmatch(r"[a-f0-9]{7,40}", revision):
                        raise ValueError("expected a pinned Git revision")
                    if (kind == "blob" and not target) or (kind == "commit" and target):
                        raise ValueError("invalid GitHub target")
                    if upstream is None:
                        if fragment and not (target or "").lower().endswith((".md", ".markdown")):
                            match = ANCHOR.fullmatch(fragment)
                            if kind != "blob" or not match or int(match[2] or match[1]) < int(match[1]):
                                raise ValueError("invalid GitHub line range")
                        counts["skipped external"] += 1
                        continue
                    repo = upstream if project == "compose-miuix-ui/miuix" else root
                    spec = revision + ":" + target if target else revision
                    pending[repo].append((where, spec, kind if target else "commit", fragment))
                    continue
                target = posixpath.normpath(posixpath.join(posixpath.dirname(doc), path)) if path else doc
                if not target or target.startswith("/") or ".." in PurePosixPath(target).parts or ":" in target:
                    raise ValueError("path outside repository")
                local(target)
                key = check_fragment(target, fragment, content(target)) if fragment else "files"
                counts[key] += 1
            except (OSError, ValueError) as exc:
                errors.append(f"{where}: {exc}")

    for repo, references in pending.items():
        # Batch-check commits and trees. Read blob content only for line links.
        specs = sorted({spec for _, spec, _, _ in references})
        try:
            raw = git(repo, "cat-file", "--batch-check=%(objecttype)",
                      data="".join(s + "\n" for s in specs).encode())
            kinds = dict(zip(specs, raw.decode().splitlines(), strict=True))
            sources = blobs(repo, {s for _, s, kind, frag in references if frag and kind == kinds[s] == "blob"})
        except (OSError, ValueError) as exc:
            errors.append(f"{repo}: cannot check {len(references)} GitHub targets: {exc}")
            continue
        for where, spec, kind, fragment in references:
            try:
                if kinds[spec] != kind:
                    raise ValueError(f"missing Git {kind} in {repo}")
                if fragment:
                    if kind != "blob":
                        raise ValueError("fragment requires a blob")
                    counts[check_fragment(spec, fragment, sources[spec])] += 1
                else:
                    counts[kind] += 1
            except ValueError as exc:
                errors.append(f"{where}: {exc}")
    print(f"{len(documents)} documents, {len(errors)} broken links or unavailable repositories: {dict(counts)}")
    if errors:
        raise ValueError("\n".join(errors))


def audit(root, upstream, base):
    rev = git(root, "rev-parse", "--verify", "--end-of-options", base + "^{commit}").decode().strip()
    paths = git(root, "ls-files", "--cached", "--others", "--exclude-standard", "-z", "--", "*.md")
    docs = {}
    for name in paths.decode().split("\0"):
        if name and (root / name).is_file():
            if not (root / name).resolve().is_relative_to(root) or "\n" in name:
                raise ValueError(f"Invalid document path: {name!r}")
            docs[name] = (root / name).read_text("utf-8")
    local_only = upstream is None
    current = [link for name, text in docs.items() for link in links(name, text, local_only)]
    specs = {rev + ":" + doc for doc in docs}
    specs.update(rev + ":" + link.path for link in current if not link.revision and link.span)
    baseline = blobs(root, specs)
    previous = defaultdict(deque)
    remote = {link.spec for link in current if link.revision}
    keys = Counter(link.key for link in current if link.span)
    for doc in docs:
        original = baseline.get(rev + ":" + doc, "")
        for link in links(doc, original, local_only):
            if link.span and link.key in keys:
                previous[link.key].append(link)
                if link.revision:
                    remote.add(link.spec)
    pinned = blobs(upstream, remote)
    # Pair repeated labels by occurrence, never by a mutable line number.
    # A changed occurrence count does not establish a unique correspondence.
    ordered = {key: queue for key, queue in previous.items() if len(queue) == keys[key]}

    @lru_cache(maxsize=None)
    def source(path, revision):
        if revision:
            key = revision + ":" + path
            if key not in pinned:
                raise ValueError(f"upstream object unavailable: {revision}")
            text = pinned[key]
        else:
            target = (root / path).resolve()
            if not target.is_relative_to(root):
                raise ValueError("target outside repository")
            text = target.read_text("utf-8")
        return tuple(text.splitlines())

    rows, edits, errors = [], defaultdict(list), []
    for link in current:
        try:
            data = source(link.path, link.revision)
            if not link.span:
                continue
            prior = ordered[link.key].popleft() if link.key in ordered else None
            old = ()
            if prior:
                if prior.revision:
                    old = source(prior.path, prior.revision)
                else:
                    old = tuple(baseline[rev + ":" + link.path].splitlines())
            span, basis = relocate(link, data, prior, old)
            if not 1 <= span[0] <= span[1] <= len(data):
                raise ValueError("invalid mapped range")
            if span != link.span:
                edits[link.doc].append((link.offset, anchor(span)))
            rows.append((link.doc, link.number, link.label, link.path, link.revision, anchor(link.span),
                         anchor(span), basis, data[span[0]-1].strip()[:140]))
        except (OSError, ValueError, KeyError) as exc:
            errors.append(f"{link.doc}:{link.number}: {link.label} ({link.path}): {exc}")
    if errors:
        raise ValueError("\n".join(errors))
    patch = []
    for doc, changes in edits.items():
        original = text = docs[doc]
        for offset, replacement in reversed(changes):
            end = ANCHOR.match(text, offset + 1).end()
            text = text[:offset] + replacement + text[end:]
        patch.extend(diff(doc, original, text))
    print(f"{rev[:12]}: {len(docs)} documents, {len(rows)} line links, {len(current)-len(rows)} file links")
    print(dict(Counter(row[7] for row in rows)))
    print(f"{sum(len(v) for v in edits.values())} changes: " + ", ".join(f"{d} ({len(v)})" for d, v in edits.items()))
    return "".join(patch), rows


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--repo", type=Path, default=Path(__file__).resolve().parents[1])
    parser.add_argument("--base", default="HEAD", help="Git revision before the source changes (default: HEAD)")
    group = parser.add_mutually_exclusive_group()
    group.add_argument("--upstream", type=Path, help="local Miuix Git checkout (default: ../miuix-upstream)")
    group.add_argument("--local-only", action="store_true", help="skip GitHub permalinks")
    output = parser.add_mutually_exclusive_group()
    output.add_argument("--validate", action="store_true", help="read-only check of current paths, headings and line ranges")
    output.add_argument("--check", action="store_true", help="check without generating a patch (default)")
    output.add_argument("--patch", type=Path, help="write a unified diff to a .patch file")
    parser.add_argument("--report", type=Path, help="write a .tsv with each line target and resolution method")
    args = parser.parse_args(argv)
    root = args.repo.resolve()
    upstream = args.upstream or root.parent / "miuix-upstream"
    for path, suffix in ((args.patch, ".patch"), (args.report, ".tsv")):
        if path and (path.suffix != suffix or path.is_symlink()):
            parser.error(f"expected output file with extension {suffix}")
    if args.validate and args.report:
        parser.error("--validate cannot write a report")
    if args.local_only:
        upstream = None
    try:
        if args.validate:
            validate(root, upstream)
            return 0
        changes, rows = audit(root, upstream, args.base)
        if args.report:
            with args.report.open("w", encoding="utf-8", newline="") as stream:
                writer = csv.writer(stream, delimiter="\t", lineterminator="\n")
                writer.writerow(["doc", "line", "label", "target", "revision", "old", "new", "method", "source"])
                writer.writerows(rows)
        if args.patch:
            args.patch.write_text(changes, encoding="utf-8", newline="\n")
            return 0
        return int(bool(changes))
    except (OSError, ValueError) as exc:
        print(exc, file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    sys.stderr.reconfigure(encoding="utf-8")
    raise SystemExit(main())
