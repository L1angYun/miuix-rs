# SPDX-License-Identifier: GPL-3.0-only
"""Capture, replay or recompare the 60 Hz Compose Desktop navigation gestures."""
import argparse
import hashlib
import json
import math
import os
from pathlib import Path
import re
import subprocess
import sys
from tempfile import TemporaryDirectory

import numpy as np
from PIL import Image

from capture import BUILD, HERE, REVISION, TARGET, check_prepared, compile_reference, digest, prepare, run
from compare import CASES, embed, measure, read

SIZE = (720, 1563, 1.75)
ACTIONS = {"click": "点按", "hold": "长按", "drag": "横拖", "scroll": "滚动"}
LABELS = {"idle": "初始", "press": "按下", "held": "保持按压", "release": "松开",
          "early": "动画前段", "middle": "动画中段", "settled": "稳定", "restored": "返回",
          "drag1": "横拖过半", "drag2": "横拖至终点", "wheel": "滚轮输入"}
# The render schedule is sparse. In particular, hold shifts every sample after press.
STAGES = {
    "click": dict(idle=3, press=9, release=10, early=15, middle=22, settled=70, restored=132),
    "hold": dict(idle=3, press=9, held=46, release=47, early=52, middle=59, settled=107, restored=169),
    "drag": dict(idle=3, press=9, drag1=15, drag2=21, release=22, early=27, middle=34, settled=82),
    "scroll": dict(idle=3, wheel=4, early=9, middle=16, settled=64, restored=125),
}
SCENES = {
    mode + key + ("" if action == "click" else "-" + action): (mode, key, action)
    for mode in ("light", "dark")
    for key in ("-glass", "-original", "-docked")
    for action in ACTIONS
}
PAGES = ("Home", "Icon", "Color", "TextStyle", "Settings")


def samples():
    for prefix, (mode, key, action) in SCENES.items():
        for stage, frame in STAGES[action].items():
            yield f"{prefix}-{stage}", mode, key, action, stage, frame


def nanos(frame):
    return (frame * 1_000_000_000 + 30) // 60


def number(text):
    value = float(text)
    if not math.isfinite(value):
        raise ValueError(f"Non-finite coordinate: {text}")
    return value


def expected_events(action):
    if action == "scroll":
        return [(4, "Move"), (4, "Scroll"), (65, "Scroll")]
    release = STAGES[action]["release"]
    events = [(4, "Move"), (4, "Press")]
    if action == "drag":
        return events + [(i, "Move") for i in range(10, 22)] + [(22, "Release"), (23, "Exit")]
    return events + [(release + offset, kind) for offset, kind in [
        (0, "Move"), (0, "Release"), (1, "Exit"), (61, "Move"), (61, "Press"),
        (62, "Move"), (62, "Release"), (63, "Exit"),
    ]]


def check_pointer(action, targets, frame, event, x, y, dx, dy):
    """Reconstruct GestureProbe.run's input from the recorded accessibility bounds."""
    wheel = 0
    if action == "scroll":
        point = SIZE[0] * .6, SIZE[1] * .5
        if event == "Scroll":
            wheel = 3 if frame == 4 else -3
    elif action == "drag":
        progress = min(1, max(0, (frame - STAGES[action]["press"]) / 12))
        point = tuple(a + (b - a) * progress for a, b in zip(targets["Home"], targets["Color"]))
    else:
        point = targets["Home" if frame > STAGES[action]["settled"] else "Icon"]
    # Offset.toString() rounds target centers to one decimal. Event coordinates
    # retain the original Float precision, including the interpolated drag.
    if max(abs(point[0] - x), abs(point[1] - y)) > .051 or (dx, dy) != (0, wheel):
        raise ValueError(f"Wrong pointer coordinates or wheel delta at frame {frame}: {event}")


def trace(path, action, bar=None):
    """Match each selected node and measured horizontal offset to its capture."""
    captures, selected, positions, events = [], {}, {}, []
    targets = {}
    previous = (-1, -1)
    order = ("event", "capture", "node", "selected", "position", "target")
    for index, line in enumerate(path.read_text(encoding="utf-8-sig").splitlines(), 1):
        fields = line.split("\t")
        kind = fields[0]
        try:
            if kind not in order or len(fields) < 2:
                raise ValueError(f"Unknown or incomplete record: {kind}")
            frame = STAGES[action]["idle"] if kind == "target" else int(fields[1])
            current = (frame, order.index(kind))
            if current < previous:
                raise ValueError(f"Out-of-order {kind} at frame {frame}")
            previous = current
            if kind == "event":
                _, _, ms, event, x, y, dx, dy = fields
                if int(ms) != nanos(frame) // 1_000_000:
                    raise ValueError("Wrong event timestamp")
                events.append((frame, event, number(x), number(y), number(dx), number(dy)))
            elif kind == "capture":
                _, _, ns, stage = fields
                if int(ns) != nanos(frame):
                    raise ValueError("Wrong capture timestamp")
                captures.append((stage, frame))
            elif kind == "node":
                if len(fields) < 5 or not captures or captures[-1][1] != frame:
                    raise ValueError(f"Malformed or misaligned node at frame {frame}")
            elif kind == "target":
                _, page, text = fields
                point = re.fullmatch(r"Offset\(([^,]+), ([^)]+)\)", text)
                if page not in PAGES or page in targets or not point:
                    raise ValueError(f"Invalid or duplicate target: {page}")
                x, y = map(number, point.groups())
                if not (0 <= x < SIZE[0] and SIZE[1] - 110 * SIZE[2] < y < SIZE[1]):
                    raise ValueError(f"Target outside bottom navigation: {page}")
                targets[page] = (x, y)
            elif kind in ("selected", "position"):
                _, _, stage, value = fields
                rows = selected if kind == "selected" else positions
                if STAGES[action].get(stage) != frame or stage in rows:
                    raise ValueError(f"Duplicate or misaligned {kind}: {stage}")
                if kind == "selected":
                    if value not in PAGES:
                        raise ValueError(f"Unknown or missing page: {value}")
                    selected[stage] = value
                else:
                    positions[stage] = number(value)
                    if not 0 <= positions[stage] <= (len(PAGES) - 1) * SIZE[0]:
                        raise ValueError(f"Out-of-range position: {value}")
        except ValueError as exc:
            raise ValueError(f"{path}:{index}: {exc}") from exc
    if captures != list(STAGES[action].items()) or selected.keys() != STAGES[action].keys():
        raise ValueError(f"Missing, duplicate or misaligned capture/selection in {path}")
    if positions.keys() != selected.keys():
        raise ValueError(f"Missing pager position in {path}. Recapture with the current GestureProbe.")
    if set(targets) != set(PAGES) or any(targets[a][0] >= targets[b][0] for a, b in zip(PAGES, PAGES[1:])):
        raise ValueError(f"Missing or unordered navigation targets in {path}")
    if [row[:2] for row in events] != expected_events(action):
        raise ValueError(f"Wrong pointer event sequence in {path}")
    for event in events:
        try:
            check_pointer(action, targets, *event)
        except ValueError as exc:
            raise ValueError(f"{path}: {exc}") from exc
    # Mirror GestureProbe.inspect's assertions. During animation, selection
    # and scroll position are independent observations, never inferred.
    required = {stage: "Home" for stage in ("idle", "held", "restored") if stage in selected}
    if action in ("click", "hold"):
        required["settled"] = "Icon"
    elif action == "drag" and bar is not None:
        required["settled"] = "Color" if bar == "-glass" else "Home"
    for stage, page in required.items():
        if selected[stage] != page:
            raise ValueError(f"Invalid reference selection in {path} at {stage}: expected {page}")
    return {stage: (page, positions[stage]) for stage, page in selected.items()}


def reference_frames(folder):
    timer = (folder / "timer.txt").read_text(encoding="utf-8").strip()
    control = re.fullmatch(r"press=100 timeout=(\d+) fired=(\d+) withTimeoutAt=500", timer)
    press_ms = nanos(4) // 1_000_000
    click_ms = nanos(STAGES["click"]["release"]) // 1_000_000 - press_ms
    held_ms = nanos(STAGES["hold"]["held"]) // 1_000_000 - press_ms
    if (not control or not click_ms < int(control[1]) <= held_ms
            or int(control[2]) - int(control[1]) not in (100, 101)):
        raise ValueError(f"Invalid virtual clock check: {timer}")
    return {f"{prefix}-{stage}": row for prefix, (_, bar, action) in SCENES.items()
            for stage, row in trace(folder / f"{prefix}.tsv", action, bar).items()}


def rust_frames(folder):
    path = folder / "frames.tsv"
    lines = path.read_text(encoding="utf-8-sig").splitlines()
    if not lines or lines[0] != "name\tframe\tpage\tposition":
        raise ValueError(f"Invalid header in {path}")
    expected = {name: frame for name, *_, frame in samples()}
    rows = {}
    for line in lines[1:]:
        name, frame, page, position = line.split("\t")
        if name in rows or expected.get(name) != int(frame):
            raise ValueError(f"Duplicate, unknown or misaligned Rust frame: {name} at {frame}")
        if page not in PAGES:
            raise ValueError(f"Unknown page {page} for {name}")
        offset = number(position)
        if not 0 <= offset <= len(PAGES) - 1:
            raise ValueError(f"Out-of-range Rust position for {name}: {position}")
        rows[name] = (page, offset)
    if rows.keys() != expected.keys():
        raise ValueError(f"Missing Rust frames: {sorted(expected.keys() - rows.keys())}")
    return rows


def capture_names(folder):
    return {p.name for p in folder.iterdir() if p.suffix.lower() in (".png", ".tsv") or p.name == "timer.txt"}


def manifest(folder, engine, revision, reference=None):
    """Hash known files only. Bind a replay to the exact PNGs, traces and timer it consumed."""
    if engine == "compose":
        if revision != REVISION:
            raise ValueError("Wrong Compose revision")
        files = {"timer.txt", *(prefix + ".tsv" for prefix in SCENES)}
    elif engine == "rust" and reference and re.fullmatch(r"[a-f0-9]{64}", revision):
        files = {"frames.tsv"}
    else:
        raise ValueError(f"Unexpected engine, revision or missing reference: {engine}")
    files.update(name + ".png" for name, *_ in samples())
    actual = capture_names(folder)
    if files != actual:
        raise ValueError(f"Missing or unexpected files in {folder}: {sorted(files ^ actual)}")
    info = dict(engine=engine, revision=revision, width=SIZE[0], height=SIZE[1], density=SIZE[2],
                fps=60, sha256={name: digest(folder / name) for name in sorted(files)})
    if engine == "rust":
        info["reference"] = hashlib.sha256(json.dumps(reference, sort_keys=True).encode()).hexdigest()
    return info


def write_json(path, data):
    path.write_text(json.dumps(data, indent=2, ensure_ascii=False, allow_nan=False) + "\n", encoding="utf-8")


def record(dest, engine, revision, draw, reference=None):
    """Only publish files produced by this run, with the manifest written last."""
    dest.mkdir(parents=True, exist_ok=True)
    path = dest / "manifest.json"
    path.unlink(missing_ok=True)
    # Rendering into an existing folder can otherwise re-sign old PNGs or
    # traces if a stale executable skips part of the current schedule.
    with TemporaryDirectory(dir=dest) as work:
        fresh = Path(work)
        draw(fresh)
        info = manifest(fresh, engine, revision, reference)
        (reference_frames if engine == "compose" else rust_frames)(fresh)
        for name, *_ in samples():
            with Image.open(fresh / (name + ".png")) as image:
                if image.format != "PNG" or image.size != SIZE[:2]:
                    raise ValueError(f"Wrong PNG format or dimensions: {name}")
                image.verify()
        extra = capture_names(dest) - info["sha256"].keys()
        if extra:
            raise ValueError(f"Unexpected files in {dest}: {sorted(extra)}")
        for name in info["sha256"]:
            (fresh / name).replace(dest / name)
    write_json(path, info)
    return info


def load_manifest(folder, engine, reference=None):
    info = json.loads((folder / "manifest.json").read_text(encoding="utf-8"))
    if not isinstance(info, dict) or not isinstance(info.get("sha256"), dict) or not isinstance(info.get("revision"), str):
        raise ValueError(f"Malformed capture manifest in {folder}")
    expected = manifest(folder, engine, info.get("revision", ""), reference)
    if info != expected:
        for name, checksum in expected["sha256"].items():
            if info.get("sha256", {}).get(name) != checksum:
                raise ValueError(f"Capture has changed: {folder / name}")
        raise ValueError(f"Wrong metadata or different Compose reference in {folder}")
    return info


def outcomes(items):
    selection = [row["name"] for row in items if not row["match"]]
    position = [row["name"] for row in items if not row["positionMatch"]]
    return dict(mismatches=selection, positionMismatches=position,
                summary=dict(pairs=len(items), selectionMatches=len(items) - len(selection),
                             positionMatches=len(items) - len(position),
                             maxAbsDeltaPixels=max((abs(row["deltaPixels"]) for row in items), default=0)))


def report(directory, data, compose, rust):
    directory.mkdir(parents=True, exist_ok=True)
    template = (HERE / "desktop.html").read_text(encoding="utf-8-sig")
    for gesture, label in ACTIONS.items():
        items = []
        for row in data["items"]:
            if row["gesture"] == gesture:
                filename = row["name"] + ".png"
                items.append(dict(row, a=embed(compose / filename), b=embed(rust / filename)))
        payload = dict(data, gesture=gesture, actionLabel=label, items=items, **outcomes(items))
        html = template.replace("__DATA__", json.dumps(payload, allow_nan=False).replace("<", "\\u003c"))
        (directory / (gesture + ".html")).write_text(html, encoding="utf-8")


def pager_pixels(position):
    # demo.rs rounds the first visible page's translated origin in physical
    # pixels. Match f32 arithmetic and Rust's ties away from zero.
    x = np.float32(position)
    page = int(x)
    fraction = x - np.float32(page)
    shift = float(fraction * np.float32(SIZE[0]))
    return page * SIZE[0] + math.floor(shift + .5)


def compare(output, html=None):
    compose, rust = output / "compose", output / "rust"
    upstream = load_manifest(compose, "compose")
    port = load_manifest(rust, "rust", upstream)
    expected, replay = reference_frames(compose), rust_frames(rust)
    rows = []
    for name, mode, key, action, stage, frame in samples():
        page, position = replay[name]
        selected, offset = expected[name]
        pixels = pager_pixels(position)
        scores = measure(read(compose / (name + ".png")), read(rust / (name + ".png")), key, SIZE[2])
        if scores["size"] != list(SIZE[:2]):
            raise ValueError(f"Wrong PNG dimensions: {name}")
        rows.append(dict(name=name, mode=mode, key=key, label=CASES[key], gesture=action, stage=stage,
                         stageLabel=LABELS[stage], frame=frame, page=page, expected=selected,
                         position=position, pixels=pixels, expectedPixels=offset,
                         deltaPixels=pixels - offset, positionMatch=pixels == offset,
                         match=page == selected, **scores))
        if page != selected:
            print(f"Selection mismatch: {name} frame {frame}: Compose={selected}, Rust={page}", file=sys.stderr)
        if pixels != offset:
            print(f"Position mismatch: {name} frame {frame}: Compose={offset}, Rust={pixels} px", file=sys.stderr)
    data = dict(upstream=REVISION, rust=port["revision"], reference=port["reference"],
                density=SIZE[2], fps=upstream["fps"], wide=False, items=rows, **outcomes(rows))
    write_json(output / "metrics.json", data)
    if html:
        report(html, data, compose, rust)
    print(f"{len(rows)} pairs, {len(data['mismatches'])} selection mismatches, "
          f"{len(data['positionMismatches'])} position mismatches. Results: {output / 'metrics.json'}")
    return bool(data["mismatches"] or data["positionMismatches"])


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    source = parser.add_mutually_exclusive_group()
    source.add_argument("--source", type=Path, help="prepare the pinned Kotlin checkout")
    source.add_argument("--reuse", action="store_true", help="recapture from the prepared clone")
    parser.add_argument("--gradle", type=Path, help="local Gradle executable")
    parser.add_argument("--offline", action="store_true", help="use cached Gradle dependencies")
    parser.add_argument("--rust", type=Path, help="replay with this miuix-desktop executable")
    parser.add_argument("--output", type=Path, default=TARGET / "gestures")
    parser.add_argument("--html", type=Path, help="write four standalone HTML reports here")
    args = parser.parse_args(argv)
    root = args.output.resolve()
    compose, rust = root / "compose", root / "rust"
    if compose.resolve() == rust.resolve():
        parser.error("Keep the original traces separate from the replay.")
    if args.source or args.reuse:
        if args.source:
            prepare(args.source.resolve(), BUILD)
        app = BUILD / "example/shared"
        if not (app / "src/desktopMain/kotlin/GestureProbe.kt").is_file():
            parser.error("Missing prepared clone. First run with --source.")
        check_prepared(BUILD)
        if not args.reuse or not (app / "gestures.args").is_file():
            compile_reference(BUILD, args.gradle.resolve() if args.gradle else None, args.offline)
        java = Path(os.environ["JAVA_HOME"]) / "bin/java.exe" if "JAVA_HOME" in os.environ else "java"
        record(compose, "compose", REVISION,
               lambda dest: run(java, "@gestures.args", dest, *SIZE, "all", "all", "all", cwd=app))
        if not args.rust and not args.html:
            return 0
    if args.rust:
        reference = load_manifest(compose, "compose")
        reference_frames(compose)
        binary = args.rust.resolve()
        record(rust, "rust", digest(binary), lambda dest: run(binary, "--replay-bars", compose, dest), reference)
    return int(compare(root, args.html))


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except (OSError, ValueError, subprocess.CalledProcessError) as exc:
        raise SystemExit(f"Gesture comparison failed: {exc}") from exc
