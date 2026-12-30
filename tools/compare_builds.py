# SPDX-License-Identifier: GPL-3.0-only
"""Compare two desktop builds with alternating, independent whole-frame runs."""
import argparse
import csv
import hashlib
import json
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory

import benchmark


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def measure(binary, file, scene, frames):
    command = [binary, "--benchmark", file, f"--frames={frames}", *benchmark.SCENES[scene]]
    result = subprocess.run(command, timeout=600, capture_output=True,
                            creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
    if result.returncode:
        detail = result.stderr.decode("utf-8", errors="replace")[-512:]
        raise RuntimeError(f"{file.name} exited with {result.returncode}. {detail}")
    return benchmark.summarize(file, frames, compare=False, scene=scene)


def pool(runs):
    """Pool individual frames, never per-run medians or percentiles."""
    total, ui, submit, wait, pixels = [], [], [], [], []
    reports = [report for _, report in runs]
    for file, report in runs:
        with file.open(encoding="utf-8", newline="") as source:
            for row in csv.DictReader(line for line in source if not line.startswith("#")):
                total.append(int(row["total_ns"]))
                ui.append(int(row["ui_ns"]))
                submit.append(int(row["submit_ns"]))
                wait.append(int(row["wait_ns"]))
        if "blur_work" in report:
            pixels.append(report["blur_work"]["primary"]["filter_pixels"])
    return {
        "frames": len(total),
        "frame_ms": benchmark.stats(total),
        "ui_ms": benchmark.stats(ui),
        "submit_ms": benchmark.stats(submit),
        "wait_ms": benchmark.stats(wait),
        "uploads": sum(r["uploads"] for r in reports),
        "upload_pixels": sum(r["upload_pixels"] for r in reports),
        "peak_managed_bytes": max(r["peak_managed_bytes"] for r in reports),
        "multi_pass_frames": sum(r["multi_pass_frames"] for r in reports),
        "repaint_frames": {
            kind: sum(r["by_repaint"][kind]["frames"] for r in reports)
            for kind in ("immediate", "delayed", "sleeping")
        },
        "over_60hz_budget": sum(ns * 60 > 1_000_000_000 for ns in total),
        # A build predating filter counters has unknown work, not zero work.
        "filter_pixels": sum(pixels) if len(pixels) == len(runs) else None,
    }


def compare_scene(folder, binaries, name, index, rounds, frames):
    builds = list(binaries)
    samples = {key: [] for key in builds}
    scene = {"runs": []}
    for turn in range(rounds):
        order = reversed(builds) if (index + turn) % 2 else builds
        for key in order:
            file = folder / f"{name}-{turn}-{key}.csv"
            report = measure(binaries[key], file, name, frames)
            env = report["environment"]
            if scene.setdefault("environment", env) != env:
                raise ValueError(f"Different measurement environment in {file.name}")
            samples[key].append((file, report))
            run = {"build": key, "round": turn, "csv": file.name, "sha256": digest(file)}
            if "by_input" in report:
                # Keep per-action distributions tied to the sampled run.
                run["by_input"] = report["by_input"]
            scene["runs"].append(run)
    for key in builds:
        scene[key] = pool(samples[key])
        frame, ui = scene[key]["frame_ms"], scene[key]["ui_ms"]
        pixels = scene[key]["filter_pixels"]
        print(f"{name:13} {key:5} {frame['median']:9.3f} {frame['p95']:8.3f}"
              f" {ui['median']:9.3f} {ui['p95']:8.3f} {scene[key]['over_60hz_budget']:9}"
              f" {scene[key]['peak_managed_bytes']:13d} {scene[key]['upload_pixels']:14d}"
              f"    {pixels if pixels is not None else '-'}", flush=True)
    return scene


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("old", type=Path)
    parser.add_argument("new", type=Path)
    parser.add_argument("--output", type=Path, required=True)
    benchmark.add_scenes(parser)
    parser.add_argument("--rounds", type=int, default=4)
    parser.add_argument("--frames", type=int, default=240)
    args = parser.parse_args(argv)
    if args.rounds < 1:
        parser.error("--rounds must be positive")
    benchmark.check_frames(parser, args)

    binaries = {"old": args.old.resolve(strict=True), "new": args.new.resolve(strict=True)}
    checksums = {key: digest(path) for key, path in binaries.items()}
    args.output.mkdir(parents=True, exist_ok=True)
    print("Scene         Build  Frame ms      p95     UI ms      p95    >1/60s"
          "  Managed peak B  Upload pixels    Filter pixels")
    # Each invocation uses a fresh directory. Publish the manifest last so
    # interrupted reruns cannot replace files from a previous comparison.
    with TemporaryDirectory(dir=args.output) as tmp:
        folder = Path(tmp) / "samples"
        folder.mkdir()
        data = {"rounds": args.rounds, "frames_per_run": args.frames, "sha256": checksums,
                "csv_dir": f"runs-{Path(tmp).name}", "scenes": {}}
        for index, name in enumerate(dict.fromkeys(args.scenes)):
            data["scenes"][name] = compare_scene(
                folder, binaries, name, index, args.rounds, args.frames)
        for key, binary in binaries.items():
            if digest(binary) != checksums[key]:
                raise ValueError(f"The {key} executable changed during sampling")
        summary = Path(tmp) / "metrics.json"
        summary.write_text(json.dumps(data, indent=2) + "\n", encoding="utf-8")
        folder.rename(args.output / data["csv_dir"])
        summary.replace(args.output / summary.name)


if __name__ == "__main__":
    main()
