# SPDX-License-Identifier: GPL-3.0-only
"""Replay the Home and Preferences password actions in an independent Compose build.

Use --source PATH --offline on the first run and --reuse on subsequent runs.
Supply the full control_anchors.py log via --anchors. Both renderers read the
same 60 Hz traces. Compose checks each tap against the live eye's center.
"""
import argparse
from hashlib import sha256
import json
import math
import os
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory

import numpy as np

import anchor_replay as anchors
import capture
import controls
from control_compare import evaluate, read_frame


LISTS = {"Home": ("home-eye", "-"), "Preferences": ("preference-eye", "Preferences")}


def batch(measured):
    files, regions, frames = {}, {}, {}
    scenes = ["scene\tpage\troute\n"]
    for theme in anchors.THEMES:
        for route, (slug, destination) in LISTS.items():
            name = f"{theme}-{slug}"
            scenes.append(f"{name}\t0\t{destination}\n")
            *fields, eye = measured[theme, route]
            anchors.require(len(fields) == anchors.KEYED[route] and
                            all(a[3] <= b[1] for a, b in zip(fields, fields[1:])),
                            f"Invalid password field order in {name}")
            bounds = (math.floor(min(r[0] for r in fields)), math.floor(fields[0][1]),
                      math.ceil(max(r[2] for r in fields)), math.ceil(fields[-1][3]))
            point = anchors.center(eye)
            idle = next(anchors.layout(route))[0]
            taps, stages = [], [(idle, "idle")]
            for index, label in enumerate(("shown", "restored")):
                start = idle + index * anchors.TAP
                taps.extend((start + dt, kind, point) for dt, kind in ((1, "Move"), (2, "Press"), (4, "Release")))
                stages.extend((start + dt, label + suffix) for dt, suffix in
                              ((4, "Release"), (7, "Early"), (13, "Middle"), (anchors.TAP, "")))
            case = controls.Boundary(slug, 0 if route == "Home" else destination, bounds, tuple(taps), tuple(stages))
            files[name + ".tsv"], samples = controls.trace(case)
            for stage, frame in samples.items():
                frames[name + "-" + stage] = frame
                regions[name + "-" + stage] = list(bounds)
    files["scenes.tsv"] = "".join(scenes)
    return files, regions, frames


def inspect(root, measured):
    observations = {}
    for theme in anchors.THEMES:
        for route, (slug, _) in LISTS.items():
            name = f"{theme}-{slug}"
            rect = measured[theme, route][-1]
            pair = observations[name] = {"eyeBounds": rect}
            changes = []
            for engine in ("compose", "rust"):
                def load(stage):
                    return read_frame(root / engine / f"{name}-{stage}.png")[0]
                pair[engine], delta = anchors.eye(load, rect)
                changes.append(delta)
            pair["signedEyeDeltaMae"] = float(np.abs(changes[0] - changes[1]).mean())
            pair["eyeCloserThanNoChange"] = pair["signedEyeDeltaMae"] < pair["compose"]["toggleMae"]
    return observations


def prepare(args, probe, code):
    key = sha256(capture.FINGERPRINT.digest() + code).hexdigest()[:12]
    build = capture.TARGET / f"secure-fields-{capture.REVISION[:8]}-{key}"
    app = build / "example/shared"
    extra = app / "src/desktopMain/kotlin" / probe.name
    if not build.exists():
        if args.reuse:
            raise ValueError("No matching independent probe build. Use --source first.")
        capture.prepare(args.source.resolve(), build)
        extra.write_bytes(code)
    capture.check_prepared(build)
    anchors.require(extra.read_bytes() == code, "Changed secure field probe")
    if not args.reuse:
        capture.compile_reference(build, args.gradle.resolve() if args.gradle else None, args.offline)
    lines = (app / "gestures.args").read_text(encoding="utf-8-sig").splitlines()
    anchors.require(lines[-1:] == ["GestureProbeKt"], "Unexpected gesture entry point")
    return app, "\n".join([*lines[:-1], probe.stem]) + "\n"


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--source", type=Path)
    mode.add_argument("--reuse", action="store_true")
    parser.add_argument("--gradle", type=Path)
    parser.add_argument("--offline", action="store_true")
    parser.add_argument("--anchors", type=Path, required=True)
    parser.add_argument("--rust", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--html", action="store_true")
    args = parser.parse_args(argv)
    dest = args.output.resolve()
    if dest.exists():
        parser.error("Use a fresh --output directory.")
    exe = args.rust.resolve(strict=True)
    raw = args.anchors.read_bytes()
    measured = anchors.parse(raw.decode("utf-8-sig"))
    files, regions, frames = batch(measured)
    images = [name + ".png" for name in frames]
    probe = capture.HERE / "SecureFieldProbe.kt"
    code = probe.read_bytes()
    app, command = prepare(args, probe, code)
    java = Path(os.environ["JAVA_HOME"]) / "bin/java.exe" if "JAVA_HOME" in os.environ else "java"
    ref = dict(controls.reference_metadata([]), regions=regions, secureProbe=sha256(code).hexdigest(),
               anchorLog=sha256(raw).hexdigest(), anchorTools=capture.digest(Path(anchors.__file__)),
               runner=capture.digest(Path(__file__)))
    dest.parent.mkdir(parents=True, exist_ok=True)
    with TemporaryDirectory(dir=dest.parent) as tmp:
        root = Path(tmp) / "replay"
        runtime = Path(tmp) / "secure.args"
        runtime.write_text(command, encoding="utf8")
        compose, rust = root / "compose", root / "rust"
        controls.record(compose, files, images, lambda out: capture.run(java, "@" + str(runtime), out, cwd=app), ref)
        controls.validate(compose, files, images, ref)
        meta = dict(ref, rust=capture.digest(exe), reference=capture.digest(compose / "manifest.json"))
        controls.record(rust, {}, images, lambda out: capture.run(exe, "--replay-controls", compose, out), meta)
        report = evaluate(compose, rust, regions, root / "index.html" if args.html else None)
        observations = inspect(root, measured)
        report.update(meta, frames=frames, observations=observations, scoreTools=controls.SCORE_TOOLS)
        controls.validate(compose, files, images, ref)
        controls.validate(rust, {}, images, meta)
        anchors.require(meta["rust"] == capture.digest(exe) and
                        meta["reference"] == capture.digest(compose / "manifest.json"),
                        "Reference or binary changed during replay")
        (root / "anchors.log").write_bytes(raw)
        (root / "metrics.json").write_text(json.dumps(report, indent=2, allow_nan=False) + "\n", encoding="utf8")
        root.rename(dest)
    print(f"Compared {len(frames)} keyed captures. See {dest / 'metrics.json'}")
    return int(any(not pair["eyeCloserThanNoChange"] for pair in observations.values()))


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except (OSError, ValueError, subprocess.CalledProcessError) as exc:
        print(f"Secure field replay failed: {exc}", file=sys.stderr)
        raise SystemExit(2)
