# SPDX-License-Identifier: GPL-3.0-only
"""Record independent, single-contact Home flings with the prepared Compose scene."""
import argparse
import json
import os
from pathlib import Path
import re
import subprocess
from tempfile import TemporaryDirectory

import numpy as np
from PIL import Image
from compare import read

import capture
from gestures import SIZE, body_samples, nanos, write_json

CASES = (
    ("steady", 12, 0, 108), ("fast", 9, 0, 108), ("held", 12, 6, 108),
    ("m10h0d100", 10, 0, 100),
    ("m24h0d144", 24, 0, 144),
    ("m14h0d154", 14, 0, 154),
    ("m9h0d162", 9, 0, 162),
    ("m8h0d160", 8, 0, 160),
    ("m18h0d144", 18, 0, 144),
    ("m30h0d180", 30, 0, 180),
    ("m15h0d240", 15, 0, 240),
    ("m5h0d90", 5, 0, 90),
    ("m16h0d112", 16, 0, 112),
    ("m14h0d196", 14, 0, 196),
)


def validate_case(folder, scene, steps, pause, tail, distance=108):
    up = 5 + steps + pause
    stages = {3: "idle", 4 + steps: "lastmove", up: "release", up + tail: "end"}
    trace = folder / "trace.tsv"
    records = trace.read_text("utf-8-sig").splitlines()
    captures = [f"capture\t{f}\t{nanos(f)}\t{s}" for f, s in stages.items()]
    if [r for r in records if r.startswith("capture\t")] != captures:
        raise ValueError(f"Wrong capture schedule in {trace}")
    events = [r.split("\t") for r in records if r.startswith("event\t")]
    expected = [(4, "Press"), *((5 + i, "Move") for i in range(steps)), (up, "Release")]
    for event, (frame, kind) in zip(events, expected, strict=True):
        _, index, ms, actual, x, y, dx, dy = event
        target = SIZE[1] * .45 - distance * min(frame - 4, steps) / steps
        if (int(index) != frame or int(ms) != nanos(frame) // 1_000_000 or kind != actual
                or (float(x), float(dx), float(dy)) != (SIZE[0] / 2, 0, 0)
                or not abs(float(y) - target) <= .001):
            raise ValueError(f"Wrong touch at frame {frame} in {trace}")
    anchors = body_samples(trace)
    if anchors.keys() != stages.keys() or anchors[up] >= anchors[3]:
        raise ValueError(f"Missing body anchor or no upward drag in {trace}")
    path = folder / "timeline.tsv"
    lines = iter(path.read_text("utf-8-sig").splitlines())
    if next(lines, "") != "scene\tframe\tpage\tposition\tbodyTopPx":
        raise ValueError(f"Missing timeline header in {path}")
    for frame, line in zip(range(3, up + tail + 1), lines, strict=True):
        name, index, page, offset, top = line.split("\t")
        y = float(top)
        if (name != scene or int(index) != frame or page != "Home" or float(offset) != 0
                or not y.is_integer() or not 0 < y < SIZE[1] or anchors.get(frame, y) != y):
            raise ValueError(f"Invalid scene or anchor at frame {frame} in {path}")
    files = [trace, path]
    for stage in stages.values():
        image = folder / f"{scene}-{stage}.png"
        with Image.open(image) as png:
            if png.format != "PNG" or png.size != SIZE[:2]:
                raise ValueError(f"Unexpected image {image}")
            png.verify()
        files.append(image)
    return files


def validate(folder, theme, mode, tail):
    index, timer = folder / "cases.tsv", folder / "timer.txt"
    expected = [f"{name}\t{theme}\t{mode}\t{n}\t{hold}\t{tail}\t{distance}" for name, n, hold, distance in CASES]
    if index.read_text("utf-8-sig").splitlines() != expected:
        raise ValueError(f"Unexpected cases in {index}")
    check = re.fullmatch(r"press=100 timeout=(\d+) fired=(\d+) withTimeoutAt=500", timer.read_text().strip())
    if not check or int(check[1]) <= 0 or int(check[2]) - int(check[1]) not in (100, 101):
        raise ValueError(f"Invalid virtual clock in {timer}")
    files = [timer, index]
    for name, steps, pause, distance in CASES:
        files.extend(validate_case(folder / name / "compose", f"{theme}-{mode}-scroll", steps, pause, tail, distance))
    return {p.relative_to(folder).as_posix(): capture.digest(p) for p in files}


def read_displacement(path, scene, count):
    rows = iter(path.read_text("utf-8-sig").splitlines())
    if next(rows, "") != "scene\tframe\tpage\tposition\tbodyTopPx":
        raise ValueError(f"Missing timeline header in {path}")
    positions = []
    for i, line in zip(range(3, count + 3), rows, strict=True):
        key, index, page, offset, text = line.split("\t")
        top = float(text)
        if (key != scene or int(index) != i or page != "Home" or float(offset) != 0
                or not top.is_integer() or not 0 < top < SIZE[1]):
            raise ValueError(f"Invalid sample at frame {i} in {path}")
        positions.append(int(top))
    return [positions[0] - y for y in positions]


def compare_case(source, replay, scene, steps, pause, tail):
    release = 2 + steps + pause  # visible frames begin at index 3
    count = release + tail + 1
    ref = read_displacement(source / "timeline.tsv", scene, count)
    actual = read_displacement(replay / "timeline.tsv", scene, count)
    errors = [b - a for a, b in zip(ref, actual, strict=True)]
    images = {}
    for stage in ("idle", "lastmove", "release", "end"):
        file = f"{scene}-{stage}.png"
        ref_png, rust_png = read(source / file), read(replay / file)
        if ref_png.shape != (SIZE[1], SIZE[0], 3) or rust_png.shape != ref_png.shape:
            raise ValueError(f"Wrong image dimensions for {file}")
        images[stage] = float(np.abs(ref_png - rust_png).mean())
    return dict(frames=count, matches=errors.count(0), maxAbsErrorPx=max(map(abs, errors)),
                releaseFrame=release + 3, composeAtRelease=ref[release], rustAtRelease=actual[release],
                composeCoastPx=ref[-1] - ref[release], rustCoastPx=actual[-1] - actual[release],
                compose=ref, rust=actual, imageMae=images)


def replay_cases(source, rust, dest):
    manifest = json.loads((source / "manifest.json").read_text("utf-8"))
    head = (source / "cases.tsv").read_text("utf-8-sig").splitlines()
    if not head or len(head[0].split("\t")) != 7:
        raise ValueError("Missing touch cases")
    _, theme, mode, _, _, tail, _ = head[0].split("\t")
    tail = int(tail)
    if (theme not in ("light", "dark") or mode not in ("glass", "original", "docked")
            or not 30 <= tail <= 1200):
        raise ValueError("Unexpected touch viewport or timing")
    expected = dict(engine="compose", action="touch-fling", fps=60, size=list(SIZE[:2]),
                    density=SIZE[2], revision=capture.REVISION, harness=capture.FINGERPRINT.hexdigest())
    if any(manifest.get(k) != v for k, v in expected.items()):
        raise ValueError("Reference harness, upstream revision or viewport changed")
    if validate(source, theme, mode, tail) != manifest.get("sha256"):
        raise ValueError("Reference samples changed after capture")
    binary = capture.digest(rust)
    with TemporaryDirectory(dir=dest.parent) as tmp:
        fresh = Path(tmp) / "rust"
        capture.run(rust, "--replay-touch", source, fresh)
        scene = f"{theme}-{mode}-scroll"
        cases = {name: compare_case(source / name / "compose", fresh / name, scene, steps, pause, tail)
                 for name, steps, pause, _ in CASES}
        if binary != capture.digest(rust) or validate(source, theme, mode, tail) != manifest["sha256"]:
            raise ValueError("Executable or inputs changed during replay")
        matches = sum(c["matches"] for c in cases.values())
        frames = sum(c["frames"] for c in cases.values())
        peak = max(c["maxAbsErrorPx"] for c in cases.values())
        total_mae = sum(sum(c["imageMae"].values()) for c in cases.values()) / (len(cases) * 4)
        info = dict(engine="rust", binary=binary, reference=capture.digest(source / "manifest.json"),
                    scene=scene, revision=capture.REVISION, fps=60, frames=frames, matches=matches,
                    maxAbsErrorPx=peak, meanImageMae=total_mae, cases=cases)
        write_json(fresh / "metrics.json", info)
        fresh.rename(dest)
    print(f"{scene} matched {matches}/{frames} body positions. Maximum difference {peak} px. "
          f"{len(cases) * 4} image pairs, mean RGB error {total_mae:.5f}.")
    return info


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    source = parser.add_mutually_exclusive_group(required=True)
    source.add_argument("--source", type=Path, help="pinned upstream checkout")
    source.add_argument("--reuse", action="store_true", help="reuse the prepared reference")
    source.add_argument("--recorded", type=Path, help="verified touch capture to replay")
    parser.add_argument("--rust", type=Path, help="miuix-desktop executable for --recorded")
    parser.add_argument("--offline", action="store_true")
    parser.add_argument("--gradle", type=Path)
    parser.add_argument("--output", type=Path, default=capture.TARGET / "touch-fling")
    parser.add_argument("--theme", choices=("light", "dark"), default="light")
    parser.add_argument("--mode", choices=("glass", "original", "docked"), default="glass")
    parser.add_argument("--tail", type=int, default=90, help="frames after release (30..1200)")
    args = parser.parse_args(argv)
    dest = args.output.resolve()
    if dest.exists() or not 30 <= args.tail <= 1200:
        parser.error("Use a new output directory and 30..1200 tail frames")
    if bool(args.recorded) != bool(args.rust):
        parser.error("--recorded and --rust must be used together")
    if args.recorded:
        dest.parent.mkdir(parents=True, exist_ok=True)
        replay_cases(args.recorded.resolve(), args.rust.resolve(), dest)
        return
    if args.source:
        capture.prepare(args.source.resolve(), capture.BUILD)
    capture.check_prepared(capture.BUILD)
    app = capture.BUILD / "example/shared"
    if not args.reuse or not (app / "gestures.args").is_file():
        capture.compile_reference(capture.BUILD, args.gradle.resolve() if args.gradle else None, args.offline)
    java = Path(os.environ["JAVA_HOME"]) / "bin/java.exe" if "JAVA_HOME" in os.environ else "java"
    dest.parent.mkdir(parents=True, exist_ok=True)
    with TemporaryDirectory(dir=dest.parent) as tmp:
        fresh = Path(tmp) / "capture"
        capture.run(java, "@gestures.args", fresh, "touch-fling", args.theme, args.mode, args.tail,
                    *(",".join(map(str, case)) for case in CASES), cwd=app)
        hashes = validate(fresh, args.theme, args.mode, args.tail)
        write_json(fresh / "manifest.json", dict(engine="compose", action="touch-fling", fps=60,
                   size=SIZE[:2], density=SIZE[2], revision=capture.REVISION,
                   harness=capture.FINGERPRINT.hexdigest(), sha256=hashes))
        fresh.rename(dest)
    print(f"Recorded {len(CASES)} Home touch flings in {dest}")


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, subprocess.CalledProcessError) as exc:
        raise SystemExit(f"Touch capture failed: {exc}") from exc
