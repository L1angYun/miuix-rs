# SPDX-License-Identifier: GPL-3.0-only
"""Independent strict validation for navigation_badges.py --motion."""

import csv
from itertools import product

PROFILES = ((1., 1.), (1.75, 1.), (2., 1.), (1.75, 2.))
RATES = (60, 90, 120)
LANES = ("retarget", "insets", "combined")
IDENTITY = "density fontScale count mode direction frame selected index label".split()
FIELDS = ("barWidthPx barHeightPx itemLeftPx itemTopPx itemRightPx itemBottomPx "
          "leftPx topPx rightPx bottomPx").split()
TIMING = "hz nanos scenario systemBottomPx".split()
SERIES = tuple(product(RATES, LANES, PROFILES, (3, 4, 5), ("Ltr", "Rtl")))


def last(hz):
    # Three frames beyond the 300 ms duration of the last change at frame 19.
    return 22 + 3 * hz // 10


def inputs(hz, lane, density, count, frame):
    ns = (frame * 1_000_000_000 + hz // 2) // hz
    if lane == "insets" or frame < 4 or 11 <= frame < 14:
        selected = 0
    elif 14 <= frame < 19:
        selected = count // 2
    else:
        selected = count - 1
    if lane == "retarget" or 11 <= frame < 14:
        bottom = 0
    elif 4 <= frame < 11:
        bottom = int(4 * density + .5)
    elif 14 <= frame < 19:
        bottom = int(21 * density + .5) + 1
    else:
        bottom = int(32 * density + .5)
    return ns, selected, bottom


def load(path):
    result = {}
    header = IDENTITY + FIELDS + TIMING
    with path.open(encoding="utf-8-sig", newline="") as stream:
        rows = csv.reader(stream, delimiter="\t")
        if next(rows, []) != header:
            raise ValueError(f"Wrong motion header in {path}")
        for n, row in enumerate(rows, 2):
            if len(row) != len(header):
                raise ValueError(f"Wrong field count at {path}:{n}")
            d, scale, count, direction = float(row[0]), float(row[1]), int(row[2]), row[4]
            frame, selected, i = map(int, row[5:8])
            hz, ns, lane, bottom = int(row[19]), int(row[20]), row[21], int(row[22])
            key = (hz, lane, d, scale, count, direction, frame, i)
            if (hz not in RATES or lane not in LANES or (d, scale) not in PROFILES
                    or count not in (3, 4, 5) or direction not in ("Ltr", "Rtl")
                    or not 3 <= frame <= last(hz) or not 0 <= i < count or key in result):
                raise ValueError(f"Unknown or duplicate observation at {path}:{n} {key}")
            label = "999+" if i == count - 1 else ("1", "dot", "88", "99+")[i]
            if (row[3] != "IconWithSelectedLabel" or row[8] != label
                    or (ns, selected, bottom) != inputs(hz, lane, d, count, frame)):
                raise ValueError(f"Wrong input, clock or committed selection at {path}:{n} {key}")
            result[key] = tuple(map(int, row[9:19]))

    for hz, lane, (d, scale), count, direction in SERIES:
        group = (hz, lane, d, scale, count, direction)
        positions = []
        for frame in range(3, last(hz) + 1):
            try:
                items = [result[group + (frame, i)] for i in range(count)]
            except KeyError as exc:
                raise ValueError(f"Missing observation in {path}: {exc}") from exc
            _, _, bottom = inputs(hz, lane, d, count, frame)
            sizes = {item[:2] for item in items}
            if len(sizes) != 1 or items[0][1] - max(item[5] for item in items) != bottom:
                raise ValueError(f"System inset not reflected in row at {path} {group} {frame}")
            # The second item is unselected throughout the insets-only trace.
            probe = items[1 if lane == "insets" else 0]
            positions.append(probe[7] - probe[3])
        if len(set(positions)) < 2:
            raise ValueError(f"Stationary badge during motion at {path} {group}")
    return result


def compare(reference, actual):
    if reference.keys() != actual.keys():
        raise ValueError("Motion inputs differ")
    groups = {f"{hz}/{lane}": dict(total=0, identical=0, bar=0, item=0, badge=0, maxPx=0)
              for hz, lane in product(RATES, LANES)}
    differences = []
    for key, ref in sorted(reference.items()):
        hz, lane, d, _, count, direction, frame, _ = key
        row = actual[key]
        group = groups[f"{hz}/{lane}"]
        group["total"] += 1
        group["bar"] += ref[:2] == row[:2]
        group["item"] += ref[2:6] == row[2:6]
        group["badge"] += ref[6:] == row[6:]
        w, h, il, it, ir, ib, l, t, r, b = row
        valid = (0 <= il < ir <= w and 0 <= it < ib <= h and l < r and t < b and
                 r - l >= b - t and t >= it and (r <= ir if direction == "Ltr" else l >= il))
        if row == ref and valid:
            group["identical"] += 1
        else:
            ns, selected, bottom = inputs(hz, lane, d, count, frame)
            delta = {name: v - u for name, u, v in zip(FIELDS, ref, row, strict=True) if u != v}
            group["maxPx"] = max([group["maxPx"], *map(abs, delta.values())])
            differences.append(dict(key=key, nanos=ns, selected=selected, systemBottomPx=bottom,
                                    rustMinusCompose=delta, valid=valid))
    return dict(cases=len(actual), identical=len(actual)-len(differences), groups=groups,
                keyFields="hz scenario density fontScale count direction frame index".split(),
                differences=differences)
