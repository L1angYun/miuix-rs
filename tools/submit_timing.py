# SPDX-License-Identifier: GPL-3.0-only
"""Validate --submit-timing CSVs and summarize wall times, including the 60 Hz tail."""
import argparse
from collections import defaultdict
import csv
from math import ceil
from pathlib import Path
import sys


PARTS = ("tessellate_ns", "encode_ns", "queue_submit_ns", "submit_other_ns")
DRAW = ("submit_ns", *PARTS, "wait_ns")
REPLAY = {"replay_" + k for k in DRAW}
HEADER = ("scene", "mode", "budget_basis", "frames", "long_frames", "submit_over_budget",
          "stage", "mean_ms", "p95_ms", "long_mean_ms", "long_p95_ms")


def check_sum(row, total, parts):
    delta = sum(row[key] for key in parts) - row[total]
    if delta:
        raise ValueError(f"frame {row['frame']}: {total} parts differ by {delta:+d} ns")


def samples(source):
    header = next(source, "").strip()
    if not header.startswith("#") or not header.endswith(("compare_blur=true", "compare_blur=false")):
        raise ValueError("missing benchmark header with compare_blur")
    compare = header.endswith("compare_blur=true")
    reader = csv.DictReader(line for line in source if not line.startswith("#"))
    fields = reader.fieldnames or []
    if len(set(fields)) != len(fields):
        raise ValueError("duplicate column")
    missing = {"frame", "ui_ns", "total_ns", "full_first", "replay_draw_ns", *DRAW}.difference(fields)
    if compare:
        missing.update(REPLAY.difference(fields))
    if missing:
        raise ValueError(f"missing {', '.join(sorted(missing))}. Capture with --submit-timing")
    if not compare and REPLAY.intersection(fields):
        raise ValueError("unexpected replay timings in primary mode")

    groups = defaultdict(list)
    order = []
    for i, raw in enumerate(reader):
        try:
            row = {k: int(v) for k, v in raw.items()}
        except (ValueError, TypeError) as exc:
            raise ValueError(f"frame {i}: malformed numeric row") from exc
        for key, value in row.items():
            if value < 0:
                raise ValueError(f"frame {i}: negative {key}")
        if row["frame"] != i:
            raise ValueError(f"expected frame {i}")
        first = row["full_first"]
        if first not in (0, 1) or bool(row["replay_draw_ns"]) != compare or (first and not compare):
            raise ValueError(f"frame {i}: inconsistent comparison mode")
        check_sum(row, "total_ns", ("ui_ns", "submit_ns", "wait_ns"))
        if compare:
            check_sum(row, "replay_draw_ns", ("replay_submit_ns", "replay_wait_ns"))
            order.append(first)
        for prefix in (("", "replay_") if compare else ("",)):
            check_sum(row, prefix + "submit_ns", (prefix + key for key in PARTS))
            draw = {key: row[prefix + key] for key in DRAW}
            if compare:
                # Both renderers reuse the same layout. Compare draw time only.
                mode = "full" if bool(first) == (prefix == "") else "clipped"
                groups[mode].append(dict(draw_ns=draw["submit_ns"] + draw["wait_ns"], **draw))
            else:
                groups["primary"].append(dict(total_ns=row["total_ns"], ui_ns=row["ui_ns"], **draw))
    if not groups:
        raise ValueError("no measured frames")
    if compare:
        cycle = (1, 0, 0, 1) if order[0] else (0, 1, 1, 0)
        if sum(order) * 2 != len(order) or any(v != cycle[i % 4] for i, v in enumerate(order)):
            raise ValueError("expected balanced ABBA or BAAB comparison order")
    return groups


def stats(rows, stage):
    if not rows:
        return None, None
    values = sorted(r[stage] for r in rows)
    return sum(values) / len(values) / 1e6, values[ceil(.95 * len(values)) - 1] / 1e6


def summarize(source, scene):
    for mode, rows in sorted(samples(source).items()):
        basis = "total_ns" if mode == "primary" else "draw_ns"
        tail = [r for r in rows if r[basis] * 60 > 1_000_000_000]
        slow_submit = sum(r["submit_ns"] * 60 > 1_000_000_000 for r in rows)
        for stage in rows[0]:
            yield (scene, mode, basis[:-3], len(rows), len(tail), slow_submit, stage[:-3],
                   *stats(rows, stage), *stats(tail, stage))


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("files", nargs="+", type=Path, help="one CSV per scene, e.g. glass.csv")
    args = parser.parse_args(argv)
    output = []
    for path in args.files:
        try:
            with path.open(encoding="utf-8-sig", newline="") as source:
                output.extend(summarize(source, path.stem))
        except (OSError, ValueError, csv.Error) as exc:
            parser.error(f"{path}: {exc}")
    writer = csv.writer(sys.stdout, lineterminator="\n")
    writer.writerow(HEADER)
    writer.writerows(output)


if __name__ == "__main__":
    main()
