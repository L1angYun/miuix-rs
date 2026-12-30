# SPDX-License-Identifier: GPL-3.0-only
"""Compare two release miuix-desktop --lib test binaries or verify a BRUSH1 recording."""
import argparse
import csv
import hashlib
import io
import json
import math
import os
import re
from pathlib import Path
from statistics import median
import subprocess
import sys
import tempfile

TEST = "gpu::pressure::brush_pressure"
# Live slots, visible draws (two submissions), slots replaced by fresh RGBA.
CASES = {
    "scan32": (32, 32, 0), "scan33": (33, 33, 0), "scan64": (64, 64, 0),
    "replace1": (32, 32, 1), "replace32": (32, 32, 32),
    "pulse64": (64, 32, 0), "rotate32": (32, 32, 0),
    "rolling64": (64, 32, 0), "reverse33": (33, 33, 0),
}
STAGES = ("prepare", "ui", "submit", "wait", "other")
FIELDS = ("frame", "uploads", "payload_bytes", "prepare_ns", "ui_ns",
          "submit_ns", "wait_ns", "total_ns")


def sha(path):
    h = hashlib.sha256()
    with path.open("rb") as f:
        for block in iter(lambda: f.read(1 << 20), b""):
            h.update(block)
    return h.hexdigest()


def phase(case, index):
    if case == "pulse64":
        return {0: "pulse", 1: "restore", 2: "settle"}.get(index % 32, "post")
    if case == "reverse33":
        return "reverse" if index % 2 else "forward"
    return "steady"


def validate(cases, frames, rounds):
    if (not cases or any(k not in CASES for k in cases) or len(cases) != len(set(cases))):
        raise ValueError("Expected unique brush cases")
    if type(frames) is not int or frames % 64 or not 64 <= frames <= 3584:
        raise ValueError("--frames must cover complete 64-frame cycles (64..3584)")
    if type(rounds) is not int or rounds % 2 or not 2 <= rounds <= 32:
        raise ValueError("--rounds must be even (2..32)")


def parse(text, case, frames):
    """Read only a successful, single-test libtest run in pretty format."""
    lines = [s.strip() for s in text.splitlines()]
    results = [s for s in lines if s.startswith("test result:")]
    expected_test = f"test {TEST} ..."
    tests = [s for s in lines if s.startswith("test ") and not s.startswith("test result:")]
    success = "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured;"
    if (len(results) != 1 or not results[0].startswith(success)
            or tests not in ([expected_test], [expected_test + " ok"])):
        raise ValueError("Expected one passing gpu::pressure::brush_pressure test")
    lines = [s for s in lines if s.startswith("BRUSH")]
    sources, draws, fresh = CASES[case]
    expected = f"BRUSH1 case {case} {sources} {draws} {fresh} 64 {frames}"
    if len(lines) != frames + 2 or not lines[0].startswith("BRUSH1 adapter ") or lines[1] != expected:
        raise ValueError("Missing or incomplete BRUSH1 output or wrong case, warmup or frame count")
    adapter = lines[0].removeprefix("BRUSH1 adapter ").strip()
    if (not adapter.startswith("AdapterInfo {") or "device_type: " not in adapter
            or "device_type: Cpu" in adapter or "backend: " not in adapter):
        raise ValueError("Missing GPU metadata or CPU adapter")
    rows = []
    for index, line in enumerate(lines[2:]):
        parts = line.split()
        if (parts[:2] != ["BRUSH1", "row"] or len(parts) != len(FIELDS) + 2
                or any(len(s) > 39 or not s.isascii() or not s.isdecimal() for s in parts[2:])):
            raise ValueError(f"Malformed BRUSH1 row at frame {index}")
        row = dict(zip(FIELDS, map(int, parts[2:])))
        row["other_ns"] = row["total_ns"] - sum(row[name + "_ns"] for name in STAGES[:-1])
        if (row["frame"] != index or row["total_ns"] == 0 or row["other_ns"] < 0
                or not fresh <= row["uploads"] <= draws
                or row["payload_bytes"] != row["uploads"] * 128 * 128 * 4):
            raise ValueError(f"Invalid sequence, count, payload or timing at frame {index}")
        rows.append(dict(row, phase=phase(case, index), draws=draws, replacements=fresh))
    return adapter, rows


def run(binary, case, frames, log):
    env = dict(os.environ, MIUIX_BRUSH_CASE=case, MIUIX_BRUSH_FRAMES=str(frames))
    command = [binary, TEST, "--exact", "--ignored", "--nocapture", "--test-threads=1",
               "--format", "pretty", "--color", "never"]
    try:
        result = subprocess.run(command, env=env, capture_output=True, timeout=600,
                                creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
    except subprocess.TimeoutExpired as exc:
        log.write_bytes(exc.stdout or b"")
        log.with_suffix(".stderr").write_bytes(exc.stderr or b"")
        raise RuntimeError(f"{log.name} timed out after {exc.timeout}s") from exc
    log.write_bytes(result.stdout)
    if result.stderr:
        log.with_suffix(".stderr").write_bytes(result.stderr)
    if result.returncode:
        detail = result.stderr.decode("utf-8", errors="replace")[-512:]
        raise RuntimeError(f"{log.name} exited with {result.returncode}. {detail}")


def stats(rows):
    n = len(rows)
    times = sorted(row["total_ns"] for row in rows)
    seconds = sum(times) / 1e9
    draws = sum(row["draws"] for row in rows)
    calls = sum(row["uploads"] for row in rows)
    size = sum(row["payload_bytes"] for row in rows)
    result = {
        "frames": n, "draws": draws, "uploads": calls, "payload_bytes": size,
        "elapsed_s": seconds, "mean_ms": seconds * 1000 / n,
        "p50_ms": median(times) / 1e6, "p95_ms": times[math.ceil(n * .95) - 1] / 1e6,
        "frames_s": n / seconds, "draws_s": draws / seconds,
        "uploads_frame": calls / n, "uploads_s": calls / seconds,
        "payload_MiB_s": size / (1 << 20) / seconds,
    }
    for name in STAGES:
        result[name + "_ms"] = sum(row[name + "_ns"] for row in rows) / n / 1e6
    return result


def delta(a, b):
    # Positive means faster or less upload work. Units stay in column names.
    values = {field + "_saved": a[field] - b[field]
              for field in ("mean_ms", "p50_ms", "p95_ms", "uploads_frame", "payload_bytes")}
    for name in STAGES:
        values[name + "_ms_saved"] = a[name + "_ms"] - b[name + "_ms"]
    values["draws_s_gain_pct"] = 100 * (b["draws_s"] / a["draws_s"] - 1)
    return values


def group(pairs):
    return {
        "pairs": len(pairs),
        "faster_at_mean": sum(d["mean_ms_saved"] > 0 for d in pairs),
        "median_paired_delta": {key: median(p[key] for p in pairs) for key in pairs[0]},
    }


def compare(folder, cases, frames, rounds, binaries=None):
    """Omitting binaries only verifies saved logs, CSVs and statistics. Never run saved paths."""
    reports, phases, paired = [], [], []
    summary = {"cases": {}, "files": {}}

    def table(name, records):
        dest = io.StringIO(newline="")
        writer = csv.DictWriter(dest, fieldnames=records[0], lineterminator="\n")
        writer.writeheader()
        writer.writerows(records)
        data = dest.getvalue().encode("utf-8")
        if binaries is not None:
            (folder / name).write_bytes(data)
        elif (folder / name).read_bytes() != data:
            raise ValueError(f"{name} differs from raw samples")
        summary["files"][name] = hashlib.sha256(data).hexdigest()

    for index, case in enumerate(cases):
        pooled = {"A": [], "B": []}
        groups = {"AB": [], "BA": []}
        for repeat in range(1, rounds + 1):
            order = "AB" if (index + repeat) % 2 else "BA"
            pair = {"case": case, "repeat": repeat, "order": order}
            measured = {}
            for build in order:
                name = f"{case}-{repeat:02}-{build}"
                log = folder / (name + ".log")
                if binaries is not None:
                    print(name, order, flush=True)
                    run(binaries[build], case, frames, log)
                raw = log.read_bytes()
                try:
                    adapter, rows = parse(raw.decode("utf-8-sig"), case, frames)
                except ValueError as exc:
                    raise ValueError(f"{log.name}: {exc}") from exc
                if adapter != summary.setdefault("adapter", adapter):
                    raise ValueError(f"Adapter or driver changed at {name}")
                summary["files"][log.name] = hashlib.sha256(raw).hexdigest()
                table(name + ".csv", rows)
                info = dict(pair, build=build, csv=name + ".csv")
                measured[build] = stats(rows)
                reports.append({**info, **measured[build]})
                for kind in sorted({r["phase"] for r in rows}):
                    subset = [r for r in rows if r["phase"] == kind]
                    phases.append({**info, "phase": kind, **stats(subset)})
                pooled[build].extend(rows)
            diff = delta(measured["A"], measured["B"])
            groups[order].append(diff)
            paired.append({**pair, **diff})
        summary["cases"][case] = {
            "pooled_frames": {k: stats(v) for k, v in pooled.items()},
            "by_order": {k: group(v) for k, v in groups.items()},
            "all_pairs": group(groups["AB"] + groups["BA"]),
        }
    table("runs.csv", reports)
    table("phases.csv", phases)
    table("pairs.csv", paired)
    return summary


def verify(folder):
    meta = json.loads((folder / "metrics.json").read_text(encoding="utf-8"))
    hashes = meta["sha256"]
    if (meta["schema"] != "BRUSH1" or meta["warmup"] != 64 or not isinstance(meta["cases"], dict)
            or set(hashes) != {"A", "B"} or set(meta["builds"]) != {"A", "B"}
            or any(not re.fullmatch("[0-9a-f]{64}", hashes[k]) for k in ("A", "B"))
            or meta["self_check"] is not (hashes["A"] == hashes["B"])):
        raise ValueError("Invalid BRUSH1 manifest")
    plan = list(meta["cases"]), meta["frames_per_run"], meta["rounds"]
    validate(*plan)
    for key, value in compare(folder, *plan).items():
        if meta[key] != value:
            raise ValueError(f"{key} differs from recorded samples")
    print("Verified", folder / "metrics.json")


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("old", type=Path, nargs="?", help="A: baseline release libtest executable")
    parser.add_argument("new", type=Path, nargs="?", help="B: candidate release libtest executable")
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--output", type=Path, help="create a new comparison under this directory")
    mode.add_argument("--verify", type=Path, help="recompute a completed run from logs without a GPU")
    parser.add_argument("--rounds", type=int, help="even paired repeats per case (2..32, default 4)")
    parser.add_argument("--frames", type=int, help="64..3584, multiple of 64 after 64 warmup (default 128)")
    parser.add_argument("--cases", nargs="+", choices=CASES, help="default: all nine cases")
    parser.add_argument("--allow-self", action="store_true", help="allow identical binaries for smoke tests")
    args = parser.parse_args(argv)
    if args.verify is not None:
        if args.allow_self or any(v is not None for v in (args.old, args.new, args.rounds,
                                                        args.frames, args.cases)):
            parser.error("--verify takes only a recording directory")
        return verify(args.verify)
    if not args.old or not args.new:
        parser.error("comparison requires both release --lib test executables")
    cases = args.cases or list(CASES)
    frames = args.frames if args.frames is not None else 128
    rounds = args.rounds if args.rounds is not None else 4
    try:
        validate(cases, frames, rounds)
    except ValueError as exc:
        parser.error(str(exc))
    binaries = {"A": args.old.resolve(strict=True), "B": args.new.resolve(strict=True)}
    for binary in binaries.values():
        if not binary.is_file() or binary.stem.lower().replace("_", "-") == "miuix-desktop":
            parser.error("expected a release --lib test executable, not the desktop demo")
    hashes = {k: sha(p) for k, p in binaries.items()}
    same = hashes["A"] == hashes["B"]
    if same and not args.allow_self:
        parser.error("identical binaries, use --allow-self only for smoke tests")
    args.output.mkdir(exist_ok=True, parents=True)
    folder = Path(tempfile.mkdtemp(prefix="pressure-", dir=args.output))
    print("Output", folder.resolve(), flush=True)
    meta = {"schema": "BRUSH1", "sha256": hashes, "builds": {k: str(p) for k, p in binaries.items()},
            "self_check": same, "rounds": rounds, "warmup": 64, "frames_per_run": frames}
    meta.update(compare(folder, cases, frames, rounds, binaries))
    if any(sha(p) != hashes[k] for k, p in binaries.items()):
        raise ValueError("A test executable changed during sampling")
    tmp = folder / "partial.json"
    tmp.write_text(json.dumps(meta, indent=2, ensure_ascii=False, allow_nan=False) + "\n",
                   encoding="utf-8")
    tmp.replace(folder / "metrics.json")
    print("Completed", folder / "metrics.json")


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, KeyError, RuntimeError, TypeError) as exc:
        sys.exit(f"brush_pair: {exc}")
