# SPDX-License-Identifier: GPL-3.0-only
"""Compare one verified gestures.py replay with independent Kotlin scroll runs.

python -B gesture_variants.py --output target/motion13 --repeat target/motion11scroll2 target/motion11scroll3

Exit 1 still means a strict mismatch against the original timeline. The extra
observations explain variability, without changing that verdict or metrics.json.
"""
import argparse
from pathlib import Path
import sys

from PIL import Image

import gestures as g


def scroll_scenes():
    return {name: bar for name, (_, bar, action) in g.SCENES.items() if action == "scroll"}


def inputs(path):
    # Nodes and selected/position records are renderer outputs, not inputs.
    return [line for line in path.read_text(encoding="utf-8-sig").splitlines()
            if line.startswith(("target\t", "event\t", "capture\t"))]


def validate_png(path):
    with Image.open(path) as image:
        if image.format != "PNG" or image.size != g.SIZE[:2] or image.n_frames != 1:
            raise ValueError(f"Wrong PNG format or dimensions: {path}")
        image.verify()


def read_repeat(folder, original, files):
    """Validate raw GestureProbe ‘all all scroll’ output without re-signing it."""
    actual = g.capture_names(folder)
    if actual != files:
        raise ValueError(f"{folder}: missing or unexpected files: {sorted(actual ^ files)}")
    if (folder / "timer.txt").read_bytes() != (original / "timer.txt").read_bytes():
        raise ValueError(f"{folder}: different timer control")
    path = folder / g.TIMELINE
    lines = iter(path.read_text(encoding="utf-8-sig").splitlines())
    if next(lines, None) != "scene\tframe\tpage\tposition\tbodyTopPx":
        raise ValueError(f"Invalid header in {path}")
    stages = {frame: stage for stage, frame in g.STAGES["scroll"].items()}
    rows, invalid = {}, {}
    for scene, bar in scroll_scenes().items():
        trace = folder / (scene + ".tsv")
        samples = g.trace(trace, "scroll", bar)
        if inputs(trace) != inputs(original / trace.name):
            raise ValueError(f"Different targets, events or capture times in {trace}")
        anchors = g.body_samples(trace)
        if anchors.keys() != stages.keys():
            raise ValueError(f"Missing Basic Component nodes in {trace}")
        start = anchors[g.STAGES["scroll"]["idle"]]
        for frame in range(min(stages), max(stages) + 1):
            try:
                name, index, page, x, top = next(lines, "").split("\t")
                if name != scene or int(index) != frame:
                    raise ValueError(f"Expected {scene}, got {name} frame {index}")
                pos, y = g.number(x), g.number(top)
                if page not in g.PAGES or not 0 <= pos <= (len(g.PAGES) - 1) * g.SIZE[0]:
                    raise ValueError("Invalid selection or horizontal offset")
                if not y.is_integer() or not 0 <= y < g.SIZE[1]:
                    raise ValueError("Invalid body anchor")
                if frame in stages and (samples[stages[frame]] != (page, pos) or anchors[frame] != y):
                    raise ValueError("Timeline disagrees with captured semantics")
                rows[scene, frame] = (page, pos, int(start - y))
            except ValueError as exc:
                raise ValueError(f"{path}: {scene} frame {frame}: {exc}") from exc
        # Preserve physically observed stalls for diagnosis. Apply the same
        # eligibility checks as gestures.timeline before accepting a match.
        settled = anchors[g.STAGES["scroll"]["settled"]]
        if settled >= start:
            invalid[scene] = "No forward body movement"
        elif anchors[g.STAGES["scroll"]["restored"]] <= settled:
            invalid[scene] = "No reverse body movement"
    if next(lines, None) is not None:
        raise ValueError(f"Unexpected rows at end of {path}")
    return rows, invalid


def profiles(runs, rust, exclusions):
    """Classify full observed (selected, horizontal px, vertical px) tuples.

    A scene matches only if a single run survives every frame. The intersection
    across scenes answers the separate question of matching a whole invocation.
    """
    scene_results = {}
    complete = set(range(1, len(runs) + 1))
    for scene in scroll_scenes():
        eligible = [i for i in range(1, len(runs) + 1) if scene not in exclusions[i - 1]]
        survivors = set(eligible)
        frames = variable = 0
        stable_wrong, unseen, details = [], [], []
        for key, observed in rust.items():
            if key[0] != scene:
                continue
            frames += 1
            frame = key[1]
            candidates = {}
            for i in eligible:
                candidates.setdefault(runs[i - 1][key], []).append(i)
            survivors.intersection_update(candidates.get(observed, ()))
            if len(candidates) > 1:
                variable += 1
            elif observed not in candidates:
                stable_wrong.append(frame)
            if observed not in candidates:
                unseen.append(frame)
            if len(candidates) > 1 or observed not in candidates:
                details.append(dict(frame=frame, rust=observed,
                                    candidates=[dict(value=v, runs=ids) for v, ids in candidates.items()]))
        complete.intersection_update(survivors)
        scene_results[scene] = dict(runs=eligible, frames=frames, stableFrames=frames - variable,
                                    variableFrames=variable, stableMismatches=stable_wrong,
                                    unseenFrames=unseen, matchingRuns=sorted(survivors), details=details)
    scenes = list(scene_results.values())
    return dict(frames=sum(s["frames"] for s in scenes),
                stableFrames=sum(s["stableFrames"] for s in scenes),
                variableFrames=sum(s["variableFrames"] for s in scenes),
                stableMismatches=sum(len(s["stableMismatches"]) for s in scenes),
                unseenFrames=sum(len(s["unseenFrames"]) for s in scenes),
                matchingScenes=sum(bool(s["matchingRuns"]) for s in scenes),
                matchingRuns=sorted(complete), scenes=scene_results)


def compare(root, repeat_folders, original=None):
    original = original or root / "compose"
    folders = [original, *repeat_folders]
    if len(folders) < 2 or len({p.resolve() for p in folders}) != len(folders):
        raise ValueError("Provide distinct capture directories for at least two observations")
    rust = root / "rust"
    reference = g.load_manifest(original, "compose")
    replay = g.load_manifest(rust, "rust", reference)
    if g.TIMELINE not in reference["sha256"]:
        raise ValueError("This diagnostic requires both continuous timelines")
    expected = g.timeline(original, "compose", g.reference_frames(original))
    actual = g.timeline(rust, "rust", g.rust_frames(rust))
    strict = g.timeline_summary(list(g.timeline_rows(expected, actual)))
    first = {k: v for k, v in expected.items() if v[2] is not None}
    physical = {k: (actual[k][0], g.pager_pixels(actual[k][1]), actual[k][2]) for k in first}
    files = {"timer.txt", g.TIMELINE, *(s + ".tsv" for s in scroll_scenes()),
             *(name + ".png" for name, _, _, action, *_ in g.samples() if action == "scroll")}
    observations, exclusions, reports = [], [], []
    for index, folder in enumerate(folders, 1):
        rows, invalid = (first, {}) if index == 1 else read_repeat(folder, original, files)
        hashes = {k: g.digest(folder / k) for k in sorted(files)}
        for name in hashes:
            if name.endswith(".png"):
                validate_png(folder / name)
                if index == 1:
                    validate_png(rust / name)
        changes = [k for k, sha in hashes.items() if sha != reference["sha256"][k]]
        summary = g.timeline_summary(list(g.timeline_rows(rows, actual)))
        reports.append(dict(id=index, folder=folder.name, sha256=hashes,
                            changedPNGs=[k for k in changes if k.endswith(".png")],
                            changedTraces=[k for k in changes if k.endswith(".tsv") and k != g.TIMELINE],
                            ineligibleScenes=invalid, scroll=summary))
        observations.append(rows)
        exclusions.append(invalid)
    return dict(upstream=g.REVISION, reference=replay["reference"], rust=replay["revision"],
                size=list(g.SIZE[:2]), density=g.SIZE[2], fps=reference["fps"],
                tupleColumns=["page", "horizontalPixels", "verticalPixels"],
                strictFirst=strict, runs=reports,
                observed=profiles(observations, physical, [{} for _ in folders]),
                eligible=profiles(observations, physical, exclusions))


def describe(data):
    strict = data["strictFirst"]
    print(f"Strict first: {len(strict['mismatches'])}/{strict['frames']} mismatched frames")
    for run in data["runs"]:
        s = run["scroll"]
        print(f"Run {run['id']} ({run['folder']}): {len(s['mismatches'])}/{s['frames']} scroll mismatches, "
              f"{len(run['changedPNGs'])} changed PNGs, ineligible: {run['ineligibleScenes'] or 'none'}")
    for kind in ("observed", "eligible"):
        p = data[kind]
        print(f"{kind}: {p['stableFrames']} stable ({p['stableMismatches']} mismatched), "
              f"{p['variableFrames']} variable, {p['unseenFrames']} unseen, "
              f"{p['matchingScenes']}/{len(p['scenes'])} whole-scene matches, "
              f"whole-run matches: {p['matchingRuns']}")
    for scene, summary in data["eligible"]["scenes"].items():
        print(f"  {scene}: matching whole trajectories {summary['matchingRuns']}")


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", required=True, type=Path, help="verified gestures.py replay directory")
    parser.add_argument("--reference", type=Path, help="original Compose folder, defaults to OUTPUT/compose")
    parser.add_argument("--repeat", required=True, type=Path, nargs="+", help="raw Kotlin scroll-only folders")
    parser.add_argument("--json", type=Path, help="independent report, defaults to OUTPUT/gesture-variants.json")
    args = parser.parse_args(argv)
    original = args.reference or args.output / "compose"
    report = (args.json or args.output / "gesture-variants.json").resolve()
    sources = [original, args.output / "compose", args.output / "rust", *args.repeat]
    if (report.suffix.lower() != ".json" or report.name.lower() in {"metrics.json", "manifest.json"}
            or any(report.is_relative_to(p.resolve()) for p in sources)):
        parser.error("Keep the diagnostic JSON separate from original captures and strict results")
    data = compare(args.output, args.repeat, original)
    report.parent.mkdir(parents=True, exist_ok=True)
    g.write_json(report, data)
    describe(data)
    print(f"Report: {report}")
    return int(bool(data["strictFirst"]["mismatches"]))


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except (OSError, ValueError, SyntaxError) as exc:
        print(f"Gesture variant comparison failed: {exc}", file=sys.stderr)
        raise SystemExit(2)
