# SPDX-License-Identifier: GPL-3.0-only
"""Report each recorded touch run against one Rust replay, keeping the first verdict.

Each run has its own timeline and grouped trajectory
in the touch_gallery format. No best-fit reference, image scoring or new replay.
"""
import argparse
import json
from pathlib import Path
import re
import sys

import gestures as g
import touch_fling as f
from touch_gallery import require, samples


def groups(tracks):
    by_value = {}
    for i, track in enumerate(tracks, 1):
        by_value.setdefault(track, []).append(i)
    return list(by_value.values())


def profile(tracks, rust):
    variable, stable_wrong, unseen = [], [], []
    for frame, (actual, *values) in enumerate(zip(rust, *tracks, strict=True), 3):
        if len(set(values)) > 1:
            variable.append(dict(frame=frame, compose=values, rust=actual))
        elif actual != values[0]:
            stable_wrong.append(frame)
        if actual not in values:
            unseen.append(frame)
    return dict(frames=len(rust), stableFrames=len(rust)-len(variable), variableFrames=len(variable),
                stableMismatches=stable_wrong, unseenFrames=unseen, details=variable,
                matchingRuns=[i for i, t in enumerate(tracks, 1) if t == rust],
                trajectoryGroups=groups(tracks))


def inputs(folder, key):
    trace = folder / key / "compose/trace.tsv"
    return [s for s in trace.read_text("utf-8-sig").splitlines() if s.startswith(("event\t", "capture\t"))]


def compare(original, replay, repeats):
    sources = [original, *repeats]
    require(len(sources) > 1 and len(set(p.resolve() for p in sources)) == len(sources),
            "Give the original and distinct repeat directories")
    manifest, theme, mode, tail, extended = f.reference(original)
    cases = tuple(f.path_cases()) if extended else f.CASES
    scene = f"{theme}-{mode}-scroll"
    digest = f.capture.digest(original / "manifest.json")
    info = json.loads((replay / "metrics.json").read_text("utf-8"))
    require(info["engine"] == "rust" and info["reference"] == digest and info["scene"] == scene
            and info["revision"] == manifest["revision"] and info["fps"] == manifest["fps"]
            and re.fullmatch("[0-9a-f]{64}", info["binary"])
            and set(info["cases"]) == {c[0] for c in cases}, "Unrelated or incomplete replay")
    refs, actual, runs = {}, {}, []
    for index, src in enumerate(sources, 1):
        if index > 1:
            other, *spec = f.reference(src)
            require(spec == [theme, mode, tail, extended] and other.get("seed") == manifest.get("seed"),
                    f"Different scene, tail, action or seed: {src}")
        scenes = []
        for key, steps, pause, _ in cases:
            name = f"{scene}-{key}"
            count = steps + pause + tail + 3
            folder = src / key / "compose"
            track = f.read_displacement(folder / "timeline.tsv", scene, count)
            if index == 1:
                rust = f.read_displacement(replay / key / "timeline.tsv", scene, count)
                same = info["cases"][key]
                errors = [abs(a-b) for a, b in zip(track, rust, strict=True)]
                require(track == same["compose"] and rust == same["rust"] and same["frames"] == count
                        and same["matches"] == errors.count(0) and same["maxAbsErrorPx"] == max(errors)
                        and same["releaseFrame"] == 5 + steps + pause, f"Changed tracks: {key}")
                refs[key] = []
                actual[key] = tuple(rust)
            else:
                require(inputs(src, key) == inputs(original, key), f"Different input: {src}/{key}")
            refs[key].append(tuple(track))
            rows = list(g.timeline_rows(samples(folder, name, track),
                                        samples(replay / key, name, actual[key])))
            scenes.append(dict(scene=name, mode=theme, key=key, rows=rows))
        timeline = g.timeline_summary([row for item in scenes for row in item["rows"]])
        overall = dict(timeline)
        overall["mismatchFrames"] = len(overall.pop("mismatches"))
        runs.append(dict(id=index, folder=src.name, reference=f.capture.digest(src / "manifest.json"),
                         timeline=timeline, trajectory=dict(overall=overall, failures={}, scenes=scenes)))
    first = runs[0]["timeline"]
    require((first["verticalFrames"], first["verticalMatches"], first["maxAbsDeltaVerticalPixels"])
            == (info["frames"], info["matches"], info["maxAbsErrorPx"]), "Stale replay scores")
    results = {key: profile(tracks, actual[key]) for key, tracks in refs.items()}
    full = [tuple(v[i] for v in refs.values()) for i in range(len(runs))]
    observed = dict(frames=first["frames"], scenes=results, trajectoryGroups=groups(full),
                    matchingRuns=[run["id"] for run in runs if not run["timeline"]["mismatches"]])
    for key in ("stableFrames", "variableFrames"):
        observed[key] = sum(v[key] for v in results.values())
    for key in ("stableMismatches", "unseenFrames"):
        observed[key] = sum(len(v[key]) for v in results.values())
    return dict(upstream=info["revision"], rust=info["binary"], scene=scene, fps=info["fps"],
                action=manifest["action"], reference=digest, strictFirst=first, observed=observed, runs=runs)


def main(argv=None):
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--reference", required=True, type=Path)
    p.add_argument("--replay", required=True, type=Path)
    p.add_argument("--repeat", required=True, type=Path, nargs="+")
    p.add_argument("--json", type=Path, help="new separate report file")
    args = p.parse_args(argv)
    if args.json:
        dest = args.json.resolve()
        require(dest.suffix.lower() == ".json" and not dest.exists()
                and not any(dest.is_relative_to(s.resolve()) for s in
                            [args.reference, args.replay, *args.repeat]), "Use a new JSON outside the inputs")
    data = compare(args.reference, args.replay, args.repeat)
    if args.json:
        dest.parent.mkdir(parents=True, exist_ok=True)
        with dest.open("x", encoding="utf-8") as out:
            json.dump(data, out, ensure_ascii=False, allow_nan=False, separators=(",", ":"))
    for run in data["runs"]:
        s = run["timeline"]
        print(f'{run["id"]} {run["folder"]}: {s["verticalMatches"]}/{s["frames"]}, '
              f'peak {s["maxAbsDeltaVerticalPixels"]} px')
    o = data["observed"]
    print(f'Stable {o["stableFrames"]} ({o["stableMismatches"]} wrong), variable {o["variableFrames"]}, '
          f'unseen {o["unseenFrames"]}, whole-run groups {o["trajectoryGroups"]}, matches {o["matchingRuns"]}')
    for key, result in o["scenes"].items():
        if result["variableFrames"]:
            print(key, result["trajectoryGroups"], "frames", [d["frame"] for d in result["details"]])
    return int(bool(data["strictFirst"]["mismatches"]))


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except (KeyError, TypeError, OSError, ValueError) as exc:
        print(f"Invalid touch variants: {exc}", file=sys.stderr)
        sys.exit(2)
