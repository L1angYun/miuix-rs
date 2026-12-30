# SPDX-License-Identifier: GPL-3.0-only
"""Record pinned Compose badges and compare sizes, placement and glyphs with both Rust probes."""
import argparse
import csv
import hashlib
import json
import os
import subprocess
import sys
from itertools import product
from pathlib import Path
from tempfile import TemporaryDirectory

import capture
import glass_badges

LABELS = "dot", "0", "1", "88", "99+"
KEYS = set(product((1., 1.75, 2.), (1., 1.2, 2.), LABELS))
SIZE = "widthPx", "heightPx"
PLACEMENT = "anchorPx", "freeXPx", "freeYPx", "boundedXPx", "boundedYPx"
INK = "inkLeftPx", "inkTopPx", "inkRightPx", "inkBottomPx", "inkCount"
PROBE = capture.HERE / "BadgeMetrics.kt"
FILES = ("badges.tsv", "glass.tsv", "text.tsv")
FONTS = ("MiSans-Medium.ttf", "MiSans-Semibold.ttf", "MiSans-Bold.ttf")


def fingerprints():
    fonts = Path(os.environ.get("MIUIX_REFERENCE_FONTS", "C:/Windows/Fonts"))
    return dict(revision=capture.REVISION, harness=capture.FINGERPRINT.hexdigest(),
                kotlin=capture.digest(PROBE), fonts={f: capture.digest(fonts / f) for f in FONTS})


def manifest(folder, versions):
    return dict(**versions, files={f: capture.digest(folder / f) for f in FILES})


def read(path):
    result = {}
    with path.open(encoding="utf-8-sig", newline="") as stream:
        for r in csv.DictReader(stream, delimiter="\t"):
            key = float(r["density"]), float(r["fontScale"]), r["label"]
            if key not in KEYS or key in result:
                raise ValueError(f"Unexpected or repeated case {key} in {path}")
            w, h = (int(r[k]) for k in SIZE)
            mask = r["maskA8"].split("/")
            if (w <= 0 or h <= 0 or len(mask) != h or
                    any(len(row) != 2 * w or len(bytes.fromhex(row)) != w for row in mask)):
                raise ValueError(f"Invalid glyph mask for {key} in {path}")
            result[key] = r
    if not result.keys() == KEYS:
        raise ValueError(f"Missing cases in {path}: {sorted(KEYS - result.keys())}")
    return result


def compare(expected, actual):
    differences = []
    for key in sorted(KEYS):
        a, b = expected[key], actual[key]
        changed = [field for field in SIZE + PLACEMENT + INK + ("lines", "outsidePx", "maskA8")
                   if a[field] != b[field]]
        if a["fontPx"] != b["fontPx"]:
            changed.append("fontPx")
        if changed:
            differences.append(dict(case=key, fields=changed))
    def matches(fields):
        return len(KEYS) - sum(any(f in r["fields"] for f in fields) for r in differences)
    return dict(cases=len(KEYS), identical=len(KEYS) - len(differences),
                geometry=matches(SIZE + PLACEMENT), ink=matches(INK), masks=matches(("maskA8",)),
                differences=differences)


def reference(source, gradle, offline, folder, versions):
    fingerprint = hashlib.sha256((versions["kotlin"] + versions["harness"]).encode()).hexdigest()
    build = capture.TARGET / f"badges-{capture.REVISION[:8]}-{fingerprint[:12]}"
    app = build / "example/shared"
    extra = app / "src/desktopMain/kotlin/BadgeMetrics.kt"
    if not build.exists():
        capture.prepare(source, build)
        extra.write_bytes(PROBE.read_bytes())
    capture.check_prepared(build)
    if extra.read_bytes() != PROBE.read_bytes():
        raise ValueError("The dedicated badge probe has been modified")
    capture.compile_reference(build, gradle, offline)
    args = (app / "reference.args").read_text(encoding="utf-8-sig").splitlines()
    if args[-1:] != ["DesktopReferenceKt"]:
        raise ValueError("Unexpected reference entry point")
    runtime = app / "badge.args"
    runtime.write_text("\n".join([*args[:-1], "BadgeMetrics"]) + "\n", encoding="utf-8")
    java = Path(os.environ["JAVA_HOME"]) / "bin/java.exe" if "JAVA_HOME" in os.environ else "java"
    capture.run(java, "-Djava.awt.headless=true", "@badge.args", folder, "--zero", "--mask", "--glass", cwd=app)
    read(folder / "badges.tsv")
    glass_badges.load(folder / "glass.tsv")
    (folder / "manifest.json").write_text(json.dumps(manifest(folder, versions), indent=2) + "\n", encoding="utf-8")


def measure(folder, output, versions, probes):
    info = json.loads((folder / "manifest.json").read_text(encoding="utf-8"))
    if info != manifest(folder, versions):
        raise ValueError("Badge source, fonts or recorded positions have changed")
    before = [capture.digest(p) for p in probes]
    for exe, name, args in zip(probes, FILES[:2], (("--mask", "--zero"), ("--details",)), strict=True):
        with (output / name).open("wb") as out:
            subprocess.run([exe, *args], stdout=out, check=True,
                           creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
    if before != [capture.digest(p) for p in probes] or info != manifest(folder, fingerprints()):
        raise ValueError("Badge probes or references changed during comparison")
    stats = compare(read(folder / "badges.tsv"), read(output / "badges.tsv"))
    actual = glass_badges.load(output / "glass.tsv")
    if any(len(row) != len(glass_badges.FIELDS) + len(glass_badges.DETAILS) for row in actual.values()):
        raise ValueError("Expected icon and clip measurements")
    expected = glass_badges.load(folder / "glass.tsv")
    valid = glass_badges.compare(expected, actual) == 0
    accurate = sum(actual[k][:6] == row for k, row in expected.items())
    report = dict(reference=capture.digest(folder / "manifest.json"), probes=before, **stats,
                  glass=dict(cases=len(actual), geometry=accurate, valid=valid))
    (output / "metrics.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    print("Badges:", {k: v for k, v in stats.items() if k != "differences"})
    return int(not valid or bool(stats["differences"]))


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    group = parser.add_mutually_exclusive_group(required=True)
    group.add_argument("--source", type=Path, help="pinned upstream checkout")
    group.add_argument("--recorded", type=Path, help="compose/ directory from an earlier capture")
    parser.add_argument("--gradle", type=Path)
    parser.add_argument("--offline", action="store_true")
    parser.add_argument("--rust", type=Path, nargs=2, metavar=("BADGE_EXE", "GLASS_EXE"))
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args(argv)
    dest = args.output.resolve()
    if dest.exists() or (args.recorded and not args.rust):
        parser.error("Supply a new output directory. --recorded requires both --rust probes.")
    versions = fingerprints()
    dest.parent.mkdir(parents=True, exist_ok=True)
    result = 0
    with TemporaryDirectory(dir=dest.parent) as tmp:
        root = Path(tmp) / "badges"
        root.mkdir()
        if args.source:
            folder = root / "compose"
            reference(args.source.resolve(), args.gradle.resolve() if args.gradle else None,
                      args.offline, folder, versions)
        else:
            folder = args.recorded.resolve()
        if args.rust:
            output = root / "rust"
            output.mkdir()
            result = measure(folder, output, versions, [p.resolve(strict=True) for p in args.rust])
        root.rename(dest)
    print("Saved", dest)
    return result


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except (OSError, KeyError, TypeError, csv.Error, ValueError, subprocess.CalledProcessError) as exc:
        print(f"Badge check failed: {exc}", file=sys.stderr)
        raise SystemExit(2)
