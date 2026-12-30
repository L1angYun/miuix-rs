# SPDX-License-Identifier: GPL-3.0-only
"""Sweep the Home redrag handoff at the half-pixel boundary, including reversed order.

From tools/compose-reference with a prepared JDK 21 scene and a verified touch-paths recording:
  python touch_rebound.py --paths-from PATHS --rust EXE --output EXPERIMENT
  python touch_rebound.py --recorded EXPERIMENT/reference --rust EXE --output REPLAY

Omit --rust in the first command to record only. Each output directory must be new.
Read rust/metrics.json under the output. Displacements use each renderer's idle
frame as zero. A visible rebound is a negative displacement after release.
Full-trajectory scores also count differences before the rebound, including
those that change when Compose runs the cases in reverse.
"""
import argparse
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
from tempfile import TemporaryDirectory

import capture
import touch_fling as f
from gestures import SIZE, write_json

DRIVER = Path(__file__).with_name("TouchPaths.java").resolve()
REDRAG = f.PATHS["redrag"]
SECOND = max(i for i, (_, kind, _) in enumerate(REDRAG) if kind == "Press")
RELEASE = REDRAG[-1][0]
LAST_MOVE = max(i for i, kind, _ in REDRAG if kind == "Move")
TAIL = 30
COUNT = RELEASE + TAIL - 3 + 1
# The second DOWN varies independently of the subsequent absolute MOVE positions.
# Reverse the original sweep with the same keys. Keep both observations in every total.
SWEEPS = {
    "forward": (range(34), 12),
    "reverse": (range(33, -1, -1), 12),
    "smaller": (range(1, 31), 11),
    "larger": (range(1, 31), 13),
    "wide": (range(34, 46), 12),
}


def plan(group):
    distances, stride = SWEEPS[group]
    down = REDRAG[SECOND][0]
    tail = [(frame, kind, -stride * i) for i, (frame, kind, _) in enumerate(REDRAG[SECOND+1:-1], 1)]
    return {f"probe{dy}": [*REDRAG[:SECOND], (down, "Press", dy), *tail, (RELEASE, "Release", tail[-1][2])]
            for dy in distances}


def index(events, theme, mode):
    return [f"{key}\t{theme}\t{mode}\t{LAST_MOVE-4}\t{RELEASE-LAST_MOVE-1}\t{TAIL}\t{path[-1][2]}"
            for key, path in events.items()]


def group_files(folder, group, theme, mode, prefix=None):
    paths = plan(group)
    cases, timer = folder/"cases.tsv", folder/"timer.txt"
    if cases.read_text("utf-8-sig").splitlines() != index(paths, theme, mode):
        raise ValueError(f"Wrong case order or parameters in {cases}")
    check = re.fullmatch(r"press=100 timeout=(\d+) fired=(\d+) withTimeoutAt=500", timer.read_text().strip())
    if not check or int(check[1]) <= 0 or int(check[2])-int(check[1]) not in (100, 101):
        raise ValueError(f"Invalid virtual clock in {timer}")
    files = [cases, timer]
    scene = f"{theme}-{mode}-scroll"
    for name, events in paths.items():
        source = folder/name/"compose"
        files.extend(f.validate_case(source, scene, LAST_MOVE-4, RELEASE-LAST_MOVE-1,
                                     TAIL, events[-1][2], events))
        if prefix is not None and (f.prefix_events(source),
                f.read_displacement(source/"timeline.tsv", scene, COUNT)[:len(prefix[1])]) != prefix:
            raise ValueError(f"Changed redrag prefix before second contact in {source}")
    return files


def hashes(root, theme, mode, prefix=None):
    return {path.relative_to(root).as_posix(): capture.digest(path)
            for group in SWEEPS for path in group_files(root/group, group, theme, mode, prefix)}


def metadata():
    return dict(engine="compose", action="touch-rebound", revision=capture.REVISION,
                harness=capture.FINGERPRINT.hexdigest(), driver=capture.digest(DRIVER),
                size=list(SIZE[:2]), density=SIZE[2], fps=60)


def record(source, dest):
    seed = capture.digest(source/"manifest.json")
    _, theme, mode, tail, extended = f.reference(source)
    if not extended:
        raise ValueError("--paths-from requires a verified touch-paths recording")
    info = metadata()
    old = source/"redrag/compose"
    positions = f.read_displacement(old/"timeline.tsv", f"{theme}-{mode}-scroll", RELEASE+tail-2)
    prefix = f.prefix_events(old), positions[:REDRAG[SECOND][0]-3]
    capture.check_prepared(capture.BUILD)
    app = capture.BUILD/"example/shared"
    command = (app/"gestures.args").read_text("utf-8-sig").splitlines()
    if command[-1:] != ["GestureProbeKt"]:
        raise ValueError("Expected prepared GestureProbeKt runtime")
    java = Path(os.environ["JAVA_HOME"])/"bin/java.exe" if "JAVA_HOME" in os.environ else "java"
    dest.mkdir()
    with TemporaryDirectory(dir=dest.parent) as tmp:
        runtime, script = Path(tmp)/"runtime.args", Path(tmp)/"events.tsv"
        runtime.write_text("\n".join(command[:-1])+"\n", encoding="utf-8")
        for group in SWEEPS:
            folder = dest/group
            folder.mkdir()
            events = plan(group)
            (folder/"cases.tsv").write_text("\n".join(index(events, theme, mode))+"\n", encoding="utf-8")
            script.write_text("".join(f"{key}\t{i}\t{kind}\t{dy}\n" for key, rows in events.items()
                                      for i, kind, dy in rows), encoding="utf-8")
            # Keep each full Compose sweep in one JVM to preserve the case-order experiment.
            capture.run(java, "@"+str(runtime), "--source", "21", DRIVER, folder, script, cwd=app)
    files = hashes(dest, theme, mode, prefix)
    f.reference(source)
    if seed != capture.digest(source/"manifest.json") or metadata() != info:
        raise ValueError("Seed or driver changed during capture")
    write_json(dest/"manifest.json", dict(info, seed=seed, theme=theme, mode=mode, sha256=files))


def reference(source):
    info = json.loads((source/"manifest.json").read_text("utf-8"))
    theme, mode = info.get("theme"), info.get("mode")
    if (any(info.get(k) != v for k, v in metadata().items())
            or theme not in ("light", "dark") or mode not in ("glass", "original", "docked")
            or not isinstance(info.get("seed"), str) or not re.fullmatch("[0-9a-f]{64}", info["seed"])
            or hashes(source, theme, mode) != info.get("sha256")):
        raise ValueError("Wrong rebound reference, driver, seed, clock or samples")
    return f"{theme}-{mode}-scroll"


def batches(rows):
    # Rust accepts at most 32 cases. Balance the last batch (34 -> 17 + 17).
    parts = (len(rows)+31)//32
    width = (len(rows)+parts-1)//parts
    for start in range(0, len(rows), width):
        yield rows[start:start+width]


def replay_group(source, dest, rust, group):
    rows = (source/"cases.tsv").read_text("utf-8-sig").splitlines()
    if [line.split("\t")[0] for line in rows] != list(plan(group)):
        raise ValueError(f"Case order changed in {source}")
    dest.mkdir()
    for batch in batches(rows):
        with TemporaryDirectory(dir=dest) as tmp:
            packet, output = Path(tmp)/"input", Path(tmp)/"rust"
            packet.mkdir()
            (packet/"cases.tsv").write_text("\n".join(batch)+"\n", encoding="utf-8")
            names = [line.split("\t")[0] for line in batch]
            for name in names:
                trace = Path(name)/"compose/trace.tsv"
                (packet/trace).parent.mkdir(parents=True)
                shutil.copyfile(source/trace, packet/trace)
            capture.run(rust, "--replay-touch", packet, output)
            for name in names:
                (output/name).rename(dest/name)


def tracks(source, replay, group, scene):
    return {key: dict(compose=f.read_displacement(source/key/"compose/timeline.tsv", scene, COUNT),
                      rust=f.read_displacement(replay/key/"timeline.tsv", scene, COUNT))
            for key in plan(group)}


def summary(cases):
    pairs = [(c["compose"], c["rust"]) for c in cases]
    samples = [(frame, x, y) for a, b in pairs for frame, (x, y) in enumerate(zip(a, b, strict=True), 3)]
    wrong = [(i, x, y) for i, x, y in samples if x != y]
    # Negative displacement is visible travel below idle. Compare its entire signed waveform,
    # including timing and zeroes. Also count cases without a visible overshoot.
    def waveform(values):
        return [min(y, 0) for y in values[RELEASE-3:]]

    rebound = [(waveform(a), waveform(b)) for a, b in pairs]
    visible = [(a, b) for a, b in rebound if any(a) or any(b)]
    return dict(cases=len(pairs), exactCases=sum(a == b for a, b in pairs),
                frames=len(samples), matches=len(samples)-len(wrong),
                firstMismatch=min((i for i, _, _ in wrong), default=None),
                maxAbsErrorPx=max(abs(x-y) for _, x, y in samples),
                releaseMatches=sum(x == y for i, x, y in samples if i == RELEASE),
                endMatches=sum(a[-1] == b[-1] for a, b in pairs),
                composeRebounds=sum(any(a) for a, _ in rebound), rustRebounds=sum(any(b) for _, b in rebound),
                visibleCases=len(visible), exactVisibleRebounds=sum(a == b for a, b in visible),
                reboundFrames=sum(i >= RELEASE and min(x, y) < 0 for i, x, y in samples),
                reboundMismatches=sum(i >= RELEASE and min(x, y) < 0 for i, x, y in wrong))


def report(groups):
    paired = [(a, groups["reverse"][key]) for key, a in groups["forward"].items()]
    stable = [(x, y, z) for a, b in paired
              for x, other, y, z in zip(a["compose"], b["compose"], a["rust"], b["rust"], strict=True)
              if x == other]
    order = dict(pairs=len(paired), composeChanged=sum(a["compose"] != b["compose"] for a, b in paired),
                 rustChanged=sum(a["rust"] != b["rust"] for a, b in paired),
                 stableComposeFrames=len(stable), variableComposeFrames=len(paired)*COUNT-len(stable),
                 stableMismatchEitherOrder=sum(x != y or x != z for x, y, z in stable))
    return dict(total=summary(c for cases in groups.values() for c in cases.values()),
                sweeps={key: summary(cases.values()) for key, cases in groups.items()}, order=order)


def replay(source, rust, dest):
    seed, binary = capture.digest(source/"manifest.json"), capture.digest(rust)
    scene = reference(source)
    dest.mkdir()
    groups = {}
    for group in SWEEPS:
        replay_group(source/group, dest/group, rust, group)
        groups[group] = tracks(source/group, dest/group, group, scene)
    if (scene != reference(source) or capture.digest(source/"manifest.json") != seed
            or capture.digest(rust) != binary):
        raise ValueError("Executable or inputs changed during replay")
    scores = report(groups)
    write_json(dest/"metrics.json", dict(engine="rust", revision=capture.REVISION, scene=scene, fps=60,
               reference=seed, binary=binary, **scores, tracks=groups))
    print(json.dumps(scores, indent=2))


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    seed = parser.add_mutually_exclusive_group(required=True)
    seed.add_argument("--paths-from", type=Path)
    seed.add_argument("--recorded", type=Path)
    parser.add_argument("--rust", type=Path)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args(argv)
    dest = args.output.resolve()
    if dest.exists() or (args.recorded and not args.rust):
        parser.error("Choose a fresh output. --recorded requires --rust.")
    dest.parent.mkdir(parents=True, exist_ok=True)
    with TemporaryDirectory(dir=dest.parent) as tmp:
        fresh = Path(tmp)/"experiment"
        fresh.mkdir()
        if args.paths_from:
            source = fresh/"reference"
            record(args.paths_from.resolve(), source)
        else:
            source = args.recorded.resolve()
        if args.rust:
            replay(source, args.rust.resolve(), fresh/"rust")
        fresh.rename(dest)
    print(f"Saved {dest}")


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, subprocess.CalledProcessError) as exc:
        raise SystemExit(f"Touch rebound experiment failed: {exc}") from exc
