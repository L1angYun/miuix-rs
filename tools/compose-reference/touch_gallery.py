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
PATH_LABELS = {"brake": "上滑急刹", "turn": "减速折返", "edge": "加速折返",
               "catch": "再次按住", "redrag": "再次下拖"}


def require(ok, message):
    if not ok:
        raise ValueError(message)


def schedules(f, paths):
    if not paths:
        return f.CASES
    cases = tuple(f.path_cases())
    require([name for name, *_ in cases] == list(PATH_LABELS), "Unexpected supplemental touch paths")
    return cases


def once(text, marker, replacement):
    require(text.count(marker) == 1, f"Viewer template changed: {marker}")
    return text.replace(marker, replacement)


def template(folder, paths=False):
    """Adapt the existing timeline, wipe and diff tools without a second viewer implementation."""
    page = (folder / "desktop.html").read_text("utf-8-sig")
    inspector = (folder / "gesture_timeline.html").read_text("utf-8-sig")
    page = once(page, "<!--GESTURE_TIMELINE-->", inspector)
    page, n = re.subn(r'<div id="gestures"[^>]*>.*?</div>',
                      '<div id="gestures"><span id="g-touch">单指触控</span>'
                      '<span id="touchInfo" aria-live="polite"></span></div>', page, flags=re.S)
    require(n == 1, "Cannot remove the links to separate mouse gesture reports")
    page = once(page, "底栏回放 · ", "首页 · ")
    page = once(page, "选择页面和底栏", "选择补充手势" if paths else "选择单指上滑轨迹")
    page = once(page, "同一组 Kotlin 鼠标事件按帧输入 Rust", "同一条单指触控轨迹按帧输入两端")
    # The source records four PNG pairs per track. Their frame numbers vary by
    # step count and hold, unlike the fixed schedule of the wheel viewer.
    info = """$("touchInfo").textContent=t.distance+" px 上滑 · 移动 "+t.steps+" 帧 · 停留 "+t.pause+
      " 帧 · 第 "+t.releaseFrame+" 帧松手 · 松手后上移 Kotlin / Rust "+
      t.composeCoastPx+" / "+t.rustCoastPx+" px · 最大位移差 "+t.maxAbsErrorPx+" px";"""
    if paths:
        page = once(page, "单指触控</span>", "补充手势</span>")
        page = once(page, "全部动作 ", "首轮对照 · 两种主题 ")
        info = """$("touchInfo").textContent=t.contacts+" · 最后松手至末帧的正文净上移 Kotlin / Rust "+
      t.composeCoastPx+" / "+t.rustCoastPx+" px · 最大位移差 "+t.maxAbsErrorPx+" px · "+
      (t.firstMismatch===null?"逐帧一致":"第 "+t.firstMismatch+" 帧首次出现差异")+
      " · 种子清单 SHA-256 "+payload.seeds[mode].slice(0,12);
    $("touchInfo").title=payload.seeds[mode];"""
    page = once(page, "if(inspectFrame)inspectFrame(item);", """if(inspectFrame)inspectFrame(item);
    for(const shot of payload.items){
      if(shot.mode===mode&&shot.key===key)
        $("stage-"+shot.stage).textContent=shot.stageLabel+" · "+shot.frame;
    }
    const t=payload.touch[mode][key];
    """ + info + """
    $("timeline").hidden=true;""")
    # Only display statistics that are actually scored by touch_fling.
    page = once(page, "偏差大于 16 的比例按任一通道超过 16 的像素计。", "")
    page = once(page, '整页偏差大于 16<b>"+item.percent.toFixed(2)+"%',
                '本帧正文位移差（Rust − Kotlin）<b>"+item.deltaVerticalPixels+" px')
    require(not re.search(r'\b(?:href|src)\s*=\s*["\']', page, re.I), "Viewer must be self-contained")
    require(page.count("__DATA__") == 1, "Expected one data slot")
    return page


def reference(f, source, theme, paths=False):
    manifest, actual, mode, tail, extended = f.reference(source)
    require(actual == theme, f"Wrong theme: {source}")
    require(extended == paths, f"Recording type does not match --paths setting: {source}")
    spec = mode, tail, f.capture.digest(source / "manifest.json")
    if not paths:
        return spec
    seed = manifest.get("seed")
    require(isinstance(seed, str) and re.fullmatch("[0-9a-f]{64}", seed), f"Invalid seed: {source}")
    return (*spec, seed)


def replay(f, source, dest, theme, mode, tail, ref, seed=None):
    info = json.loads((dest / "metrics.json").read_text("utf8"))
    scene = f"{theme}-{mode}-scroll"
    require(info["engine"] == "rust" and info["reference"] == ref and info["scene"] == scene
            and info["revision"] == f.capture.REVISION and info["fps"] == 60
            and re.fullmatch("[0-9a-f]{64}", info["binary"]), f"Unrelated Rust replay: {dest}")
    expected = schedules(f, seed is not None)
    require(set(info["cases"]) == {row[0] for row in expected}, f"Incomplete tracks: {dest}")
    for name, steps, pause, _ in expected:
        a, b = source / name / "compose", dest / name
        for stage in STAGES:
            image = f"{scene}-{stage}.png"
            require(not (a / image).samefile(b / image), f"Shared PNG: {name}/{image}")
        measured = f.compare_case(a, b, scene, steps, pause, tail)
        require(measured == info["cases"][name], f"Changed timeline, image or metrics: {dest / name}")
    cases = [info["cases"][name] for name, *_ in expected]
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


def payload(f, g, roots, specs, reports, paths=False):
    require(reports["light"]["binary"] == reports["dark"]["binary"], "Mixed Rust binaries")
    items, scenes, stats = [], [], {}
    for theme, (source, dest) in roots.items():
        mode, tail = specs[theme][:2]
        info = reports[theme]
        stats[theme] = {}
        for key, steps, pause, distance in schedules(f, paths):
            track = info["cases"][key]
            name = f"{info['scene']}-{key}"
            ref = samples(source / key / "compose", name, track["compose"])
            actual = samples(dest / key, name, track["rust"])
            rows = list(g.timeline_rows(ref, actual))
            scenes.append(dict(scene=name, mode=theme, key=key, rows=rows))
            up = track["releaseFrame"]
            if paths:
                label = f"{PATH_LABELS[key]} · {key}"
                # For catch and redrag the linear schedule columns include a second contact.
                contacts = {"Press": "按下", "Release": "松手"}
                events = " → ".join(f"第 {i} 帧{contacts[k]}" for i, k, _ in f.PATHS[key] if k in contacts)
                first = next((r["frame"] for r in rows if r["deltaVerticalPixels"]), None)
                details = dict(contacts=events, firstMismatch=first)
            else:
                label = f"{distance} px · {steps} 帧" + (f" · 停 {pause} 帧" if pause else "")
                details = dict(steps=steps, pause=pause, distance=distance)
            stats[theme][key] = dict(**details, releaseFrame=up, composeCoastPx=track["composeCoastPx"],
                                     rustCoastPx=track["rustCoastPx"], maxAbsErrorPx=track["maxAbsErrorPx"])
            for stage, frame in shots(steps, pause, tail).items():
                file = f"{info['scene']}-{stage}.png"
                row = rows[frame-3]
                items.append(dict(**row, name=f"{name}-{stage}", mode=theme, key=key, label=label,
                                  gesture="touch", stage=stage, stageLabel=STAGES[stage],
                                  match=row["page"] == row["expected"], positionMatch=row["deltaPixels"] == 0,
                                  mae=track["imageMae"][stage], size=list(f.SIZE[:2]),
                                  a=g.embed(source / key / "compose" / file), b=g.embed(dest / key / file)))
    timeline = g.timeline_summary([r for scene in scenes for r in scene["rows"]])
    overall = dict(timeline)
    overall["mismatchFrames"] = len(overall.pop("mismatches"))
    require(timeline["verticalMatches"] == sum(i["matches"] for i in reports.values()), "Bad frame totals")
    title = "补充手势" if paths else "单指上滑与惯性滚动"
    data = dict(gesture="touch", actionLabel=title + " · " + g.CASES["-" + specs["light"][0]],
                density=f.SIZE[2], fps=60,
                upstream=f.capture.REVISION, rust=reports["light"]["binary"], wide=False, items=items,
                references={theme: spec[2] for theme, spec in specs.items()}, touch=stats, timeline=timeline,
                trajectory=dict(overall=overall, failures={}, scenes=scenes))
    if paths:
        data["seeds"] = {theme: spec[3] for theme, spec in specs.items()}
    return data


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
    parser.add_argument("--paths", action="store_true", help="show the five --paths-from tracks in a separate page")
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

    page = template(tools, args.paths)
    specs = {theme: reference(f, dirs[0], theme, args.paths) for theme, dirs in roots.items()}
    require(specs["light"][:2] == specs["dark"][:2], "Different bars or tail lengths")
    if args.check:
        print(f"Validated {2*len(schedules(f, args.paths))} Compose tracks. Rust not checked. No HTML written.")
        return
    dest = args.output.resolve()
    require(dest.suffix.lower() == ".html" and not any(dest.is_relative_to(p.resolve())
            for dirs in roots.values() for p in dirs) and not dest.is_relative_to(tools.resolve())
            and (not args.rust or dest != args.rust.resolve()), "Keep HTML separate from all inputs")
    reports = {theme: replay(f, *dirs, theme, *specs[theme]) for theme, dirs in roots.items()}
    if args.rust:
        require(f.capture.digest(args.rust) == reports["light"]["binary"], "Different Rust executable")
    data = payload(f, g, roots, specs, reports, args.paths)
    write(dest, page, data)
    timeline = data["timeline"]
    print(f"{len(data['items'])} image pairs, {timeline['verticalMatches']}/{timeline['frames']} "
          f"matching vertical positions, peak {timeline['maxAbsDeltaVerticalPixels']} px. {dest}")


if __name__ == "__main__":
    try:
        main()
    except (KeyError, OSError, TypeError, ValueError) as exc:
        raise SystemExit(f"Cannot create touch gallery: {exc}") from exc
