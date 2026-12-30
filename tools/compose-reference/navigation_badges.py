# SPDX-License-Identifier: GPL-3.0-only
"""Record and compare ordinary docked NavigationBar badges. No glass scenes."""

import argparse
import csv
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory

import capture

PROBE = capture.HERE / "NavigationBadgeMetrics.kt"
FONTS = ("MiSans-Medium.ttf", "MiSans-Semibold.ttf", "MiSans-Bold.ttf")
MODES = ("IconAndText", "IconOnly", "IconWithSelectedLabel")
FRAMES = (3, 4, 10, 15, 26, 27, 33, 38, 49)
IDENTITY = "density fontScale count mode direction frame selected index label".split()
FIELDS = ("barWidthPx barHeightPx itemLeftPx itemTopPx itemRightPx itemBottomPx "
          "leftPx topPx rightPx bottomPx").split()


def expected():
    for density in (1., 1.75, 2.):
        for scale in (1., 1.2, 2.):
            for count in (3, 4, 5):
                for mode in MODES:
                    for direction in ("Ltr", "Rtl"):
                        for frame in FRAMES:
                            selected = 0 if frame < 4 else count - 1 if frame < 27 else count // 2
                            for i in range(count):
                                label = "999+" if i == count - 1 else ("1", "dot", "88", "99+")[i]
                                yield density, scale, count, mode, direction, frame, selected, i, label


KEYS = frozenset(expected())


def load(path):
    result = {}
    with path.open(encoding="utf-8-sig", newline="") as stream:
        rows = csv.reader(stream, delimiter="\t")
        if next(rows, []) != IDENTITY + FIELDS:
            raise ValueError(f"Wrong header in {path}")
        for n, row in enumerate(rows, 2):
            if len(row) != len(IDENTITY + FIELDS):
                raise ValueError(f"Wrong column count {path}:{n}")
            key = (float(row[0]), float(row[1]), int(row[2]), row[3], row[4],
                   int(row[5]), int(row[6]), int(row[7]), row[8])
            if key not in KEYS or key in result:
                raise ValueError(f"Unknown or repeated observation {path}:{n} {key}")
            result[key] = tuple(map(int, row[9:]))
    missing = KEYS - result.keys()
    if missing:
        raise ValueError(f"{len(missing)} missing observations in {path}, first {min(missing)}")
    # Detect stale positioning callbacks or a bypassed animation clock on
    # either side. Compare local Y so an unrelated row-height change cannot
    # masquerade as an icon transition. Do not shift or interpolate frames.
    for d, scale, count, mode, direction, frame, _, i, label in KEYS:
        if mode != "IconWithSelectedLabel" or frame != 3 or i != 0:
            continue
        def top(f, selected):
            row = result[d, scale, count, mode, direction, f, selected, i, label]
            return row[7] - row[3]
        first, last = top(3, 0), top(26, count - 1)
        if not (first < last and any(first < top(f, count - 1) < last for f in (10, 15))):
            raise ValueError(f"Missing first-item motion in {path}: {d} {scale} {count} {direction}")
    return result


def compare(reference, actual):
    groups = {name: dict(total=0, identical=0, bar=0, item=0, badge=0)
              for name in ("settled", "switch", "tween")}
    differences = []
    for key in sorted(KEYS):
        _, _, _, mode, direction, frame, _, _, _ = key
        phase = ("settled" if frame in (3, 26, 49) else
                 "tween" if mode == "IconWithSelectedLabel" else "switch")
        group = groups[phase]
        group["total"] += 1
        ref, row = reference[key], actual[key]
        group["bar"] += ref[:2] == row[:2]
        group["item"] += ref[2:6] == row[2:6]
        group["badge"] += ref[6:] == row[6:]
        w, h, il, it, ir, ib, l, t, r, b = row
        valid = (0 <= il < ir <= w and 0 <= it < ib <= h and l < r and t < b and
                 r - l >= b - t and t >= it and (r <= ir if direction == "Ltr" else l >= il))
        if row == ref and valid:
            group["identical"] += 1
        else:
            delta = {name: v - u for name, u, v in zip(FIELDS, ref, row, strict=True) if u != v}
            differences.append(dict(key=key, rustMinusCompose=delta, valid=valid))
    return dict(cases=len(KEYS), identical=len(KEYS)-len(differences), groups=groups,
                differences=differences)


def versions(probe=PROBE):
    fonts = Path(os.environ.get("MIUIX_REFERENCE_FONTS", "C:/Windows/Fonts"))
    info = dict(upstream=capture.REVISION, harness=capture.FINGERPRINT.hexdigest(),
                kotlin=capture.digest(probe), fonts={f: capture.digest(fonts / f) for f in FONTS})
    if probe != PROBE:
        info.update(profile="motion", runner=capture.digest(Path(__file__)),
                    validator=capture.digest(capture.HERE / "navigation_badge_motion.py"))
    return info


def record(folder, info, args, probe=PROBE, filename="navigation.tsv", read=load):
    stamp = hashlib.sha256((info["kotlin"] + info["harness"]).encode()).hexdigest()[:12]
    build = capture.TARGET / f"nav-badge-{capture.REVISION[:8]}-{stamp}"
    app = build / "example/shared"
    extra = app / "src/desktopMain/kotlin" / probe.name
    if not build.exists():
        capture.prepare(args.source.resolve(), build)
        extra.write_bytes(probe.read_bytes())
    capture.check_prepared(build)
    if capture.digest(extra) != info["kotlin"]:
        raise ValueError(f"Modified {probe.name} in the prepared copy")
    capture.compile_reference(build, args.gradle.resolve() if args.gradle else None, args.offline)
    lines = (app / "reference.args").read_text(encoding="utf-8-sig").splitlines()
    if lines[-1:] != ["DesktopReferenceKt"]:
        raise ValueError("Unexpected reference entry point")
    (app / "nav-badge.args").write_text("\n".join([*lines[:-1], probe.stem]) + "\n",
                                        encoding="utf-8")
    java = Path(os.environ["JAVA_HOME"]) / "bin/java.exe" if "JAVA_HOME" in os.environ else "java"
    folder.mkdir()
    tsv = folder / filename
    capture.run(java, "-Djava.awt.headless=true", "@nav-badge.args", tsv, cwd=app)
    read(tsv)
    if versions(probe) != info:
        raise ValueError("Measurement inputs changed during recording")
    (folder / "manifest.json").write_text(json.dumps(dict(**info, tsv=capture.digest(tsv)), indent=2)
                                          + "\n", encoding="utf-8")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    source = parser.add_mutually_exclusive_group(required=True)
    source.add_argument("--source", type=Path)
    source.add_argument("--recorded", type=Path, help="Prior compose/ directory")
    parser.add_argument("--gradle", type=Path)
    parser.add_argument("--offline", action="store_true")
    parser.add_argument("--rust", type=Path, help="navigation_badge_metrics.exe")
    parser.add_argument("--motion", action="store_true",
                        help="Separate 60/90/120 Hz retarget and system inset traces")
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    dest = args.output.resolve()
    if dest.exists() or (args.recorded and not args.rust):
        parser.error("Choose a new output folder. --recorded requires --rust.")
    probe, filename, read, check = PROBE, "navigation.tsv", load, compare
    if args.motion:
        import navigation_badge_motion as motion
        probe, filename = capture.HERE / "NavigationBadgeMotion.kt", "motion.tsv"
        read, check = motion.load, motion.compare
    info = versions(probe)
    dest.parent.mkdir(parents=True, exist_ok=True)
    status = 0
    with TemporaryDirectory(dir=dest.parent) as tmp:
        root = Path(tmp) / "results"
        root.mkdir()
        folder = args.recorded.resolve() if args.recorded else root / "compose"
        if args.source:
            record(folder, info, args, probe, filename, read)
        if args.rust:
            tsv = folder / filename
            stamp = json.loads((folder / "manifest.json").read_text(encoding="utf-8"))
            if stamp != dict(**info, tsv=capture.digest(tsv)):
                raise ValueError("Stale or modified reference capture")
            exe = args.rust.resolve(strict=True)
            digest = capture.digest(exe)
            output = root / "rust"
            output.mkdir()
            rust = output / filename
            with rust.open("wb") as stream:
                subprocess.run([exe, "--motion"] if args.motion else [exe], stdout=stream, check=True,
                               creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
            report = check(read(tsv), read(rust))
            if (versions(probe) != info or digest != capture.digest(exe)
                    or stamp["tsv"] != capture.digest(tsv)):
                raise ValueError("Measurement inputs changed during comparison")
            report.update(reference=stamp, rustExecutable=digest, rustTsv=capture.digest(rust))
            summary = "motion.json" if args.motion else "metrics.json"
            (root / summary).write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
            print(f"{report['identical']}/{report['cases']} identical", report["groups"])
            status = int(bool(report["differences"]))
        root.rename(dest)
    print("Saved", dest)
    return status


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except (ValueError, TypeError, KeyError, csv.Error, OSError, subprocess.CalledProcessError) as exc:
        print(f"Docked badge check failed: {exc}", file=sys.stderr)
        raise SystemExit(2)
