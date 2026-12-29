# SPDX-License-Identifier: GPL-3.0-only
"""Replay control interactions on the real Compose and Rust demo pages at 60 Hz."""
import argparse
from dataclasses import dataclass
import json
import os
import re
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory

from capture import BUILD, REVISION, TARGET, check_prepared, compile_reference, digest, prepare, run
from control_compare import evaluate, read_frame
from gestures import nanos


@dataclass(frozen=True)
class SheetDrag:
    # Physical center of the resting handle, then offsets from the press
    # at consecutive 60 Hz frames. Release stays at the last movement.
    y: int
    offsets: tuple[int, ...]
    release_gap: int = 1


@dataclass(frozen=True)
class Case:
    # Physical coordinates measured on the 720 x 1563 @ 1.75 reference.
    # Controls receive input through each engine's normal hit testing.
    name: str
    page: int | str
    bounds: tuple[int, int, int, int]
    points: tuple[tuple[int, int], ...]
    dismiss: tuple[int, int] | None = None
    reselection: tuple[int, int] | None = None
    action_switch: tuple[int, int] | None = None
    sheet_drag: SheetDrag | None = None
    open_sheet: tuple[int, int] | None = None
    clear_button: tuple[int, int] | None = None


BAR = (0, 1400, 720, 1563)
OVERLAY = (0, 200, 720, 1563)
OUTSIDE = (125, 174)
# 21 px per frame at 1.75x = 720 dp/s, below the 800 dp/s fling threshold.
SLOW_PULL = tuple(21 * i for i in range(1, 17))
CASES = (
    Case("switch", 0, (30, 745, 154, 843), ((92, 794),)),
    Case("checkbox", 0, (32, 938, 112, 1018), ((72, 978),)),
    Case("search", 0, (0, 0, 720, 360), ((177, 286),)),
    # The expanded capsule ends at x=574. Its 20 dp clear icon has 16 dp end padding.
    Case("search-clear", 0, (10, 230, 710, 340), ((177, 286),), clear_button=(529, 286)),
    # The settled sheets put the ordinary floating label at y=1223..1318
    # and the glass placeholder at y=810..905. Use their real launch rows.
    Case("sheet-field", "BottomSheet", (16, 1210, 704, 1330),
         ((360, 1270),), open_sheet=(350, 311)),
    Case("half-sheet-field", "BottomSheet", (16, 800, 704, 916),
         ((360, 857),), open_sheet=(350, 565)),
    Case("tabs", 0, (10, 1365, 710, 1500), ((360, 1403),)),
    Case("menu", 0, (240, 0, 720, 900), ((570, 59),), OUTSIDE),
    Case("badge", 4, BAR, ((629, 892),)),
    Case("floating", 4, BAR, ((627, 996),)),
    Case("visibility", 4, BAR, ((627, 786),)),
    Case("slider", "Slider", (20, 250, 700, 391), ((245, 351), (272, 351), (335, 351), (431, 351))),
    Case("range", "Slider", (20, 748, 700, 883), ((188, 850), (220, 850), (345, 850), (408, 850))),
    Case("picker", "NumberPicker", (20, 205, 345, 619), ((188, 484),)),
    Case("picker-drag", "NumberPicker", (20, 205, 345, 619),
         ((188, 485), (188, 463), (188, 438), (188, 413), (188, 408), (188, 408))),
    Case("dialog", "Dialog", OVERLAY, ((350, 311),), OUTSIDE),
    Case("glass-dialog", "Dialog", OVERLAY, ((350, 438),), OUTSIDE),
    Case("sheet", "BottomSheet", OVERLAY, ((350, 311),), OUTSIDE),
    # The full-height sheet has no scrim above it. First reselect its
    # Featured tab, then close with the actual header button.
    Case("glass-sheet", "BottomSheet", (0, 0, 720, 1563), ((350, 438),), (59, 91), (125, 174)),
    Case("half-sheet", "BottomSheet", OVERLAY, ((350, 565),), OUTSIDE),
    # Pause eight frames before releasing at 192 and 96 dp respectively.
    # Both distances are well clear of the 150 dp dismissal threshold.
    Case("sheet-dismiss", "BottomSheet", OVERLAY, ((350, 311),),
         sheet_drag=SheetDrag(705, SLOW_PULL, 8)),
    Case("half-sheet-rebound", "BottomSheet", OVERLAY, ((350, 565),),
         sheet_drag=SheetDrag(680, SLOW_PULL[:8], 8)),
    # Velocity should close a short, accelerating 64 dp pull. Reversing a
    # longer pull should keep the full-height sheet open despite its 176 dp drop.
    Case("half-sheet-fling", "BottomSheet", OVERLAY, ((350, 565),),
         sheet_drag=SheetDrag(680, (7, 14, 21, 35, 63, 112))),
    Case("glass-sheet-reverse", "BottomSheet", (0, 0, 720, 1563), ((350, 438),),
         sheet_drag=SheetDrag(21, (84, 210, 336, 420, 385, 308))),
    Case("segment", "Glass Component", (20, 410, 700, 500), ((527, 453),)),
    Case("popup", "Glass Component", (5, 420, 715, 1380), ((360, 721),), OUTSIDE),
    Case("dropdown", "Glass Component", (20, 420, 700, 1380), ((626, 923),), OUTSIDE),
    Case("glass-nav", "Glass Component", BAR, ((240, 1473),)),
    # GlassPage initially shows navigation. The full-width four-action
    # capsule centers Move half a slot left of its midpoint, at x = 360 - 143.5/2.
    Case("glass-action", "Glass Component", BAR, ((288, 1478),), action_switch=(627, 1233)),
    Case("glass-search", "Glass Component", (0, 0, 720, 700), ((570, 59),)),
    # Anchor the original Preferences list at textFieldPreference. The
    # second row is Router. The last two include the wrapping DNS title.
    Case("preference-field", "Preferences", (16, 344, 704, 442), ((608, 393),)),
    Case("preference-disabled", "Preferences", (16, 540, 704, 824), ((608, 748),)),
)


def trace(case):
    rows, stages = [], {}

    def pointer(frame, kind, point, wheel=0):
        rows.append(("event", frame, nanos(frame) // 1_000_000, kind, *point, 0, wheel))

    def capture(frame, label):
        stages[label] = frame
        rows.append(("capture", frame, nanos(frame), label))

    # Both engines position the keyed Preferences section on frame 5.
    # Wait 48 frames before the first capture, then use normal input.
    idle = 53 if case.name in ("preference-field", "preference-disabled") else 5
    if case.open_sheet:
        # Baseline is the open sheet, before focus or text changes.
        pointer(6, "Move", case.open_sheet)
        pointer(7, "Press", case.open_sheet)
        pointer(9, "Release", case.open_sheet)
        idle = 57
    if case.action_switch:
        # Two separate three-line wheel impulses. The first consumes 74 px
        # of title and 149 px of list, the second 3 * 1563/20 px of list.
        # ActionBar is three 105 px rows below the first Layout switch.
        list_point = (360, 1260)
        pointer(5, "Move", list_point)
        pointer(6, "Scroll", list_point, 3)
        pointer(18, "Scroll", list_point, 3)
        capture(54, "navigation")
        pointer(55, "Move", case.action_switch)
        pointer(56, "Press", case.action_switch)
        pointer(58, "Release", case.action_switch)
        capture(61, "closing")
        capture(69, "entering")
        idle = 106  # Allow the 100 ms delay, slide and fade to finish.

    capture(idle, "idle")
    pointer(idle + 1, "Move", case.points[0])
    press = idle + 2
    pointer(press, "Press", case.points[0])
    if case.action_switch:
        # Hold beyond the 150 ms icon fade and capture the independent
        # indicator spring. GlassPage's onAction is empty, so Move stays open.
        capture(press + 5, "pressing")
        capture(press + 16, "pressed")
        release = press + 18
    else:
        capture(press + 1, "pressed")
        for i, point in enumerate(case.points[1:]):
            pointer(press + 2 + i, "Move", point)
        release = press + 1 + len(case.points)
        if len(case.points) > 1:
            capture(release - 1, "drag")
    pointer(release, "Release", case.points[-1])
    if case.action_switch:
        capture(release, "release")
    capture(release + 3, "early")
    capture(release + 9, "middle")
    capture(release + 48, "settled")
    if case.open_sheet or case.clear_button or case.name == "preference-field":
        # Emit one committed scalar at the existing caret. Neither probe
        # supplies a field ID, assigns the model, or requests focus.
        insert = release + 50
        rows.append(("event", insert, nanos(insert) // 1_000_000, "Commit", "米", 0, 0, 0))
        capture(insert + 3, "typing")
        capture(insert + 9, "floating")
        capture(insert + 36, "filled")
        clear = insert + 40
        if case.clear_button:
            pointer(clear - 3, "Move", case.clear_button)
            pointer(clear - 2, "Press", case.clear_button)
            capture(clear - 1, "cleardown")
            pointer(clear, "Release", case.clear_button)
        else:
            rows.append(("event", clear, nanos(clear) // 1_000_000, "Backspace", 0, 0, 0, 0))
        capture(clear + 3, "deleting")
        capture(clear + 36, "cleared")
    if drag := case.sheet_drag:
        start = (360, drag.y)
        down = release + 50
        pointer(down - 1, "Move", start)
        pointer(down, "Press", start)
        capture(down + 6, "grip")
        first = down + 7
        last = first + len(drag.offsets) - 1
        peak = first + drag.offsets.index(max(drag.offsets))
        for frame, dy in enumerate(drag.offsets, first):
            pointer(frame, "Move", (start[0], drag.y + dy))
            if frame == peak and peak < last:
                capture(frame, "turn")
        capture(last, "drag")
        up = last + drag.release_gap
        pointer(up, "Release", (start[0], drag.y + drag.offsets[-1]))
        capture(up, "release")
        capture(up + 3, "spring")
        capture(up + 9, "motion")
        capture(up + 48, "result")
        release = up
    if case.reselection:
        pointer(release + 49, "Move", case.reselection)
        pointer(release + 50, "Press", case.reselection)
        pointer(release + 51, "Release", case.reselection)
        capture(release + 99, "reselected")
        release += 51
    close = case.dismiss or case.action_switch
    if close:
        pointer(release + 49, "Move", close)
        pointer(release + 50, "Press", close)
        pointer(release + 51, "Release", close)
        capture(release + 57, "leaving")
        capture(release + 99, "restored")
    return "".join("\t".join(map(str, row)) + "\n" for row in rows), stages


def batch(cases):
    files = {}
    scenes = ["scene\tpage\troute\n"]
    regions, frames = {}, {}
    for theme in ("light", "dark"):
        for case in cases:
            name = f"{theme}-{case.name}"
            route = (case.page, "-") if isinstance(case.page, int) else (0, case.page)
            if name + ".tsv" in files:
                raise ValueError(f"Duplicate scene: {name}")
            scenes.append(f"{name}\t{route[0]}\t{route[1]}\n")
            files[name + ".tsv"], stages = trace(case)
            for stage, frame in stages.items():
                regions[f"{name}-{stage}"] = list(case.bounds)
                frames[f"{name}-{stage}"] = frame
    files["scenes.tsv"] = "".join(scenes)
    return files, regions, frames


def fingerprints(folder, names):
    return {name: digest(folder / name) for name in names}


def _check_files(folder, traces, images, *, fresh=False):
    expected = set(traces) | set(images)
    actual = {p.name for p in folder.iterdir() if fresh or p.suffix.lower() in (".png", ".tsv")}
    if actual != expected:
        raise ValueError(f"Missing or unexpected files in {folder}: {sorted(actual ^ expected)}")
    for name, text in traces.items():
        if (folder / name).read_bytes() != text.encode():
            raise ValueError(f"Changed pointer trace: {name}")
    return expected


def record(dest, traces, images, draw, metadata):
    dest.mkdir(parents=True, exist_ok=True)
    with TemporaryDirectory(dir=dest) as tmp:
        fresh = Path(tmp)
        for name, text in traces.items():
            (fresh / name).write_bytes(text.encode())
        draw(fresh)
        expected = _check_files(fresh, traces, images, fresh=True)
        # A reference-only invocation returns immediately after recording.
        # Validate even the last PNG before replacing any previous evidence.
        for name in images:
            read_frame(fresh / name)
        old = {p.name for p in dest.iterdir() if p.suffix.lower() in (".png", ".tsv")}
        if old - expected:
            raise ValueError(f"Use a separate --output for this selection: {dest}")
        manifest = dest / "manifest.json"
        data = dict(metadata, sha256=fingerprints(fresh, sorted(expected)))
        pending = fresh / manifest.name
        pending.write_text(json.dumps(data, indent=2, allow_nan=False), encoding="utf8")
        manifest.unlink(missing_ok=True)
        for name in expected:
            (fresh / name).replace(dest / name)
        pending.replace(manifest)


def validate(folder, traces, images, meta):
    expected = _check_files(folder, traces, images)
    previous = json.loads((folder / "manifest.json").read_text(encoding="utf8"))
    if not isinstance(previous, dict):
        raise ValueError(f"Malformed recording manifest: {folder}")
    if "reference" in meta:
        revision = previous.get("rust")
        if not isinstance(revision, str) or not re.fullmatch(r"[0-9a-f]{64}", revision):
            raise ValueError(f"Invalid Rust binary fingerprint: {folder}")
        meta = {"rust": revision, **meta}
    if previous != dict(meta, sha256=fingerprints(folder, sorted(expected))):
        raise ValueError(f"Stale or incomplete recording: {folder}")
    return meta


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    source = parser.add_mutually_exclusive_group()
    source.add_argument("--source", type=Path)
    source.add_argument("--reuse", action="store_true")
    parser.add_argument("--gradle", type=Path)
    parser.add_argument("--offline", action="store_true")
    parser.add_argument("--rust", type=Path)
    parser.add_argument("--cases", nargs="+", choices=[c.name for c in CASES])
    parser.add_argument("--output", type=Path, default=TARGET / "controls")
    parser.add_argument("--html", type=Path)
    args = parser.parse_args(argv)
    selected = [c for c in CASES if not args.cases or c.name in args.cases]
    files, regions, frames = batch(selected)
    images = [name + ".png" for name in regions]
    root = args.output.resolve()
    compose, rust = root / "compose", root / "rust"
    if compose.resolve() == rust.resolve():
        parser.error("Use separate reference and replay directories.")
    if args.html:
        html = args.html.resolve()
        recordings = {compose.resolve(), rust.resolve()}
        programs = {p.resolve() for p in (args.rust, args.gradle) if p}
        # Even a new TSV would invalidate the recording just compared.
        if (html == root / "metrics.json" or html in programs or html.suffix.lower() == ".png"
                or html.parent in recordings and (
                    html.name.lower() == "manifest.json" or html.suffix.lower() == ".tsv")):
            parser.error("Keep HTML separate from programs, metrics and recording files.")
    reference = dict(upstream=REVISION, fps=60, size=[720, 1563], density=1.75)
    if args.source or args.reuse:
        if args.source:
            prepare(args.source.resolve(), BUILD)
        check_prepared(BUILD)
        app = BUILD / "example/shared"
        if not args.reuse or not (app / "gestures.args").is_file():
            compile_reference(BUILD, args.gradle.resolve() if args.gradle else None, args.offline)
        java = Path(os.environ["JAVA_HOME"]) / "bin/java.exe" if "JAVA_HOME" in os.environ else "java"
        record(compose, files, images,
               lambda dest: run(java, "@gestures.args", dest, "controls", cwd=app), reference)
        if not args.rust and not args.html:
            return 0
    validate(compose, files, images, reference)
    meta = dict(reference, reference=digest(compose / "manifest.json"))
    if args.rust:
        binary = args.rust.resolve()
        meta["rust"] = digest(binary)

        def replay(dest):
            run(binary, "--replay-controls", compose, dest)
            if digest(compose / "manifest.json") != meta["reference"] or digest(binary) != meta["rust"]:
                raise ValueError("Reference or binary changed during replay")
            validate(compose, files, images, reference)

        record(rust, {}, images, replay, meta)
    meta = validate(rust, {}, images, meta)
    report = evaluate(compose, rust, regions, args.html)
    report.update(meta, frames=frames)
    with TemporaryDirectory(dir=root) as tmp:
        pending = Path(tmp) / "metrics.json"
        pending.write_text(json.dumps(report, indent=2, allow_nan=False), encoding="utf8")
        pending.replace(root / "metrics.json")
    for item in report["items"]:
        if item["name"].endswith(("-settled", "-restored")):
            activity = item["regionFromIdle"]
            a, b = activity["composeChangedPixels"], activity["rustChangedPixels"]
            if (not a or not b) and (a != b or item["name"].endswith("-settled")):
                print(f"{item['name']}: region pixels changed from idle: Compose {a}, Rust {b}")
    print(f"Compared {len(images)} frames in {2 * len(selected)} scenes. See {root / 'metrics.json'}")
    return 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except (OSError, ValueError, subprocess.CalledProcessError) as exc:
        raise SystemExit(f"Control comparison failed: {exc}") from exc
