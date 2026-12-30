# SPDX-License-Identifier: GPL-3.0-only
"""Compare badge coordinates relative to the full glass bar, in physical pixels."""

import argparse
import csv
import io
from collections import Counter
from itertools import product
from pathlib import Path

KEY = "density fontScale direction slot label".split()
FIELDS = "barWidthPx barHeightPx leftPx topPx rightPx bottomPx".split()
DETAILS = "iconLeftPx iconTopPx iconRightPx iconBottomPx cropTopPx cropCutPx".split()
CASES = [(d, scale, direction, slot, label)
         for d, scale, direction, (slot, label) in product(
             (1., 1.75, 2.), (1., 1.2, 2.), ("Ltr", "Rtl"), (("first", "1"), ("last", "99+")))]


def load(path):
    data = path.read_bytes()
    encoding = "utf-16" if data.startswith((b"\xff\xfe", b"\xfe\xff")) else "utf-8-sig"
    rows = csv.reader(io.StringIO(data.decode(encoding)), delimiter="\t")
    header = next(rows, [])
    if header not in (KEY + FIELDS, KEY + FIELDS + DETAILS):
        raise ValueError(f"{path} unexpected columns {header}")
    result = {}
    for index, values in enumerate(rows, 2):
        if len(values) != len(header):
            raise ValueError(f"{path}:{index} expected {len(header)} columns")
        case = (float(values[0]), float(values[1]), *values[2:5])
        if case not in CASES or case in result:
            raise ValueError(f"{path}:{index} unknown or duplicate sample {case}")
        result[case] = tuple(map(int, values[5:]))
    missing = [case for case in CASES if case not in result]
    if missing:
        raise ValueError(f"{path} missing {len(missing)} cases, first {missing[0]}")
    return result


def compare(reference, actual):
    errors = Counter()
    worst = [0] * len(FIELDS)
    controls = 0
    for key in CASES:
        d, scale, direction, slot, _ = key
        ref = reference[key][:6]
        row = actual[key]
        w, h, l, t, r, b = row[:6]
        deltas = [v - u for v, u in zip(row[:6], ref)]
        worst = [max(a, abs(b)) for a, b in zip(worst, deltas)]
        why = []
        if any(deltas):
            errors["geometry"] += 1
            # A width change moves the far edge even for an unchanged icon.
            # The badge's start and bottom are the two anchor-sensitive edges.
            dx = deltas[2] if direction == "Ltr" else deltas[4]
            dy = deltas[5]
            dw, dh = deltas[4] - deltas[2], deltas[5] - deltas[3]
            if dx or dy:
                errors["anchor"] += 1
            if dw or dh:
                errors["size"] += 1
            diff = " ".join(f"{name}={v:+}" for name, v in zip(FIELDS, deltas) if v)
            why.append(f"{diff} anchor=({dx:+},{dy:+}) size=({dw:+},{dh:+})")
        if not (0 <= l < r <= w and 0 <= t < b <= h and r - l >= b - t):
            errors["bounds"] += 1
            why.append("invalid bar or badge bounds")
        if len(row) > 6:
            controls += 1
            il, it, ir, ib, crop, cut = row[6:]
            near_left = (slot == "first") == (direction == "Ltr")
            if not (0 <= il < ir <= w and 0 <= it < ib <= h and
                    (il + ir < w) == near_left and ir - il == ib - it):
                errors["icon"] += 1
                why.append(f"unexpected icon rect {il,it,ir,ib}")
            if not (t < crop < b and cut == crop - t):
                errors["clip"] += 1
                why.append(f"unexpected clip {crop=} {cut=}")
        if why:
            print(f"{d:g}x scale={scale:g} {direction} {slot}  " + "  ".join(why))
    print(f"exact {len(CASES)-errors['geometry']}/{len(CASES)}  "
          f"anchor mismatches {errors['anchor']}  size mismatches {errors['size']}  "
          f"icon/clip checks {controls}  invalid {errors['bounds']+errors['icon']+errors['clip']}")
    print("maximum absolute delta (px)", dict(zip(FIELDS, worst)))
    return int(bool(errors))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("compose", type=Path)
    parser.add_argument("rust", type=Path)
    args = parser.parse_args()
    try:
        return compare(load(args.compose), load(args.rust))
    except (ValueError, OSError, csv.Error) as exc:
        parser.error(str(exc))


if __name__ == "__main__":
    raise SystemExit(main())
