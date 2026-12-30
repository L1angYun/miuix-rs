# SPDX-License-Identifier: GPL-3.0-only
"""Combine two verified touch_fling.py recordings and their replays in one offline viewer."""
import argparse
import json
from pathlib import Path
import re
import sys
from tempfile import TemporaryDirectory

sys.dont_write_bytecode = True
STAGES = {"idle": "初始", "lastmove": "末次移动", "release": "松手", "end": "末帧"}


def require(ok, message):
    if not ok:
        raise ValueError(message)


def once(text, marker, replacement):
    require(text.count(marker) == 1, f"Viewer template changed: {marker}")
    return text.replace(marker, replacement)


def template(folder):
    """Adapt the existing timeline, wipe and diff tools without a second viewer implementation."""
    page = (folder / "desktop.html").read_text("utf-8-sig")
    inspector = (folder / "gesture_timeline.html").read_text("utf-8-sig")
    page = once(page, "<!--GESTURE_TIMELINE-->", inspector)
    page, n = re.subn(r'<div id="gestures"[^>]*>.*?</div>',
                      '<div id="gestures"><span id="g-touch">单指触控</span>'
                      '<span id="touchInfo" aria-live="polite"></span></div>', page, flags=re.S)
    require(n == 1, "Cannot remove the links to separate mouse gesture reports")
    page = once(page, "底栏回放 · ", "首页 · ")
    page = once(page, "选择页面和底栏", "选择单指上滑轨迹")
    page = once(page, "同一组 Kotlin 鼠标事件按帧输入 Rust", "同一条单指触控轨迹按帧输入两端")
    # The source records four PNG pairs per track. Their frame numbers vary by
    # step count and hold, unlike the fixed schedule of the wheel viewer.
    page = once(page, "if(inspectFrame)inspectFrame(item);", """if(inspectFrame)inspectFrame(item);
    for(const shot of payload.items){
      if(shot.mode===mode&&shot.key===key)
        $("stage-"+shot.stage).textContent=shot.stageLabel+" · "+shot.frame;
    }
    const t=payload.touch[mode][key];
    $("touchInfo").textContent=t.distance+" px 上滑 · 移动 "+t.steps+" 帧 · 停留 "+t.pause+
      " 帧 · 第 "+t.releaseFrame+" 帧松手 · 松手后上移 Kotlin / Rust "+
      t.composeCoastPx+" / "+t.rustCoastPx+" px · 最大位移差 "+t.maxAbsErrorPx+" px";
    $("timeline").hidden=true;""")
    # Only display statistics that are actually scored by touch_fling.
    page = once(page, "偏差大于 16 的比例按任一通道超过 16 的像素计。", "")
    page = once(page, '整页偏差大于 16<b>"+item.percent.toFixed(2)+"%',
                '本帧正文位移差（Rust − Kotlin）<b>"+item.deltaVerticalPixels+" px')
    require(not re.search(r'\b(?:href|src)\s*=\s*["\']', page, re.I), "Viewer must be self-contained")
    require(page.count("__DATA__") == 1, "Expected one data slot")
    return page


def reference(f, source, theme):
    manifest = json.loads((source / "manifest.json").read_text("utf8"))
    expected = dict(engine="compose", action="touch-fling", fps=60, size=list(f.SIZE[:2]),
                    density=f.SIZE[2], revision=f.capture.REVISION, harness=f.capture.FINGERPRINT.hexdigest())
    require(all(manifest.get(k) == v for k, v in expected.items()), f"Incompatible probe or size: {source}")
    rows = (source / "cases.tsv").read_text("utf-8-sig").splitlines()
    require(rows and len(rows[0].split("\t")) == 7, f"Missing touch schedules: {source}")
    _, actual, mode, _, _, tail, _ = rows[0].split("\t")
    tail = int(tail)
    require(actual == theme and mode in ("glass", "original", "docked") and 30 <= tail <= 1200,
            f"Wrong theme, bar or frame count: {source}")
    require(f.validate(source, theme, mode, tail) == manifest["sha256"], f"Changed recording: {source}")
    return mode, tail, f.capture.digest(source / "manifest.json")


def replay(f, source, dest, theme, mode, tail, ref):
    info = json.loads((dest / "metrics.json").read_text("utf8"))
    scene = f"{theme}-{mode}-scroll"
    require(info["engine"] == "rust" and info["reference"] == ref and info["scene"] == scene
            and info["revision"] == f.capture.REVISION and info["fps"] == 60
            and re.fullmatch("[0-9a-f]{64}", info["binary"]), f"Unrelated Rust replay: {dest}")
    require(set(info["cases"]) == {row[0] for row in f.CASES}, f"Incomplete tracks: {dest}")
    for name, steps, pause, _ in f.CASES:
        a, b = source / name / "compose", dest / name
        for stage in STAGES:
            image = f"{scene}-{stage}.png"
            require(not (a / image).samefile(b / image), f"Shared PNG: {name}/{image}")
        measured = f.compare_case(a, b, scene, steps, pause, tail)
        require(measured == info["cases"][name], f"Changed timeline, image or metrics: {dest / name}")
    cases = [info["cases"][name] for name, *_ in f.CASES]
    require(info["frames"] == sum(t["frames"] for t in cases)
            and info["matches"] == sum(t["matches"] for t in cases)
            and info["maxAbsErrorPx"] == max(t["maxAbsErrorPx"] for t in cases)
            and info["meanImageMae"] == sum(sum(t["imageMae"][k] for k in STAGES) for t in cases) / (len(cases) * 4),
            f"Inconsistent aggregate scores: {dest}")
    return info


def samples(folder, name, travel):
    # compare_case validates both raw timelines. Use the actual page/position
    # columns and the per-engine displacement relative to its own first sample.
    lines = (folder / "timeline.tsv").read_text("utf-8-sig").splitlines()[1:]
    result = {}
    for line, pixels in zip(lines, travel, strict=True):
        _, frame, page, offset, _ = line.split("\t")
        result[name, int(frame)] = page, float(offset), pixels
    return result


def shots(steps, pause, tail):
    up = 5 + steps + pause
    return dict(zip(STAGES, (3, 4 + steps, up, up + tail), strict=True))


def payload(f, g, roots, specs, reports):
    require(reports["light"]["binary"] == reports["dark"]["binary"], "Mixed Rust binaries")
    items, scenes, stats = [], [], {}
    for theme, (source, dest) in roots.items():
        mode, tail, _ = specs[theme]
        info = reports[theme]
        stats[theme] = {}
        for key, steps, pause, distance in f.CASES:
            track = info["cases"][key]
            name = f"{info['scene']}-{key}"
            ref = samples(source / key / "compose", name, track["compose"])
            actual = samples(dest / key, name, track["rust"])
            rows = list(g.timeline_rows(ref, actual))
            scenes.append(dict(scene=name, mode=theme, key=key, rows=rows))
            up = track["releaseFrame"]
            stats[theme][key] = dict(steps=steps, pause=pause, distance=distance, releaseFrame=up,
                                     composeCoastPx=track["composeCoastPx"], rustCoastPx=track["rustCoastPx"],
                                     maxAbsErrorPx=track["maxAbsErrorPx"])
            for stage, frame in shots(steps, pause, tail).items():
                file = f"{info['scene']}-{stage}.png"
                row = rows[frame-3]
                items.append(dict(**row, name=f"{name}-{stage}", mode=theme, key=key,
                                  label=f"{distance} px · {steps} 帧" + (f" · 停 {pause} 帧" if pause else ""),
                                  gesture="touch", stage=stage, stageLabel=STAGES[stage],
                                  match=row["page"] == row["expected"], positionMatch=row["deltaPixels"] == 0,
                                  mae=track["imageMae"][stage], size=list(f.SIZE[:2]),
                                  a=g.embed(source / key / "compose" / file), b=g.embed(dest / key / file)))
    timeline = g.timeline_summary([r for scene in scenes for r in scene["rows"]])
    overall = dict(timeline)
    overall["mismatchFrames"] = len(overall.pop("mismatches"))
    require(timeline["verticalMatches"] == sum(i["matches"] for i in reports.values()), "Bad frame totals")
    return dict(gesture="touch", actionLabel="单指上滑与惯性滚动 · " + g.CASES["-" + specs["light"][0]],
                density=f.SIZE[2], fps=60,
                upstream=f.capture.REVISION, rust=reports["light"]["binary"], wide=False, items=items,
                references={theme: spec[2] for theme, spec in specs.items()}, touch=stats, timeline=timeline,
                trajectory=dict(overall=overall, failures={}, scenes=scenes))


def write(dest, page, data):
    before, after = page.split("__DATA__")
    dest.parent.mkdir(parents=True, exist_ok=True)
    with TemporaryDirectory(dir=dest.parent) as tmp:
        pending = Path(tmp) / "touch.html"
        with pending.open("w", encoding="utf8", newline="\n") as out:
            out.write(before)
            encoder = json.JSONEncoder(ensure_ascii=True, allow_nan=False, separators=(",", ":"))
            for chunk in encoder.iterencode(data):
                out.write(chunk.replace("<", "\\u003c"))
            out.write(after)
        pending.replace(dest)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repo", type=Path, help="repository root, inferred from target/<reference>")
    parser.add_argument("--light", type=Path, nargs="+", required=True, metavar="DIR")
    parser.add_argument("--dark", type=Path, nargs="+", required=True, metavar="DIR")
    parser.add_argument("--rust", type=Path, help="optional Rust binary to hash, never executed")
    group = parser.add_mutually_exclusive_group(required=True)
    group.add_argument("--check", action="store_true", help="check both Compose recordings only")
    group.add_argument("-o", "--output", type=Path, help="standalone HTML path")
    args = parser.parse_args(argv)
    if args.check and args.rust:
        parser.error("--check does not verify a Rust binary")
    roots = {"light": args.light, "dark": args.dark}
    for theme, dirs in roots.items():
        if len(dirs) != (1 if args.check else 2):
            parser.error(f"--{theme} needs a reference folder" + ("" if args.check else " and a replay folder"))
    tools = (args.repo or args.light[0].resolve().parents[1]) / "tools/compose-reference"
    sys.path.insert(0, str(tools.resolve()))
    import gestures as g
    import touch_fling as f

    page = template(tools)
    specs = {theme: reference(f, dirs[0], theme) for theme, dirs in roots.items()}
    require(specs["light"][:2] == specs["dark"][:2], "Different bars or tail lengths")
    if args.check:
        print(f"Validated {2*len(f.CASES)} Compose tracks. Rust not checked. No HTML written.")
        return
    dest = args.output.resolve()
    require(dest.suffix.lower() == ".html" and not any(dest.is_relative_to(p.resolve())
            for dirs in roots.values() for p in dirs) and not dest.is_relative_to(tools.resolve())
            and (not args.rust or dest != args.rust.resolve()), "Keep HTML separate from all inputs")
    reports = {theme: replay(f, *dirs, theme, *specs[theme]) for theme, dirs in roots.items()}
    if args.rust:
        require(f.capture.digest(args.rust) == reports["light"]["binary"], "Different Rust executable")
    data = payload(f, g, roots, specs, reports)
    write(dest, page, data)
    timeline = data["timeline"]
    print(f"{len(data['items'])} image pairs, {timeline['verticalMatches']}/{timeline['frames']} "
          f"matching vertical positions, peak {timeline['maxAbsDeltaVerticalPixels']} px. {dest}")


if __name__ == "__main__":
    try:
        main()
    except (KeyError, OSError, TypeError, ValueError) as exc:
        raise SystemExit(f"Cannot create touch gallery: {exc}") from exc
