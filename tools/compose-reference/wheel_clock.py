# SPDX-License-Identifier: GPL-3.0-only
"""Record and strictly replay the light glass Home wheel at 60 to 240 Hz."""
import argparse
from fractions import Fraction
import hashlib
import json
import os
from pathlib import Path
import re
from tempfile import TemporaryDirectory

import capture as c
import gesture_variants as variants
import gestures as g

SCENE = "light-glass-scroll"
PROBE = c.HERE / "WheelClock.kt"
# Uniform event times are multiples of 1/12 s and must land on a frame.
RATES = (60, 90, 120, 144, 165, 240)
GROUPS = {f"{mode}-{hz}": (mode, hz) for mode in ("pinned", "uniform")
          for hz in RATES if mode == "pinned" or hz % 12 == 0}
STAGES = {i: s for s, i in g.STAGES["scroll"].items()}


def require(ok, reason):
    if not ok:
        raise ValueError(reason)


def overlay():
    original = (c.HERE / "GestureProbe.kt").read_text(encoding="utf-8-sig")
    call = "val ns = nanos(frame)"
    require(original.count(call) == 1, "Review the updated GestureProbe.render clock")
    return original.replace(call, "val ns = WheelClock.nanos(frame)") + "\n" + PROBE.read_text(encoding="utf-8-sig")


def versions():
    return dict(upstream=c.REVISION, harness=c.FINGERPRINT.hexdigest(), runner=c.digest(Path(__file__)),
                overlay=hashlib.sha256(overlay().encode()).hexdigest(), scene=SCENE)


def schedule(mode, hz):
    """Use exact rationals until the single nanosecond rounding step."""
    require((mode, hz) in GROUPS.values(), "Unknown wheel schedule")
    if mode == "uniform":
        unit = hz // 12
        marks = {unit-1: 3, unit: 4, 2*unit: 9, 3*unit: 16, 13*unit-1: 64, 13*unit: 65, 25*unit: 125}
        times = [(Fraction(i, hz), marks.get(i)) for i in range(25*unit + 1)]
    else:
        # Retain the 60 Hz startup, both event times and all six capture times.
        times = [(Fraction(i, 60), i) for i in range(5)]
        for key in (9, 16, 64, 65, 125):
            t, end = times[-1][0] + Fraction(1, hz), Fraction(key, 60)
            while t < end:
                times.append((t, None))
                t += Fraction(1, hz)
            times.append((end, key))
    return [(round(t * 10**9), STAGES.get(key, "-"), {4: 3, 65: -3}.get(key, 0)) for t, key in times]


def plan(clock):
    return [f"{ns}\t{stage}\t{dy}" for ns, stage, dy in clock]


def lines(path):
    return path.read_text(encoding="utf-8-sig").splitlines()


def verify_trace(folder, clock, control):
    path = folder / (SCENE + ".tsv")
    require(lines(folder / "clock.tsv") == plan(clock) and lines(folder / "scene.txt") == [SCENE], folder)
    receipts = [f"{i}\t{ns}\t{ns//10**6}\t{s}" for i, (ns, s, _) in enumerate(clock)]
    require(lines(folder / "returned.tsv") == ["frame\tns\tmillis\tstage", *receipts], "Missing render return")
    timer = lines(folder / "timer.txt")
    require(timer == lines(control / "timer.txt") and len(timer) == 1, "Different timer control")
    check = re.fullmatch(r"press=100 timeout=(\d+) fired=(\d+) withTimeoutAt=500", timer[0])
    require(check and int(check[1]) > 0 and int(check[2])-int(check[1]) in (100, 101), "Invalid timer control")
    origin = variants.inputs(control / (SCENE + ".tsv"))
    events = [row.split("\t")[3:] for row in origin if row.startswith("event\t")]
    require(len(events) == 3, "Expected the original three mouse events")
    expected, markers = [], []
    for i, (ns, stage, dy) in enumerate(clock):
        for kind in (("Move", "Scroll") if dy > 0 else ("Scroll",) if dy else ()):
            event = events.pop(0)
            require(event[0] == kind and float(event[-1]) == (0 if kind == "Move" else dy), kind)
            expected.append("\t".join(["event", str(i), str(ns // 10**6), *event]))
        if stage != "-":
            expected.append(f"capture\t{i}\t{ns}\t{stage}")
            if stage == "idle":
                expected.extend(row for row in origin if row.startswith("target\t"))
            markers.extend([(str(i), stage, "selected", "Home"), (str(i), stage, "position", "0")])
    require(variants.inputs(path) == expected, f"Wrong pointer, stage or timestamp: {path}")
    actual = []
    for line in lines(path):
        if line.startswith(("selected\t", "position\t")):
            tag, index, stage, value = line.split("\t")
            if tag == "position" and g.number(value) == 0:
                value = "0"
            actual.append((index, stage, tag, value))
    require(actual == markers, f"Unexpected selection or pager position: {path}")


def observe(folder, clock, control=None):
    require(lines(folder / "ns.txt") == [str(ns) for ns, _, _ in clock], f"Clock mismatch: {folder}")
    rows = lines(folder / "timeline.tsv")
    require(rows and rows[0] == "scene\tframe\tpage\tposition\tbodyTopPx" and len(rows) == len(clock)-2,
            f"Incomplete timeline: {folder}")
    top = {}
    for i, row in enumerate(rows[1:], 3):
        name, frame, page, x, y = row.split("\t")
        y = g.number(y)
        require((name, frame, page, g.number(x)) == (SCENE, str(i), "Home", 0)
                and y.is_integer() and 0 <= y < g.SIZE[1], f"Bad timeline at {folder} frame {i}")
        top[i] = int(y)
    captures = {s: i for i, (_, s, _) in enumerate(clock) if s != "-"}
    if control is not None:
        verify_trace(folder, clock, control)
        anchors = g.body_samples(folder / (SCENE + ".tsv"))
        require(anchors == {i: top[i] for i in captures.values()}, "Heading and captured nodes disagree")
        require(top[captures["settled"]] < min(top[captures["idle"]], top[captures["restored"]]),
                "Missing reference movement")
    else:
        frames = lines(folder / "frames.tsv")
        require(frames and frames[0] == "name\tframe\tpage\tposition", "Invalid Rust captures")
        for row, (s, i) in zip(frames[1:], captures.items(), strict=True):
            name, frame, page, x = row.split("\t")
            require((name, frame, page, g.number(x)) == (f"{SCENE}-{s}", str(i), "Home", 0), row)
    images = {f"{SCENE}-{s}.png" for s in captures}
    require({p.name for p in folder.glob("*.png")} == images, "Unexpected image set")
    for image in images:
        variants.validate_png(folder / image)
    idle = captures["idle"]
    return dict(uiFrames=len(clock), semanticRows=len(top), firstFrame=idle, captures=captures,
                changeIndices=[i for i in range(idle+1, len(clock)) if top[i] != top[i-1]],
                bodyTravelPx=[top[idle]-top[i] for i in range(idle, len(clock))])


def compare(a, b, clock):
    first = a["firstFrame"]
    require(first == b["firstFrame"] and len(a["bodyTravelPx"]) == len(clock)-first, "Wrong idle or duration")
    pairs = zip(a["bodyTravelPx"], b["bodyTravelPx"], strict=True)
    wrong = [dict(frame=i, ns=clock[i][0], composePx=x, rustPx=y)
             for i, (x, y) in enumerate(pairs, first) if x != y]
    return dict(frames=len(clock)-first, matches=len(clock)-first-len(wrong), mismatches=wrong,
                maxAbsErrorPx=max((abs(r["composePx"]-r["rustPx"]) for r in wrong), default=0))


def hashes(folder):
    return {p.relative_to(folder).as_posix(): c.digest(p) for p in sorted(folder.glob("*/*")) if p.is_file()}


def reference(folder):
    control = folder / "pinned-60"
    g.trace(control / (SCENE + ".tsv"), "scroll", "-glass")
    results = {key: observe(folder / key, schedule(*group), control) for key, group in GROUPS.items()}
    return dict(**versions(), sha256=hashes(folder), observations=results, hardwarePresentationsMeasured=False)


def verified(folder):
    info = json.loads((folder / "manifest.json").read_bytes())
    require(info == reference(folder), "Changed reference or different wheel harness")
    return info


def record(args, folder):
    info = versions()
    stamp = hashlib.sha256((info["harness"] + info["overlay"]).encode()).hexdigest()[:12]
    build = c.TARGET / f"wheel-clock-{c.REVISION[:8]}-{stamp}"
    app = build / "example/shared"
    source = overlay()
    if args.source:
        c.prepare(args.source.resolve(), build, gesture_probe=source)
    elif not build.is_dir():
        raise ValueError(f"Missing dedicated clone {build}. First run with --source.")
    c.check_prepared(build, gesture_probe=source)
    c.compile_reference(build, args.gradle.resolve() if args.gradle else None, args.offline)
    flags = lines(app / "gestures.args")
    require(flags[-1:] == ["GestureProbeKt"] and "-Dkotlinx.coroutines.main.delay=true" in flags,
            "Missing virtual gesture clock")
    java = Path(os.environ["JAVA_HOME"]) / "bin/java.exe" if "JAVA_HOME" in os.environ else "java"
    env = os.environ.copy()
    env.pop("MIUIX_SCROLL_IMAGES", None)
    with TemporaryDirectory(dir=folder.parent) as tmp:
        root = Path(tmp) / "compose"
        runtime = Path(tmp) / "wheel.args"
        runtime.write_text("\n".join([*flags[:-1], "WheelClock", ""]), encoding="utf-8")
        for name, group in GROUPS.items():
            out = root / name
            out.mkdir(parents=True)
            (out / "clock.tsv").write_text("\n".join(plan(schedule(*group))) + "\n", encoding="utf-8")
            c.run(java, "@" + str(runtime), out, cwd=app, env=env)
        c.check_prepared(build, gesture_probe=source)
        require(versions() == info, "Wheel harness changed during capture")
        g.write_json(root / "manifest.json", reference(root))
        root.rename(folder)


def replay(folder, info, exe, dest):
    binary = c.digest(exe)
    original = c.digest(folder / "manifest.json")
    results = {}
    with TemporaryDirectory(dir=dest) as tmp:
        root = Path(tmp) / "rust"
        root.mkdir()
        for name, group in GROUPS.items():
            out, clock = root / name, schedule(*group)
            c.run(exe, "--replay-wheel-clock", folder / name, out)
            observed = observe(out, clock)
            score = compare(info["observations"][name], observed, clock)
            print(name, score["matches"], "/", score["frames"], "max px", score["maxAbsErrorPx"])
            results[name] = dict(**score, rust=observed)
        require(c.digest(exe) == binary and c.digest(folder / "manifest.json") == original
                and verified(folder) == info, "Inputs changed during replay")
        g.write_json(root / "metrics.json", dict(**versions(), binary=binary, reference=original,
                     sha256=hashes(root), strictFirst=results, hardwarePresentationsMeasured=False))
        root.rename(dest / "rust")
    return int(any(row["mismatches"] for row in results.values()))


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    group = parser.add_mutually_exclusive_group(required=True)
    group.add_argument("--source", type=Path, help="prepare a new dedicated clone of the pinned checkout")
    group.add_argument("--reuse", action="store_true", help="verify and rebuild the dedicated clone")
    group.add_argument("--recorded", type=Path, help="verify or replay an existing compose directory without Java")
    parser.add_argument("--gradle", type=Path)
    parser.add_argument("--offline", action="store_true")
    parser.add_argument("--rust", type=Path, help="miuix-desktop with --replay-wheel-clock")
    parser.add_argument("--output", type=Path, help="fresh results directory")
    args = parser.parse_args(argv)
    if args.recorded and not args.rust:
        if args.output:
            parser.error("Verification does not write output")
        verified(args.recorded.resolve())
        print(f"Verified all {len(GROUPS)} reference recordings")
        return 0
    if not args.output or args.output.exists():
        parser.error("Choose a new --output directory")
    dest = args.output.resolve()
    dest.mkdir(parents=True)
    folder = args.recorded.resolve() if args.recorded else dest / "compose"
    if not args.recorded:
        record(args, folder)
    info = verified(folder)
    return replay(folder, info, args.rust.resolve(strict=True), dest) if args.rust else 0


if __name__ == "__main__":
    raise SystemExit(main())
