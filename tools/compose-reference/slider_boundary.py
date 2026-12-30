# SPDX-License-Identifier: GPL-3.0-only
"""Record actual slider taps on Compose Desktop and compare the public Rust responses."""

import argparse
import csv
import hashlib
import json
import math
import os
from pathlib import Path
import re
import struct
import subprocess
import sys
from tempfile import TemporaryDirectory

import capture

HERE = Path(__file__).resolve().parent
PROBE = HERE / "SliderBoundaryProbe.kt"
INPUT = HERE / "slider_boundary.tsv"
FIELDS = "name kind rtl reverse min max initial upper steps mark threshold x y".split()
HEADER = "name w h downX downY upX upY events".split()


def cases():
    with INPUT.open(encoding="utf-8-sig", newline="") as src:
        rows = csv.DictReader(src, delimiter="\t")
        if rows.fieldnames != FIELDS:
            raise ValueError("Unexpected slider input header")
        result = list(rows)
    if len(result) != 13 or len({c["name"] for c in result}) != len(result):
        raise ValueError("Expected 13 unique slider inputs")
    for c in result:
        if (None in c or None in c.values() or not c["name"] or c["kind"] not in ("h", "v", "range")
                or c["rtl"] not in ("true", "false") or c["reverse"] not in ("true", "false")
                or (c["kind"] == "range") != (c["upper"] != "-")
                or (c["kind"] == "range" and c["reverse"] != "false")):
            raise ValueError(f"Invalid slider input {c}")
    return result


def decode(bits):
    if not re.fullmatch("[0-9a-f]{8}", bits):
        raise ValueError(f"Invalid Float bits {bits}")
    value, = struct.unpack(">f", bytes.fromhex(bits))
    if not math.isfinite(value):
        raise ValueError(f"Nonfinite slider value {bits}")
    return value


def load(path):
    result = {}
    with path.open(encoding="utf-8-sig", newline="") as src:
        rows = csv.reader(src, delimiter="\t")
        if next(rows, None) != HEADER:
            raise ValueError(f"Wrong trace header in {path}")
        for c, row in zip(cases(), rows, strict=True):
            if len(row) != len(HEADER) or c["name"] != row[0]:
                raise ValueError(f"Missing or unexpected observation in {path}: {row}")
            size = (28, 128) if c["kind"] == "v" else (128, 28)
            xy = float(c["x"]), float(c["y"])
            if tuple(map(float, row[1:7])) != size + xy + xy:
                raise ValueError(f"Unexpected geometry or delivered tap in {path}: {row}")
            # A completion with no change is different from one change of a
            # single ULP. Keep every bit and the original dispatch order.
            events = row[-1].split(",")
            if events[-1] != "finish" or events.count("finish") != 1:
                raise ValueError(f"Expected one completed tap in {path}: {row}")
            for event in events[:-1]:
                tag, *bits = event.split(":")
                if tag != "change" or len(bits) != (2 if c["kind"] == "range" else 1):
                    raise ValueError(f"Wrong callback shape in {path}: {row}")
                for b in bits:
                    decode(b)
            result[row[0]] = events
    return result


def describe(events):
    return [{"bits": event, "values": [decode(b) for b in event.split(":")[1:]]}
            for event in events]


def compare(reference, actual):
    if reference.keys() != actual.keys():
        raise ValueError("Observations cover different cases")
    differences = [dict(name=name, compose=describe(ref), rust=describe(actual[name]))
                   for name, ref in reference.items() if ref != actual[name]]
    return dict(cases=len(reference), identical=len(reference)-len(differences), differences=differences)


def versions():
    return dict(upstream=capture.REVISION, harness=capture.FINGERPRINT.hexdigest(),
                kotlin=capture.digest(PROBE), inputs=capture.digest(INPUT),
                runner=capture.digest(Path(__file__)), density=1, hz=60)


def record(folder, info, args):
    source = args.source.resolve(strict=True)
    head = subprocess.check_output(["git", "-C", source, "rev-parse", "HEAD"], text=True).strip()
    if head != capture.REVISION:
        raise ValueError(f"Expected upstream {capture.REVISION}, got {head}")
    stamp = hashlib.sha256((info["kotlin"] + info["harness"]).encode()).hexdigest()[:12]
    build = capture.TARGET / f"slider-boundary-{capture.REVISION[:8]}-{stamp}"
    app = build / "example/shared"
    extra = app / "src/desktopMain/kotlin" / PROBE.name
    if not build.exists():
        capture.prepare(source, build)
        extra.write_bytes(PROBE.read_bytes())
    capture.check_prepared(build)
    if capture.digest(extra) != info["kotlin"]:
        raise ValueError(f"Modified {PROBE.name} in prepared copy")
    capture.compile_reference(build, args.gradle.resolve() if args.gradle else None, args.offline)
    lines = (app / "reference.args").read_text(encoding="utf-8-sig").splitlines()
    if lines[-1:] != ["DesktopReferenceKt"]:
        raise ValueError("Unexpected reference entry point")
    (app / "slider-boundary.args").write_text("\n".join([*lines[:-1], PROBE.stem]) + "\n", encoding="utf-8")
    java = Path(os.environ["JAVA_HOME"]) / "bin/java.exe" if "JAVA_HOME" in os.environ else "java"
    folder.mkdir()
    tsv = folder / "trace.tsv"
    capture.run(java, "@slider-boundary.args", INPUT, tsv, cwd=app)
    load(tsv)
    if versions() != info or capture.digest(extra) != info["kotlin"]:
        raise ValueError("Measurement inputs changed during recording")
    (folder / "manifest.json").write_text(json.dumps(dict(**info, tsv=capture.digest(tsv)), indent=2)
                                          + "\n", encoding="utf-8")


def check_reference(folder, info):
    stamp = json.loads((folder / "manifest.json").read_text(encoding="utf-8"))
    if stamp != dict(**info, tsv=capture.digest(folder / "trace.tsv")):
        raise ValueError("Stale or modified reference capture")
    return stamp


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    source = parser.add_mutually_exclusive_group(required=True)
    source.add_argument("--source", type=Path, help="Pinned upstream checkout")
    source.add_argument("--recorded", type=Path, help="Existing compose/ capture")
    parser.add_argument("--gradle", type=Path)
    parser.add_argument("--offline", action="store_true")
    parser.add_argument("--rust", type=Path, help="Path to the slider_boundary example")
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args(argv)
    dest = args.output.resolve()
    if dest.exists() or (args.recorded and not args.rust):
        parser.error("Choose a new output folder. --recorded requires --rust.")
    cases()
    info = versions()
    dest.parent.mkdir(parents=True, exist_ok=True)
    status = 0
    with TemporaryDirectory(dir=dest.parent) as tmp:
        root = Path(tmp) / "results"
        root.mkdir()
        folder = args.recorded.resolve() if args.recorded else root / "compose"
        if args.source:
            record(folder, info, args)
        if args.rust:
            stamp = check_reference(folder, info)
            reference = load(folder / "trace.tsv")
            exe = args.rust.resolve(strict=True)
            digest = capture.digest(exe)
            rust = root / "rust/trace.tsv"
            rust.parent.mkdir()
            with rust.open("wb") as stream:
                subprocess.run([exe, INPUT], stdout=stream, check=True,
                               creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
            report = compare(reference, load(rust))
            if (versions() != info or digest != capture.digest(exe)
                    or check_reference(folder, info) != stamp):
                raise ValueError("Measurement inputs changed during comparison")
            report.update(reference=stamp, rustExecutable=digest, rustTsv=capture.digest(rust))
            (root / "metrics.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
            print(f"{report['identical']}/{report['cases']} identical")
            status = int(bool(report["differences"]))
        root.rename(dest)
    print("Saved", dest)
    return status


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except (ValueError, TypeError, KeyError, csv.Error, OSError, subprocess.CalledProcessError) as exc:
        print(f"Slider boundary check failed: {exc}", file=sys.stderr)
        raise SystemExit(2)
