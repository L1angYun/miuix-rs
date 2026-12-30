# SPDX-License-Identifier: GPL-3.0-only
"""Pair two or three release easing_cost executables, or verify a completed run offline."""
import argparse
import csv
import hashlib
import io
import json
import math
from pathlib import Path
import re
from statistics import median
import struct
import subprocess
import sys
import tempfile

ORDERS = {"AB": ["AB", "BA", "BA", "AB"], "ABC": ["ABC", "CBA", "BCA", "ACB", "CAB", "BAC"]}
FIELDS = "case,batch,groups,lanes,calls,exits,input,output,icon_y,elapsed_ns"
# Logical groups, lanes per group, curve calls and endpoint exits per timed batch.
WORK = {
    "active": (32768, 1, 32768, 0), "callback": (32768, 1, 32768, 0),
    "mixed_branch": (32768, 1, 32768, 16384), "endpoints": (32768, 1, 32768, 32768),
    "nav60": (32775, 1, 32775, 3450), "nav90": (32788, 1, 32788, 2342),
    "nav120": (32782, 1, 32782, 1772), "nav11": (3002, 11, 14931, 1106),
    "sheet2": (16391, 2, 32782, 17720), "press": (32775, 1, 24909, 0),
    "widget90": (19, "", "", ""),
}


def schedule(tags, rounds):
    cycle = ORDERS[tags]
    if not 1 <= rounds <= 192 or rounds % len(cycle):
        raise ValueError(f"rounds must be a multiple of {len(cycle)} in 1..192")
    return cycle * (rounds // len(cycle))


def sample(rows, tag, inputs, outputs):
    times = {k: [] for k in WORK}
    for r in rows:
        key = r["case"]
        if tuple(r[k] for k in ("groups", "lanes", "calls", "exits")) != tuple(map(str, WORK[key])):
            raise ValueError(f"{key}: workload changed")
        if int(r["batch"]) != len(times[key]) or int(r["elapsed_ns"]) <= 0:
            raise ValueError(f"{key}: bad batch or elapsed time")
        if key == "widget90":
            if r["input"] != "frames3to22" or not math.isfinite(float(r["icon_y"])):
                raise ValueError("unexpected widget sample")
        elif r["icon_y"] or not re.fullmatch("[0-9a-f]{16}", r["input"]):
            raise ValueError(f"{key}: malformed input")
        if inputs.setdefault(key, r["input"]) != r["input"]:
            raise ValueError(f"{key}: inputs differ")
        signature = r["output"], r["icon_y"]
        if (not re.fullmatch("[0-9a-f]{16}", r["output"])
                or outputs.setdefault((tag, key), signature) != signature):
            raise ValueError(f"{tag} {key}: inconsistent results")
        times[key].append(int(r["elapsed_ns"]) / WORK[key][0])
    if any(len(v) != 9 for v in times.values()):
        raise ValueError("expected nine batches per case")
    if (inputs["active"] != inputs["callback"]
            or outputs[tag, "active"] != outputs[tag, "callback"]):
        raise ValueError("callback and direct samples differ")
    return {k: median(v) for k, v in times.items()}


def f32(bits):
    return struct.unpack(">f", bytes.fromhex(bits))[0]


def audit_grid():
    grid = ["bf800000", "80000000", "00000000", "00000001", "34000000",
            "3f7fffff", "3f800000", "40000000"]
    grid.extend(struct.pack(">f", n / 4096).hex() for n in range(1, 4096))
    return grid


def audit(rows):
    if [r["x_bits"] for r in rows] != audit_grid():
        raise ValueError("unexpected audit grid")
    values = {r["x_bits"]: r["y_bits"] for r in rows}
    for x, y in values.items():
        if not re.fullmatch("[0-9a-f]{8}", y) or not math.isfinite(f32(y)):
            raise ValueError(f"{x}: invalid curve output")
        if not 0 < f32(x) < 1 and x != y:
            raise ValueError(f"{x}: endpoint or pass-through changed")
    return values


def differences(values, reference):
    ys = [f32(values[x]) for x in sorted(values, key=f32) if 0 <= f32(x) <= 1]
    errors = {x: abs(f32(y) - f32(reference[x])) for x, y in values.items()}
    return {
        "samples": len(values), "y_outside_unit": sum(not 0 <= y <= 1 for y in ys),
        "sampled_reversals": sum(y > z for y, z in zip(ys, ys[1:])),
        "bit_changes_vs_B": sum(y != reference[x] for x, y in values.items()),
        "max_abs_vs_B": max(errors.values()),
        "worst_x_bits": max(errors, key=errors.get) if any(errors.values()) else None,
    }


def summary(runs, order, outputs):
    table = io.StringIO(newline="")
    writer = None
    for key in WORK:
        for old, new in (["AB", "BC", "AC"] if "C" in order[0] else ["AB"]):
            first = [r[old][key] for r in runs]
            second = [r[new][key] for r in runs]
            delta = [100 * (b / a - 1) for a, b in zip(first, second)]
            early = [o.index(old) < o.index(new) for o in order]
            center = median(delta)
            row = {"case": key, "from": old, "to": new, "paired_runs": len(order),
                   "old_ns_per_group": median(first), "new_ns_per_group": median(second),
                   "median_delta_pct": center, "mad_pp": median(abs(d - center) for d in delta),
                   "min_pct": min(delta), "max_pct": max(delta),
                   "old_first_pct": median(d for d, e in zip(delta, early) if e),
                   "new_first_pct": median(d for d, e in zip(delta, early) if not e),
                   "faster_pairs": sum(d < 0 for d in delta),
                   "same_output_bits_hash": outputs[old, key] == outputs[new, key]}
            if writer is None:
                writer = csv.DictWriter(table, fieldnames=list(row), lineterminator="\n")
                writer.writeheader()
            writer.writerow({k: round(v, 5) if isinstance(v, float) else v for k, v in row.items()})
    return table.getvalue()


def compare(folder, order, self_check, binaries=None):
    files, inputs, outputs, runs = {}, {}, {}, []

    def read(name, tag, fields, *args):
        path = folder / name
        if binaries:
            with path.open("xb") as stream:
                subprocess.run([binaries[tag], *args], stdout=stream, check=True, timeout=120)
        raw = path.read_bytes()
        files[name] = hashlib.sha256(raw).hexdigest()
        data = csv.DictReader(io.StringIO(raw.decode("utf-8-sig")))
        if data.fieldnames != fields.split(","):
            raise ValueError(f"{name}: unexpected header")
        rows = list(data)
        if any(None in r or None in r.values() for r in rows):
            raise ValueError(f"{name}: malformed row")
        return rows

    probes = {k: audit(read(f"audit-{k}.csv", k, "x_bits,y_bits", "--audit")) for k in order[0]}
    for turn, sequence in enumerate(order):
        runs.append({k: sample(read(f"{turn:03}-{k}.csv", k, FIELDS), k, inputs, outputs)
                     for k in sequence})
    if self_check and (probes["A"] != probes["B"] or
                       any(outputs["A", key] != outputs["B", key] for key in WORK)):
        raise ValueError("identical binaries produced different outputs")
    results = {k: {**differences(values, probes["B"]), "widget90_y22": float(outputs[k, "widget90"][1])}
               for k, values in probes.items()}
    return {"inputs": inputs, "audit": results, "files": files}, summary(runs, order, outputs)


def verify(folder):
    meta = json.loads((folder / "metrics.json").read_text(encoding="utf-8"))
    hashes = meta["sha256"]
    tags = "".join(sorted(hashes))
    if (tags not in ORDERS or set(meta["binaries"]) != set(tags)
            or not isinstance(meta["self_check"], bool)
            or any(not re.fullmatch("[0-9a-f]{64}", hashes[k]) for k in tags)
            or len(set(hashes.values())) != (1 if meta["self_check"] else len(tags))
            or (meta["self_check"] and tags != "AB")
            or meta["order"] != schedule(tags, len(meta["order"]))):
        raise ValueError("invalid run metadata")
    results, table = compare(folder, meta["order"], meta["self_check"])
    if "schema" not in meta:
        # Earlier recordings used B as the 24-step reference and omitted CSV digests.
        del results["files"]
        for audit_row in meta["audit"].values():
            for key in ("bit_changes_vs_", "max_abs_vs_"):
                audit_row[key + "B"] = audit_row.pop(key + "24")
    elif meta["schema"] != "EASING1":
        raise ValueError("unknown recording format")
    if any(meta[k] != v for k, v in results.items()):
        raise ValueError("raw samples do not match the recorded metrics")
    if table != (folder / "summary.csv").read_text(encoding="utf-8"):
        raise ValueError("summary differs from the raw samples")
    print("Verified", folder, len(meta["order"]), "rounds")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("programs", nargs="*", type=Path, help="A B [C], with B as numerical reference")
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--output", type=Path)
    mode.add_argument("--verify", type=Path)
    parser.add_argument("--rounds", type=int, help="multiple of 4 for AB or 6 for ABC (default 12)")
    parser.add_argument("--self-check", action="store_true", help="compare two identical binaries")
    args = parser.parse_args()
    if args.verify:
        if args.programs or args.rounds is not None or args.self_check:
            parser.error("--verify accepts only a recording directory")
        return verify(args.verify)
    if len(args.programs) not in (2, 3):
        parser.error("provide two or three release easing_cost binaries")
    binaries = {k: v.resolve(strict=True) for k, v in zip("ABC", args.programs)}
    order = schedule("".join(binaries), 12 if args.rounds is None else args.rounds)

    def hashes():
        return {k: hashlib.sha256(p.read_bytes()).hexdigest() for k, p in binaries.items()}

    initial = hashes()
    distinct = len(set(initial.values()))
    if args.self_check and (len(binaries) != 2 or distinct != 1):
        parser.error("--self-check requires two identical binaries")
    if not args.self_check and distinct != len(binaries):
        parser.error("duplicate binaries, use --self-check only to measure noise")
    args.output.mkdir(exist_ok=True, parents=True)
    folder = Path(tempfile.mkdtemp(prefix="easing-", dir=args.output))
    print("Recording", folder.resolve(), flush=True)
    results, table = compare(folder, order, args.self_check, binaries)
    if initial != hashes():
        raise ValueError("binary changed during measurement")
    meta = {"schema": "EASING1", "binaries": {k: str(p) for k, p in binaries.items()},
            "sha256": initial, "order": order, "self_check": args.self_check, **results}
    (folder / "summary.csv").write_bytes(table.encode())
    tmp = folder / "partial.json"
    tmp.write_text(json.dumps(meta, indent=2, allow_nan=False) + "\n", encoding="utf-8")
    tmp.replace(folder / "metrics.json")
    print("Completed", folder / "metrics.json")


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, TypeError, KeyError, csv.Error, subprocess.SubprocessError) as exc:
        sys.exit(f"easing_bench: {exc}")
