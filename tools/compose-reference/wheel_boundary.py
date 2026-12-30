# SPDX-License-Identifier: GPL-3.0-only
"""Compare untouched Kotlin wheel runs and terminal layout experiments in both scene orders.

python wheel_boundary.py --recorded PATH/compose --output NEW_DIR [--jdk JDK21]
python wheel_boundary.py --recorded PATH/compose --analyze NEW_DIR

Use the pinned gestures.py recording and its prepared gestures.args. Analysis never
launches Java. See WHEEL_BOUNDARY.md for the meaning of the separate observations.
"""
import argparse
import csv
import json
import os
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory

import capture as c
import gestures as g
from gesture_variants import inputs, scroll_scenes, validate_png

DRIVER = Path(__file__).resolve().with_name("WheelBoundary.java")
NAMES = [name.removesuffix("-scroll") for name in scroll_scenes()]
ORDERS = {"forward": NAMES, "reverse": NAMES[::-1]}
STOPS = (5, 6, 70, 71)
PHASES = ("rendered", "reread", "notify", "measure")
FIRST, LAST = g.STAGES["scroll"]["idle"], g.STAGES["scroll"]["restored"]
VIEW = "focus focusedNodes density font pending titleY bodyY searchY axis barHeight".split()
MODEL = "heightOffset limit contentOffset firstIndex firstOffset beforePadding".split()


def require(ok, where):
    if not ok:
        raise ValueError(f"Unexpected wheel recording or schedule in {where}")


def seed(folder):
    ref = g.load_manifest(folder, "compose")
    require(g.TIMELINE in ref["sha256"], folder)
    rows = g.timeline(folder, "compose", g.reference_frames(folder))
    return {name: [rows[name+"-scroll", i][2] for i in range(FIRST, LAST+1)] for name in NAMES}


def timeline(path, names, stop):
    lines = iter(path.read_text("utf-8-sig").splitlines())
    require(next(lines, "") == "scene\tframe\tpage\tposition\tbodyTopPx", path)
    tracks = {}
    for name in names:
        track = tracks[name] = {}
        for i in range(FIRST, stop+1):
            key, frame, page, x, y = next(lines, "").split("\t")
            top = g.number(y)
            require((key, frame, page, g.number(x)) == (name+"-scroll", str(i), "Home", 0)
                    and top.is_integer() and 0 <= top < g.SIZE[1], path)
            track[i] = int(top)
    require(next(lines, None) is None, path)
    return tracks


def check_trace(folder, origin, name, track, stop):
    scene = name+"-scroll"
    file = scene+".tsv"
    path = folder/(file if stop == LAST else "trace.tsv")
    expected = [s for s in inputs(origin/file)
                if s.startswith("target\t") or int(s.split("\t", 2)[1]) <= stop]
    require(inputs(path) == expected, path)
    stages = {stage: frame for stage, frame in g.STAGES["scroll"].items() if frame <= stop}
    require(g.body_samples(path) == {i: track[i] for i in stages.values()}, path)
    if stop == LAST:
        g.trace(path, "scroll")
    for stage in stages:
        validate_png(folder/f"{scene}-{stage}.png")


def raw(folder, origin, names):
    rows = timeline(folder/g.TIMELINE, names, LAST)
    for name, track in rows.items():
        check_trace(folder, origin, name, track, LAST)
    return {name: [track[FIRST]-y for y in track.values()] for name, track in rows.items()}


def observations(path, stop, columns):
    schedule = []
    for i in range(FIRST, stop+1):
        if 6 < i < 64:
            continue
        if columns == MODEL and i in (4, 65):
            schedule.extend([(i, "beforeScroll"), (i, "afterScroll")])
        schedule.extend((i, phase) for phase in (PHASES if i == stop else ("rendered",)))
    lines = csv.reader(path.read_text("utf-8-sig").splitlines(), delimiter="\t")
    require(next(lines, None) == ["frame", "phase", "ms", *columns], path)
    result = {}
    for row, (i, phase) in zip(lines, schedule, strict=True):
        require(row[:3] == [str(i), phase, str(g.nanos(i)//1_000_000)], path)
        sample = result[i, phase] = {}
        for key, value in zip(columns, row[3:], strict=True):
            if key in ("focus", "pending"):
                require(value in ("false", "true"), path)
                sample[key] = value == "true"
            elif key in ("firstIndex", "firstOffset", "beforePadding", "barHeight", "focusedNodes"):
                sample[key] = int(value)
            else:
                sample[key] = g.number(value)
    return result


def terminal(folder, origin, name, stop):
    track = timeline(folder/g.TIMELINE, [name], stop)[name]
    check_trace(folder, origin, name, track, stop)
    view = observations(folder/"boundary.tsv", stop, VIEW)
    model = observations(folder/"model.tsv", stop, MODEL)
    require(all(row["bodyY"] == track[i] for (i, phase), row in view.items() if phase == "rendered"), folder)
    events = {}
    for i in (4, 65):
        if i <= stop:
            before, after, drawn = [model[i, k] for k in ("beforeScroll", "afterScroll", "rendered")]
            events[str(i)] = dict(changedDuringSend=before != after, changedAfterSend=after != drawn)
    initial = model[FIRST, "rendered"]
    samples = {}
    for phase in PHASES:
        v, m = view[stop, phase], model[stop, phase]
        dy = track[FIRST]-v["bodyY"]
        padding = initial["beforePadding"]-m["beforePadding"]
        scroll = (m["firstOffset"]-initial["firstOffset"]
                  if initial["firstIndex"] == m["firstIndex"] else None)
        samples[phase] = dict(bodyPx=dy, paddingPx=padding, scrollPx=scroll, beforePadding=m["beforePadding"],
                              residualPx=None if scroll is None else dy-padding-scroll,
                              heightOffset=m["heightOffset"], barHeight=v["barHeight"], firstIndex=m["firstIndex"],
                              pending=v["pending"], focus=v["focus"], density=v["density"])
    return dict(events=events, previousBarHeight=view[stop-1, "rendered"]["barHeight"], samples=samples)


def changes(a, b):
    return {name: [i for i, (x, y) in enumerate(zip(a[name], b[name], strict=True), FIRST) if x != y]
            for name in NAMES}


def summarize(records):
    phases = [r["samples"] for r in records]
    counts = {f"{b}BodyChanges": sum(p[b]["bodyPx"] != p[a]["bodyPx"] for p in phases)
              for a, b in zip(PHASES, PHASES[1:])}
    events = [event for r in records for event in r["events"].values()]
    catchups = sum(row["previousBarHeight"] == p["notify"]["beforePadding"]
                   and p["measure"]["beforePadding"] == p["measure"]["barHeight"]
                   and p["measure"]["barHeight"] == p["notify"]["barHeight"]
                   and p["notify"]["bodyPx"] != p["measure"]["bodyPx"]
                   and p["measure"]["bodyPx"]-p["notify"]["bodyPx"]
                   == p["measure"]["paddingPx"]-p["notify"]["paddingPx"]
                   for row, p in zip(records, phases, strict=True))
    return dict(trials=len(records), **counts, wheelEvents=len(events),
                changedDuringSend=sum(e["changedDuringSend"] for e in events),
                previousToCurrentHeight=catchups,
                measuredPaddingChanges=sum(p["notify"]["paddingPx"] != p["measure"]["paddingPx"] for p in phases),
                measuredHeaderChanges=sum(p["notify"]["heightOffset"] != p["measure"]["heightOffset"] for p in phases),
                measuredScrollChanges=sum(p["notify"]["firstIndex"] != p["measure"]["firstIndex"]
                                          or p["notify"]["scrollPx"] != p["measure"]["scrollPx"] for p in phases),
                unresolvedSamples=sum(s["residualPx"] != 0 for p in phases for s in p.values()))


def analyze(folder, origin, stops):
    recorded = seed(origin)
    controls, probes = {}, {}
    timer = (origin/"timer.txt").read_bytes()
    for order, names in ORDERS.items():
        def checked(key):
            trial = folder/f"{key}-{order}"
            require((trial/"order.txt").read_text("utf-8").splitlines() == names
                    and (trial/"timer.txt").read_bytes() == timer, trial)
            return trial

        controls[order] = raw(checked("raw"), origin, names)
        probes[order] = {}
        for stop in stops:
            trial = checked(f"stop-{stop}")
            probes[order][str(stop)] = {name: terminal(trial/name, origin, name, stop) for name in names}
    vs_source = {order: changes(tracks, recorded) for order, tracks in controls.items()}
    vs_order = changes(controls["forward"], controls["reverse"])
    records = [row for experiments in probes.values() for trial in experiments.values() for row in trial.values()]
    stats = summarize(records)
    stats["instrumentedVsRaw"] = sum(row["samples"]["rendered"]["bodyPx"] != controls[o][n][int(s)-FIRST]
                                     for o, trials in probes.items() for s, names in trials.items()
                                     for n, row in names.items())
    by_order = {o: summarize([row for trial in trials.values() for row in trial.values()])
                for o, trials in probes.items()}
    return dict(firstFrame=FIRST, recorded=recorded, raw=controls, rawVsRecorded=vs_source,
                rawOrderDifferences=vs_order, terminalExperiments=probes,
                terminalByOrder=by_order, terminalSummary=stats)


def identity(origin):
    return dict(action="wheel-boundary", revision=c.REVISION, harness=c.FINGERPRINT.hexdigest(),
                driver=c.digest(DRIVER), recorded=c.digest(origin/"manifest.json"),
                size=list(g.SIZE[:2]), density=g.SIZE[2], fps=60)


def artifacts(folder):
    return {p.relative_to(folder).as_posix(): c.digest(p) for p in sorted(folder.glob("*-*/**/*")) if p.is_file()}


def launch(root, tmp, stops, jdk):
    c.check_prepared(c.BUILD)
    app = c.BUILD/"example/shared"
    args = app/"gestures.args"
    jar = app/"build/libs/shared-desktop.jar"
    runtime_id = dict(args=c.digest(args), shared=c.digest(jar))
    flags = args.read_text("utf-8-sig").splitlines()
    require(len(flags) >= 4 and flags[-3] == "-cp" and flags[-1] == "GestureProbeKt"
            and "-Djava.awt.headless=true" in flags and "-Dkotlinx.coroutines.main.delay=true" in flags, args)
    classes = tmp/"classes"
    classes.mkdir()
    cp = flags[-2].strip('"')
    require(str(jar.as_posix()) in cp.split(os.pathsep), args)
    java, javac = [(jdk/"bin"/(name+".exe") if jdk else name) for name in ("java", "javac")]
    c.run(javac, "--release", "21", "-proc:none", "-encoding", "UTF-8", "-cp", cp, "-d", classes, DRIVER, cwd=app)
    runtime = tmp/"runtime.args"
    runtime.write_text("\n".join([*flags[:-2], f'"{classes.as_posix()}{os.pathsep}{cp}"', "WheelBoundary"])+"\n",
                       encoding="utf-8")
    env = os.environ.copy()
    env.pop("MIUIX_SCROLL_IMAGES", None)
    for key in ("raw", *stops):
        for order in ORDERS:
            output = root/(f"raw-{order}" if key == "raw" else f"stop-{key}-{order}")
            c.run(java, "@"+str(runtime), output, key, order, cwd=app, env=env)
    require(runtime_id == dict(args=c.digest(args), shared=c.digest(jar)), app)
    return runtime_id


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--recorded", type=Path, required=True, help="verified gestures.py compose directory")
    op = parser.add_mutually_exclusive_group(required=True)
    op.add_argument("--output", type=Path, help="new directory for both scene orders")
    op.add_argument("--analyze", type=Path, help="verify an existing experiment offline")
    parser.add_argument("--frames", nargs="+", type=int, choices=STOPS, help="terminal frames (default all four)")
    parser.add_argument("--jdk", type=Path, help="JDK 21 home, defaults to JAVA_HOME or PATH")
    args = parser.parse_args(argv)
    origin = args.recorded.resolve()
    info = identity(origin)
    if args.analyze:
        if args.frames or args.jdk:
            parser.error("--analyze uses the saved schedule and does not launch Java")
        root = args.analyze.resolve()
        saved = json.loads((root/"manifest.json").read_text("utf-8"))
        require(isinstance(saved, dict), root)
        stops = saved.get("frames")
        require(all(saved.get(k) == v for k, v in info.items()) and isinstance(stops, list) and stops
                and all(type(i) is int and i in STOPS for i in stops) and len(stops) == len(set(stops))
                and saved.get("sha256") == artifacts(root), root)
        report = analyze(root, origin, stops)
        require(json.loads((root/"report.json").read_text("utf-8")) == report, root/"report.json")
    else:
        root = args.output.resolve()
        if root.exists() or root.is_relative_to(origin):
            parser.error("Use a new output directory outside the source capture")
        seed(origin)
        stops = list(dict.fromkeys(args.frames or STOPS))
        jdk = args.jdk or os.environ.get("JAVA_HOME")
        root.parent.mkdir(parents=True, exist_ok=True)
        with TemporaryDirectory(dir=root.parent) as tmp:
            fresh = Path(tmp)/"experiment"
            fresh.mkdir()
            runtime = launch(fresh, Path(tmp), stops, Path(jdk).resolve() if jdk else None)
            report = analyze(fresh, origin, stops)
            require(identity(origin) == info, origin)
            g.write_json(fresh/"report.json", report)
            g.write_json(fresh/"manifest.json", dict(info, frames=stops, runtime=runtime, sha256=artifacts(fresh)))
            fresh.rename(root)
    keys = ("rawVsRecorded", "rawOrderDifferences", "terminalByOrder", "terminalSummary")
    print(json.dumps({k: report[k] for k in keys}, indent=2))
    print(root/"report.json")


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, subprocess.CalledProcessError) as exc:
        raise SystemExit(f"Wheel layout diagnostic failed: {exc}") from exc
