# SPDX-License-Identifier: GPL-3.0-only
"""Measure Home switch centers and track RGB from a controls.py --boundary archive."""
import argparse
import csv
from hashlib import sha256
from io import StringIO
import json
import math
from pathlib import Path
import sys

import numpy as np

import controls
from capture import digest
from control_compare import read_frame


FIELDS = ("name", "frame", "composeX", "composeTrack", "rustX", "rustTrack", "regionMae")
BOUNDS = [30, 745, 154, 843]


def unique(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise ValueError(f"Duplicate JSON key: {key}")
        result[key] = value
    return result


def document(path):
    raw = path.read_bytes()
    data = json.loads(raw, object_pairs_hook=unique)
    if not isinstance(data, dict):
        raise ValueError(f"Expected a JSON object: {path}")
    return data, sha256(raw).hexdigest()


def check_items(report, meta, regions, frames):
    for key, value in {**meta, "frames": frames, "scoreTools": controls.SCORE_TOOLS}.items():
        if report.get(key) != value:
            raise ValueError(f"Stale or mismatched metrics: {key}")
    items = report.get("items")
    if not isinstance(items, list) or len(items) != len(regions):
        raise ValueError("Incomplete --boundary metrics")
    scores = {}
    for item in items:
        if not isinstance(item, dict):
            raise ValueError("Malformed frame")
        name, score = item.get("name"), item.get("regionMae")
        if (not isinstance(name, str) or name in scores or name not in regions
                or item.get("region") != regions[name] or type(score) not in (float, int)
                or not math.isfinite(score) or not 0 <= score <= 255):
            raise ValueError(f"Invalid or duplicate frame: {name}")
        scores[name] = score
    return scores


def sample(rgb):
    # On the horizontal diameter require one continuous, near-white core.
    # Pixel i occupies [i,i+1). The top track sample is above the largest thumb.
    xs = np.flatnonzero(rgb[794, 50:134].min(axis=1) >= 250) + 50
    x = None
    if 30 <= len(xs) <= 42 and xs[-1] - xs[0] + 1 == len(xs):
        x = float(xs[0] + xs[-1] + 1) / 2
    return x, bytes(rgb[772, 92]).hex().upper()


def pair(name, frame, compose, rust, expected):
    left, top, right, bottom = BOUNDS
    area = np.s_[top:bottom, left:right]
    mae = float(np.abs(np.subtract(compose[area], rust[area], dtype=np.int16)).mean())
    if mae != expected:
        raise ValueError(f"Region score does not match pixels: {name}")
    ax, at = sample(compose)
    bx, bt = sample(rust)
    return dict(name=name, frame=frame, composeX=ax, composeTrack=at,
                rustX=bx, rustTrack=bt, regionMae=round(mae, 6))


def summarize(rows):
    paired = [r for r in rows if r["composeX"] is not None and r["rustX"] is not None]
    unresolved = [r["name"] for r in rows if r["composeX"] is None or r["rustX"] is None]
    dx = [abs(r["composeX"] - r["rustX"]) for r in paired]
    return dict(total=len(rows), paired=len(paired), unresolved=unresolved,
                xMatches=dx.count(0), maxDx=max(dx) if dx and not unresolved else None,
                trackMatches=sum(r["composeTrack"] == r["rustTrack"] for r in paired))


def checked_image(folder, filename, hashes):
    rgb, data = read_frame(folder / filename)
    if sha256(data).hexdigest() != hashes[filename]:
        raise ValueError(f"Image changed during measurement: {folder / filename}")
    return rgb


def inspect(root, exe=None):
    # Recreate the entire suite, not just the switch subset. This also checks
    # the original route, timestamps, physical input and exact capture names.
    files, regions, frames = controls.batch(controls.BOUNDARIES)
    images = [name + ".png" for name in regions]
    compose, rust = root / "compose", root / "rust"
    if compose.samefile(rust):
        raise ValueError("Expected distinct recordings")
    ref, ref_id = document(compose / "manifest.json")
    native, rust_id = document(rust / "manifest.json")
    metrics, metrics_id = document(root / "metrics.json")
    meta = controls.reference_metadata(controls.BOUNDARIES)
    controls.validate(compose, files, images, meta)
    replay = dict(meta, reference=ref_id)
    if exe is not None:
        replay["rust"] = digest(exe)
    replay = controls.validate(rust, {}, images, replay)
    scores = check_items(metrics, replay, regions, frames)
    cases = {c.name: c for c in controls.BOUNDARIES}
    rows = []
    for case in ("switch-back18", "switch-back19"):
        for theme in ("light", "dark"):
            for frame, stage in cases[case].samples:
                name = f"{theme}-{case}-{stage}"
                filename = name + ".png"
                if (frames[name] != frame or regions[name] != BOUNDS
                        or (compose / filename).samefile(rust / filename)):
                    raise ValueError(f"Invalid switch pair: {name}")
                a = checked_image(compose, filename, ref["sha256"])
                b = checked_image(rust, filename, native["sha256"])
                rows.append(pair(name, frame, a, b, scores[name]))
    if len(rows) != 48 or len({r["name"] for r in rows}) != 48:
        raise ValueError("Expected 48 distinct switch frames")
    for path, expected in ((compose / "manifest.json", ref_id), (rust / "manifest.json", rust_id),
                           (root / "metrics.json", metrics_id)):
        if digest(path) != expected:
            raise ValueError(f"Archive changed while reading: {path}")
    return dict(**replay, rustManifest=rust_id, metrics=metrics_id, binaryVerified=exe is not None,
                reader=digest(Path(__file__)), **summarize(rows), rows=rows)


def table(rows):
    buf = StringIO()
    out = csv.DictWriter(buf, FIELDS, delimiter="\t", lineterminator="\n")
    out.writeheader()
    out.writerows(rows)
    return buf.getvalue()


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path, help="archive containing compose/, rust/ and metrics.json")
    parser.add_argument("--exe", type=Path, help="also verify the Rust binary hash, without executing it")
    parser.add_argument("--verify-tsv", type=Path, help="check an existing seven-column table against PNGs")
    parser.add_argument("--tsv", type=Path, help="save the measurements to a new TSV outside the recordings")
    parser.add_argument("--details", action="store_true", help="include all rows in stdout JSON")
    args = parser.parse_args(argv)
    root = args.root.resolve(strict=True)
    result = inspect(root, args.exe)
    text = table(result["rows"])
    if args.verify_tsv and args.verify_tsv.read_text(encoding="utf8") != text:
        raise ValueError(f"TSV does not match the measured archive: {args.verify_tsv}")
    if args.tsv:
        dest = args.tsv.resolve()
        if dest.suffix.lower() != ".tsv" or any((root / s).resolve() in dest.parents for s in ("compose", "rust")):
            parser.error("--tsv requires a new .tsv file outside compose/ and rust/")
        with args.tsv.open("xb") as stream:
            stream.write(text.encode("utf8"))
    if not args.details:
        del result["rows"]
    result["tsvSha256"] = sha256(text.encode("utf8")).hexdigest()
    print(json.dumps(result, indent=2, allow_nan=False))
    # Mismatches are valid measurements. Unknown centers are not matches.
    return 2 if result["unresolved"] else 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except (OSError, ValueError, KeyError) as exc:
        sys.exit(f"Invalid switch recording: {exc}")
