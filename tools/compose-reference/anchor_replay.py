# SPDX-License-Identifier: GPL-3.0-only
"""Replay the Compose color switches and glass password eye in the release gallery.

Run control_anchors.py --source ... --offline once, then use this script with
--rust target/release/miuix-desktop.exe --output target/anchor-replay.
Both runtimes receive the same physical mouse events and 60 Hz capture schedule.
Only the existing ControlAnchors diagnostic queries Compose semantics. Rust
observations use the rendered switch thumbs, heading, HEX row and eye glyph.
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

import capture
import controls
from control_compare import evaluate, read_frame

THEMES = ("light", "dark")
SLUGS = {"ColorPicker": "color-sections", "ColorPalette": "palette-sections", "Dialog": "glass-eye"}
KEYED = {"Home": 2, "Preferences": 3}
STATES = ("alpha", "off", "preview", "both", "restored")
SHIFTS = (0, -67, 0, 67, 0)
SWITCHES = ("Alpha Slider", "Color Preview") * 2
TAP = 52  # Move, Press, wait, Release, then 48 ticks in ControlAnchors.kt


def require(condition, message):
    if not condition:
        raise ValueError(message)


def layout(route):
    if route.startswith("Color"):
        first = (60 if route == "ColorPicker" else 5) + TAP
        for i, label in enumerate(SWITCHES):
            yield first + i * TAP, label
            yield first + (i + 1) * TAP, "Color Code"
    else:
        frame = 57 if route == "Dialog" else 53
        for i in range(KEYED.get(route, 1)):
            yield frame, f"secure{i + 1}"
        if route == "Dialog":
            yield frame, "input"
            yield frame, "nested"
        yield frame, "toggle"


def center(rect):
    x, y, right, bottom = rect
    return (x + right) / 2, (y + bottom) / 2


def parse(text):
    """Require the complete successful diagnostic, including anchors for the separate keyed-list replay."""
    rows = iter(line.split("\t") for line in text.splitlines()
                if line.startswith(("ANCHOR\t", "CHECKED\t")))
    result = {}
    for theme in THEMES:
        for route in ("ColorPicker", "ColorPalette", "Home", "Preferences", "Dialog"):
            items = []
            for frame, name in layout(route):
                row = next(rows, [])
                require(len(row) == 9 and row[:5] == ["ANCHOR", theme, route, str(frame), name],
                        f"Missing or unexpected {theme} {route} {frame} {name} anchor")
                x, y, r, b = rect = tuple(map(float, row[5:]))
                require(0 <= x < r <= 720 and 0 <= y < b <= 1563, f"Invalid rectangle for {name}")
                items.append(rect)
            require(next(rows, []) == ["CHECKED", theme, route], f"Incomplete {theme} {route} checks")
            if route.startswith("Color"):
                base = items[-1][1]
                require([r[1] - base for r in items[1::2]] == list(SHIFTS[1:]), f"{route} heading shifts")
                require(items[0] == items[4] and items[6][1] - items[2][1] == 134,
                        f"{route} switch positions disagree with the section changes")
            else:
                x, y, r, b = items[1 if route == "Home" else 0]
                cx, cy = center(items[-1])
                require(x <= cx < r and y <= cy < b, f"{route} eye outside secure editor")
                if route == "Dialog":
                    require(items[1][3] <= y < b <= items[2][1], "Glass dialog field order changed")
            result[theme, route] = items
    require(next(rows, None) is None, "Duplicate anchor output")
    return result


def prefix(name, stop):
    source, = (c for c in (*controls.CASES, *controls.BOUNDARIES) if c.name == name)
    trace, stages = controls.trace(source)
    require(stages["settled"] == stop, f"{name} launch clock changed")
    for line in trace.splitlines():
        row = line.split("\t")
        if row[0] == "event" and int(row[1]) <= stop:
            require(row[3] in ("Move", "Press", "Release") and row[6:] == ["0", "0"], "Unexpected launch input")
            yield int(row[1]), row[3], tuple(map(int, row[4:6]))


def trace(route, items):
    if route == "Dialog":
        idle = 57
        events = list(prefix("glass-dialog", idle))
        # Only Show is logged. Hide occupies the same fixed IconButton slot.
        taps = [("shown", center(items[-1])), ("restored", center(items[-1]))]
        x, y, r, b = items[0]
        bounds = math.floor(x), math.floor(y), math.ceil(r), math.ceil(b)
    else:
        picker = route == "ColorPicker"
        idle = 60 if picker else 5
        events = list(prefix("color-hue", idle)) if picker else []
        taps = [("alpha", (360, 459 if picker else 594))]
        taps.extend(zip(STATES[1:], map(center, items[::2]), strict=True))
        bounds = (16, 202, 704, 1563)
    samples = [(idle, "idle")]
    for i, (label, point) in enumerate(taps):
        begin = idle + i * TAP
        events.extend((begin + dt, action, point) for dt, action in ((1, "Move"), (2, "Press"), (4, "Release")))
        samples.extend([(begin + 7, label + "Early"), (begin + 13, label + "Middle"), (begin + TAP, label)])
    case = controls.Boundary(SLUGS[route], route, bounds, tuple(events), tuple(samples))
    body, frames = controls.trace(case)
    return body, frames, list(bounds)


def batch(anchors):
    files, regions, frames = {}, {}, {}
    lines = ["scene\tpage\troute\n"]
    for theme in THEMES:
        for route, slug in SLUGS.items():
            scene = f"{theme}-{slug}"
            lines.append(f"{scene}\t0\t{route}\n")
            body, stages, bounds = trace(route, anchors[theme, route])
            files[scene + ".tsv"] = body
            for stage, frame in stages.items():
                frames[scene + "-" + stage] = frame
                regions[scene + "-" + stage] = bounds
    files["scenes.tsv"] = "".join(lines)
    return files, regions, frames


def thumb(rgb, at, dy):
    # Both default themes use a white, 20 dp thumb on a 49 dp track.
    x, y = map(round, at)
    if not (42 <= x <= 678 and 0 <= y + dy < len(rgb)):
        return None
    white = np.flatnonzero(rgb[y + dy, x - 42:x + 42].min(axis=1) >= 250)
    if not (30 <= len(white) <= 42 and white[-1] - white[0] + 1 == len(white)):
        return None
    return int(white[0]) + int(white[-1]) + 1 > 84


def color_regions(items):
    # SmallTitle's bottom padding is 8 dp. The 56 dp BasicComponent
    # rows start *after* that padding. At 1.75x the first center is
    # 14 + 49 px below the heading. Center the full 86 px sample there
    # so the card's antialiased top edge cannot masquerade as HEX ink.
    _, _, _, b = map(round, items[-1])
    mid = b + 14 + 49
    # The second row ends with the right-aligned opacity. The final 40 dp
    # cover the decimal readout before the 12 + 16 dp right margin.
    return dict(hex=[320, mid - 43, 680, mid + 43],
                opacity=[601, mid + 98 - 43, 671, mid + 98 + 43])


def crop(rgb, bounds, dy=0):
    x, y, right, bottom = bounds
    return rgb[y + dy:bottom + dy, x:right]


def mae(a, b):
    return float(np.abs(np.subtract(a, b, dtype=np.int16)).mean())


def colors(load, items):
    # Match the heading only within each engine. The cross-engine score uses
    # the untouched screenshots, including any measured displacement.
    l, t, r, b = map(round, items[-1])
    regions = color_regions(items)
    require(100 <= t < b and regions["opacity"][3] + 90 <= 1563, "Unexpected Color Code position")
    baseline = load("alpha")
    heading = baseline[t:b, l:r]
    if not heading.size or not np.any(heading != heading[0, 0]):
        return dict(geometryAndSwitchesMatch=False, hexPixelsStable=None, error="Missing Color Code text")

    code = crop(baseline, regions["hex"])
    opacity = crop(baseline, regions["opacity"])
    idle = load("idle")
    initial = crop(idle, regions["hex"])
    opaque = crop(idle, regions["opacity"])
    changed = int(np.count_nonzero(code != initial))
    # The initial "1.0" is shorter than the translucent decimal. Compare
    # only its rightmost digits to exclude changes in the preceding RGB.
    opacity_changed = int(np.count_nonzero(opacity[:, -31:] != opaque[:, -31:]))
    present = all(np.any(area != area[0, 0]) for area in (code, initial, opacity, opaque[:, -31:]))
    alpha = center(items[0])
    px, py = center(items[2])
    observations = {}
    for stage, shift in zip(STATES, SHIFTS, strict=True):
        rgb = baseline if stage == "alpha" else load(stage)
        scores = [(int(np.abs(np.subtract(rgb[t+d:b+d, l:r], heading, dtype=np.int16)).sum()), d)
                  for d in range(-90, 91)]
        (score, dy), (runner_up, _) = sorted(scores)[:2]
        observations[stage] = dict(
            expectedDy=shift, dy=dy if score < runner_up else None, headingMae=score / heading.size,
            alpha=thumb(rgb, alpha, dy), preview=thumb(rgb, (px, py + 67), dy),
            hexMae=mae(code, crop(rgb, regions["hex"], dy)),
            opacityMae=mae(opacity, crop(rgb, regions["opacity"], dy)),
        )
    ok = present and changed > 0 and opacity_changed > 0 and all(
        entry["dy"] == entry["expectedDy"] and entry["alpha"] == (name in ("alpha", "both", "restored"))
        and entry["preview"] == (name in ("preview", "both"))
        for name, entry in observations.items())
    return dict(hexChangedChannels=changed, opacityChangedChannels=opacity_changed,
                states=observations, geometryAndSwitchesMatch=ok,
                opacityPixelsStable=all(entry["opacityMae"] == 0 for entry in observations.values()),
                hexPixelsStable=all(entry["hexMae"] == 0 for entry in observations.values()))


def eye(load, rect):
    x, y, r, b = map(round, rect)
    idle, shown, restored = [load(stage)[y:b, x:r].astype(np.int16) for stage in ("idle", "shown", "restored")]
    # Both final frames have the pointer over the eye. Their difference
    # excludes hover-only activity. Also report the residual vs. pre-hover.
    change = shown - restored
    residual = restored - idle
    return dict(changedPixels=int(np.count_nonzero(change.any(axis=2))),
                toggleMae=float(np.abs(change).mean()), residualMae=float(np.abs(residual).mean())), change


def inspect(root, anchors):
    results = {}
    for theme in THEMES:
        for route, slug in SLUGS.items():
            scene = f"{theme}-{slug}"
            items = anchors[theme, route]
            pair = results[scene] = {}
            deltas = []
            alpha_frames = {}
            for engine in ("compose", "rust"):
                def load(stage):
                    rgb = read_frame(root / engine / f"{scene}-{stage}.png")[0]
                    if stage == "alpha":
                        alpha_frames[engine] = rgb
                    return rgb
                if route == "Dialog":
                    pair[engine], delta = eye(load, items[-1])
                    deltas.append(delta)
                else:
                    pair[engine] = colors(load, items)
            if deltas:
                pair["signedEyeDeltaMae"] = float(np.abs(deltas[0] - deltas[1]).mean())
                # Require the rendered change to be closer to Compose than a
                # stationary icon would be, with no coordinate registration.
                pair["eyeCloserThanNoChange"] = pair["signedEyeDeltaMae"] < pair["compose"]["toggleMae"]
            else:
                # Stability within an engine does not prove that it rendered
                # the same value as Compose. Keep the raw inter-engine scores.
                pair["alphaReadouts"] = {
                    name: dict(region=bounds, mae=mae(crop(alpha_frames["compose"], bounds),
                                                      crop(alpha_frames["rust"], bounds)))
                    for name, bounds in color_regions(items).items()
                }
    return results


def matches(pair):
    if "eyeCloserThanNoChange" in pair:
        return pair["eyeCloserThanNoChange"]
    return all(row["geometryAndSwitchesMatch"] and row["hexPixelsStable"] and row["opacityPixelsStable"]
               for row in (pair["compose"], pair["rust"]))


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--rust", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--anchors", type=Path, help="use a complete UTF-8 control_anchors.py log instead of rerunning it")
    parser.add_argument("--html", action="store_true")
    args = parser.parse_args(argv)
    dest = args.output.resolve()
    if dest.exists():
        parser.error("Use a fresh --output directory.")
    exe = args.rust.resolve(strict=True)
    probe = capture.HERE / "ControlAnchors.kt"
    runner = capture.HERE / "control_anchors.py"
    key = sha256(capture.FINGERPRINT.digest() + probe.read_bytes()).hexdigest()[:12]
    build = capture.TARGET / f"control-anchors-{capture.REVISION[:8]}-{key}"
    app = build / "example/shared"
    capture.check_prepared(build)
    require((app / "src/desktopMain/kotlin" / probe.name).read_bytes() == probe.read_bytes(), "Stale anchor probe")
    if args.anchors:
        raw = args.anchors.read_bytes()
    else:
        raw = subprocess.check_output([sys.executable, "-B", "-X", "utf8", str(runner), "--reuse"],
                                      creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
    anchors = parse(raw.decode("utf-8-sig"))
    files, regions, frames = batch(anchors)
    images = [name + ".png" for name in regions]
    ref = dict(controls.reference_metadata([]), regions=regions, anchorProbe=capture.digest(probe),
               anchorLog=sha256(raw).hexdigest(), anchorSource="external" if args.anchors else "live",
               runner=capture.digest(Path(__file__)), anchorRunner=capture.digest(runner))
    java = Path(os.environ["JAVA_HOME"]) / "bin/java.exe" if "JAVA_HOME" in os.environ else "java"
    dest.parent.mkdir(parents=True, exist_ok=True)
    with TemporaryDirectory(dir=dest.parent) as tmp:
        root = Path(tmp) / "replay"
        compose, rust = root / "compose", root / "rust"
        controls.record(compose, files, images,
                        lambda out: capture.run(java, "@gestures.args", out, "controls", cwd=app), ref)
        controls.validate(compose, files, images, ref)
        meta = dict(ref, rust=capture.digest(exe), reference=capture.digest(compose / "manifest.json"))
        controls.record(rust, {}, images, lambda out: capture.run(exe, "--replay-controls", compose, out), meta)
        report = evaluate(compose, rust, regions, root / "index.html" if args.html else None)
        observations = inspect(root, anchors)
        report.update(meta, frames=frames, observations=observations, scoreTools=controls.SCORE_TOOLS)
        controls.validate(compose, files, images, ref)
        controls.validate(rust, {}, images, meta)
        require(meta["rust"] == capture.digest(exe) and meta["reference"] == capture.digest(compose / "manifest.json"),
                "Reference or binary changed during replay")
        (root / "anchors.log").write_bytes(raw)
        (root / "metrics.json").write_text(json.dumps(report, indent=2, allow_nan=False) + "\n", encoding="utf8")
        root.rename(dest)
    print(f"Compared {len(frames)} captures. See {dest / 'metrics.json'}")
    # A geometry mismatch or a stationary eye is a result. Keep the evidence.
    differences = [name for name, pair in observations.items() if not matches(pair)]
    if differences:
        print("Inspect " + ", ".join(differences))
    return int(bool(differences))


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except (OSError, ValueError, subprocess.CalledProcessError) as exc:
        print(f"Anchor replay failed: {exc}", file=sys.stderr)
        raise SystemExit(2)
