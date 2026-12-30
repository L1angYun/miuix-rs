# SPDX-License-Identifier: GPL-3.0-only
"""Measure warmed sequential frame latency, using the normal miuix-desktop wgpu path."""
import argparse
import csv
import hashlib
import json
import math
from pathlib import Path
from statistics import median
import subprocess
from tempfile import TemporaryDirectory


SCENES = {
    "idle": [],
    "scroll": ["--scroll"],
    "wide": ["--viewport=1280x800@1", "--scroll"],
    "glass": ["--route=Glass Component"],
    "texture": ["--route=Texture Blur"],
    "progressive": ["--route=Progressive Blur"],
    "foreground": ["--route=Foreground Blur"],
    "about": ["--page=6"],
    "icons": ["--page=1", "--scroll"],
    "text": ["--page=3", "--scroll"],
    "ordinary": ["--bar=original", "--scroll"],
    "docked": ["--bar=docked", "--scroll"],
}

# Opt-in traces. Keep the default set usable with binaries that predate --trace.
DEFAULT_SCENES = tuple(SCENES)
SCENES.update({
    "licenses-a11y": ["--page=7", "--trace=licenses-a11y"],
    "icon-clear": ["--page=1", "--trace=icon-clear"],
})
TRACE_ACTIONS = ("coast", "wheel_down", "wheel_up", "end", "home", "type", "aim", "press", "clear")
TRACE_CYCLES = {
    "licenses-a11y": [1] * 24 + [3] + [0] * 35 + [2] * 24 + [4] + [0] * 35,
    "icon-clear": [5, 1, 1, 2, 5, 5, 5, 6, 7, 8, 0, 0],
}

# Rust Duration::MAX.as_nanos() is wider than a u64. Preserve every bit when
# distinguishing a real, possibly long timer from the absence of a request.
NO_REPAINT_NS = (1 << 64) * 1_000_000_000 - 1
SCENE_FIELDS = ("scene_requests", "scene_resumes", "scene_prefix_jobs", "scene_reused_jobs")
FILTERS = ("shared", "screen", "fixed", "progressive")
FILTER_FIELDS = tuple(f"{path}_{unit}" for path in FILTERS for unit in ("draws", "pixels"))


def stats(values):
    """Return ms using the nearest-rank p95 and all measured samples."""
    samples = sorted(values)
    return {"median": median(samples) / 1e6,
            "p95": samples[math.ceil(.95 * len(samples)) - 1] / 1e6}


def repaint_groups(rows):
    """Group forced frames by egui's *next* request. UI time is per ctx.run."""
    groups = {"immediate": [], "delayed": [], "sleeping": []}
    for row in rows:
        delay = row["repaint_ns"]
        if not 0 <= delay <= NO_REPAINT_NS:
            raise ValueError(f"Invalid repaint delay in frame {row['frame']}")
        kind = "sleeping" if delay == NO_REPAINT_NS else "delayed" if delay else "immediate"
        groups[kind].append(row["ui_ns"])
    return {kind: {"frames": len(times), "ui_ms": stats(times) if times else None}
            for kind, times in groups.items()}


def blur_work(rows, compare):
    """Measure live attachment peaks and cumulative scissor work by renderer."""
    fields = {"blur_texture_pixels", *FILTER_FIELDS}
    replay = {"replay_" + k for k in fields}
    present = (fields | replay).intersection(rows[0])
    if not present:
        return None  # Older CSV, before the counters were added.
    if present != (fields | replay if compare else fields):
        raise ValueError("Incomplete or incompatible blur work columns")
    # Counters for reuse arrived after the per-filter columns. Keep both
    # older formats readable, but never compare a partial set of counters.
    scene = set(SCENE_FIELDS)
    replay_scene = {"replay_" + k for k in scene}
    found = (scene | replay_scene).intersection(rows[0])
    if found and found != (scene | replay_scene if compare else scene):
        raise ValueError("Incomplete or incompatible scene counters")
    sums = FILTER_FIELDS + (SCENE_FIELDS if found else ())
    result = {}
    renderers = (("full", 1), ("clipped", 0)) if compare else (("primary", 0),)
    for name, full in renderers:
        totals = dict.fromkeys(sums, 0)
        peak = 0
        for row in rows:
            prefix = "" if row["full_first"] == full else "replay_"
            live = row[prefix + "blur_texture_pixels"]
            peak = max(peak, live)
            if found and (row[prefix + "scene_reused_jobs"] > row[prefix + "scene_prefix_jobs"]
                          or row[prefix + "scene_resumes"] > row[prefix + "scene_requests"]):
                raise ValueError("Reused more work than requested")
            for key in sums:
                totals[key] += row[prefix + key]
        result[name] = {
            "peak_texture_pixels": peak,
            "end_texture_pixels": live,
            "filter_draws": sum(totals[f"{path}_draws"] for path in FILTERS),
            "filter_pixels": sum(totals[f"{path}_pixels"] for path in FILTERS),
            **totals,
        }
    return result


def summarize(file, frames, compare, scene=None):
    lines = file.read_text(encoding="utf-8").splitlines()
    if not lines or not lines[0].endswith(f"compare_blur={str(compare).lower()}"):
        raise ValueError(f"Missing or incompatible measurement header in {file}")
    reader = csv.DictReader(line for line in lines if not line.startswith("#"))
    rows = [{k: int(v) for k, v in r.items()} for r in reader]
    if len(rows) != frames or any(r["frame"] != i for i, r in enumerate(rows)):
        raise ValueError(f"Incomplete frame sequence in {file}")
    for row in rows:
        if min(row.values()) < 0 or row["total_ns"] != sum(
                row[k] for k in ("ui_ns", "submit_ns", "wait_ns")):
            raise ValueError(f"Invalid timing in {file} frame {row['frame']}")
        if (row["full_first"] not in (0, 1) or (row["replay_draw_ns"] > 0) != compare
                or (not compare and row["full_first"])):
            raise ValueError(f"Unexpected comparison mode in {file}")
    requests = repaint_groups(rows)
    report = {
        "environment": lines[0][2:],
        "ui_ms": stats(r["ui_ns"] for r in rows),
        "multi_pass_frames": sum(r["passes"] > 1 for r in rows),
        "immediate_repaints": requests["immediate"]["frames"],
        "by_repaint": requests,
        "uploads": sum(r["uploads"] for r in rows),
        "upload_pixels": sum(r["upload_pixels"] for r in rows),
        "peak_managed_bytes": max(r["managed_bytes"] for r in rows),
        "end_managed_bytes": rows[-1]["managed_bytes"],
        "allocator": [line[2:] for line in lines if "allocated_bytes=" in line],
    }
    if scene in TRACE_CYCLES:
        cycle = TRACE_CYCLES[scene]
        if (f"# trace={scene}" not in lines or frames % len(cycle)
                or [r.get("trace_action") for r in rows] != cycle * (frames // len(cycle))):
            raise ValueError(f"Missing or incomplete {scene} trace in {file}")
        # Group by the input on that frame. Follow-up animation is timed separately.
        report["by_input"] = {}
        for code in sorted(set(cycle)):
            group = [r for r in rows if r["trace_action"] == code]
            report["by_input"][TRACE_ACTIONS[code]] = {
                "frames": len(group),
                "ui_ms": stats(r["ui_ns"] for r in group),
                "multi_pass_frames": sum(r["passes"] > 1 for r in group),
                "upload_pixels": sum(r["upload_pixels"] for r in group),
            }
    work = blur_work(rows, compare)
    if work is not None:
        report["blur_work"] = work
    if compare:
        full, clipped = [], []
        for r in rows:
            primary = r["submit_ns"] + r["wait_ns"]
            replay = r["replay_draw_ns"]
            a, b = (primary, replay) if r["full_first"] else (replay, primary)
            full.append(a)
            clipped.append(b)
        if sum(r["full_first"] for r in rows) * 2 != len(rows):
            raise ValueError(f"Unbalanced comparison in {file}")
        # Warmup can start a measured cycle at either ABBA or BAAB. Equal
        # totals alone admit ABAB, which assigns every sixth scroll input
        # (and its first-draw uploads) to the same renderer.
        cycle = (1, 0, 0, 1) if rows[0]["full_first"] else (0, 1, 1, 0)
        if any(r["full_first"] != cycle[r["frame"] % 4] for r in rows):
            raise ValueError(f"Expected repeating ABBA or BAAB order in {file}")
        deltas = [a-b for a, b in zip(full, clipped)]
        # Keep the original per-frame distribution. Also average each
        # chronological quartet before taking percentiles so a constant
        # first-draw penalty cancels within each block. The CLI requires
        # complete cycles, but older CSVs may end halfway through one.
        blocks = (sum(deltas[i:i+4]) / 4 for i in range(0, len(deltas), 4))
        report.update(full_ms=stats(full), clipped_ms=stats(clipped),
                      paired_delta_ms=stats(deltas),
                      paired_block_mean_delta_ms=stats(blocks) if len(deltas) % 4 == 0 else None,
                      paired_delta_by_first_ms={
                          name: stats(d for d, r in zip(deltas, rows) if r["full_first"] == first)
                          for name, first in (("full", 1), ("clipped", 0))
                      })
    else:
        report.update(frame_ms=stats(r["total_ns"] for r in rows),
                      submit_ms=stats(r["submit_ns"] for r in rows),
                      wait_ms=stats(r["wait_ns"] for r in rows))
    return report


def add_scenes(parser):
    cycles = ", ".join(f"{name} ({len(seq)} frames)" for name, seq in TRACE_CYCLES.items())
    parser.add_argument("--scenes", choices=SCENES, nargs="+", default=list(DEFAULT_SCENES),
                        help="Opt-in traces require complete cycles and --trace support "
                             f"in each executable. Cycle lengths are {cycles}.")


def check_frames(parser, args):
    if not 1 <= args.frames <= 3600:
        parser.error("--frames must be in 1..3600")
    for scene in args.scenes:
        cycle = TRACE_CYCLES.get(scene)
        if cycle and args.frames % len(cycle):
            parser.error(f"{scene} requires --frames to be a multiple of {len(cycle)}")


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("executable", type=Path)
    parser.add_argument("--output", type=Path, default=Path("target/benchmark"))
    parser.add_argument("--frames", type=int, default=120)
    add_scenes(parser)
    parser.add_argument("--compare-blur", action="store_true",
                        help="render each draw list twice, alternating the full and clipped work regions")
    args = parser.parse_args(argv)
    check_frames(parser, args)
    if args.compare_blur and args.frames % 4:
        parser.error("--compare-blur requires a multiple of 4 for balanced ordering")
    binary = args.executable.resolve(strict=True)
    checksum = hashlib.sha256(binary.read_bytes()).hexdigest()
    args.output.mkdir(exist_ok=True, parents=True)
    data = {"sha256": checksum, "frames": args.frames, "compare_blur": args.compare_blur, "scenes": {}}
    if args.compare_blur:
        print("Scene          Full (ms)   Clipped (ms)   Paired gain (ms)  4-frame gain (ms)    full / clipped p95"
              "    full / clipped filter pixels")
    else:
        print("Scene          Frame (ms)    p95 (ms)   UI (ms)   now/delayed/asleep    uploads"
              "    filter pixels")
    with TemporaryDirectory(dir=args.output) as tmp:
        for name in dict.fromkeys(args.scenes):
            file = Path(tmp) / f"{name}.csv"
            command = [binary, "--benchmark", file, f"--frames={args.frames}", *SCENES[name]]
            if args.compare_blur:
                command.append("--compare-blur")
            result = subprocess.run(command, timeout=600, capture_output=True,
                                    creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
            if result.returncode:
                raise RuntimeError(f"{name} exited with {result.returncode}. "
                                   + result.stderr.decode("utf-8", errors="replace")[-512:])
            m = summarize(file, args.frames, args.compare_blur, scene=name)
            data["scenes"][name] = m
            work = m.get("blur_work")
            if args.compare_blur:
                a, b = m["full_ms"], m["clipped_ms"]
                pixels = " / ".join(str(w["filter_pixels"]) for w in work.values()) if work else "-"
                print(f"{name:13} {a['median']:10.3f} {b['median']:13.3f} "
                      f"{m['paired_delta_ms']['median']:17.3f} "
                      f"{m['paired_block_mean_delta_ms']['median']:17.4f} "
                      f"{a['p95']:11.3f} / {b['p95']:.3f}"
                      f"    {pixels}", flush=True)
            else:
                total = m["frame_ms"]
                counts = "/".join(str(g["frames"]) for g in m["by_repaint"].values())
                pixels = work["primary"]["filter_pixels"] if work else "-"
                print(f"{name:13} {total['median']:11.3f} {total['p95']:11.3f} {m['ui_ms']['median']:9.3f}"
                      f" {counts:>20} {m['uploads']:10d}    {pixels}", flush=True)
        if hashlib.sha256(binary.read_bytes()).hexdigest() != checksum:
            raise ValueError("The executable changed during sampling")
        for name in data["scenes"]:
            file = Path(tmp) / f"{name}.csv"
            data["scenes"][name]["sha256"] = hashlib.sha256(file.read_bytes()).hexdigest()
            file.replace(args.output / file.name)
        summary = Path(tmp) / "metrics.json"
        summary.write_text(json.dumps(data, indent=2) + "\n", encoding="utf-8")
        summary.replace(args.output / summary.name)


if __name__ == "__main__":
    main()
