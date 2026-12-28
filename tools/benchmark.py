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
    "docked": ["--bar=docked", "--scroll"],
}


def stats(values):
    """Return ms using the nearest-rank p95 and all measured samples."""
    samples = sorted(values)
    return {"median": median(samples) / 1e6,
            "p95": samples[math.ceil(.95 * len(samples)) - 1] / 1e6}


def summarize(file, frames, compare):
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
    report = {
        "environment": lines[0][2:],
        "ui_ms": stats(r["ui_ns"] for r in rows),
        "multi_pass_frames": sum(r["passes"] > 1 for r in rows),
        "immediate_repaints": sum(r["repaint_ns"] == 0 for r in rows),
        "uploads": sum(r["uploads"] for r in rows),
        "upload_pixels": sum(r["upload_pixels"] for r in rows),
        "peak_managed_bytes": max(r["managed_bytes"] for r in rows),
        "end_managed_bytes": rows[-1]["managed_bytes"],
        "allocator": [line[2:] for line in lines if "allocated_bytes=" in line],
    }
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
        report.update(full_ms=stats(full), clipped_ms=stats(clipped),
                      paired_delta_ms=stats(a-b for a, b in zip(full, clipped)))
    else:
        report.update(frame_ms=stats(r["total_ns"] for r in rows),
                      submit_ms=stats(r["submit_ns"] for r in rows),
                      wait_ms=stats(r["wait_ns"] for r in rows))
    return report


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("executable", type=Path)
    parser.add_argument("--output", type=Path, default=Path("target/benchmark"))
    parser.add_argument("--frames", type=int, default=120)
    parser.add_argument("--scenes", choices=SCENES, nargs="+", default=list(SCENES))
    parser.add_argument("--compare-blur", action="store_true",
                        help="render each draw list twice, alternating the full and clipped work regions")
    args = parser.parse_args(argv)
    if not 1 <= args.frames <= 3600:
        parser.error("--frames must be in 1..3600")
    if args.compare_blur and args.frames % 4:
        parser.error("--compare-blur requires a multiple of 4 for balanced ordering")
    binary = args.executable.resolve(strict=True)
    checksum = hashlib.sha256(binary.read_bytes()).hexdigest()
    args.output.mkdir(exist_ok=True, parents=True)
    data = {"sha256": checksum, "frames": args.frames, "compare_blur": args.compare_blur, "scenes": {}}
    if args.compare_blur:
        print("Scene          Full (ms)   Clipped (ms)   Paired gain (ms)    full / clipped p95")
    else:
        print("Scene          Frame (ms)    p95 (ms)   UI (ms)   immediate requests    uploads")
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
            m = summarize(file, args.frames, args.compare_blur)
            data["scenes"][name] = m
            if args.compare_blur:
                a, b = m["full_ms"], m["clipped_ms"]
                print(f"{name:13} {a['median']:10.3f} {b['median']:13.3f} "
                      f"{m['paired_delta_ms']['median']:17.3f} {a['p95']:11.3f} / {b['p95']:.3f}", flush=True)
            else:
                total = m["frame_ms"]
                print(f"{name:13} {total['median']:11.3f} {total['p95']:11.3f} {m['ui_ms']['median']:9.3f}"
                      f" {m['immediate_repaints']:20d} {m['uploads']:10d}", flush=True)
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
