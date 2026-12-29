# SPDX-License-Identifier: GPL-3.0-only
"""Inspect unmodified, equally sized Compose Desktop and Rust PNG pairs."""
import argparse
import base64
import json
from pathlib import Path

import numpy as np
from PIL import Image

from capture import (RAILS, REVISION, ROUTES, TARGET, capture_folder, capture_keys, digest,
                     validate_rail, wide_layout)
from diff_regions import locate, with_region_panel

CASES = {
    "-glass": "玻璃悬浮栏",
    "-original": "普通悬浮栏",
    "-docked": "贴底导航栏",
    "1": "图标",
    "2": "色彩",
    "3": "文字样式",
    "4": "设置",
    "5": "主题设置",
    "6": "关于",
}


def read(path):
    with Image.open(path) as image:
        if image.format != "PNG":
            raise ValueError(f"Expected a PNG image at {path}")
        return np.asarray(image.convert("RGB"), dtype=np.int16)


def embed(path):
    return "data:image/png;base64," + base64.b64encode(path.read_bytes()).decode("ascii")


def expanded_rail(width, density):
    return width / density >= 1200  # AdaptiveUtils.shouldExpandNavigationRail


def region(key, width, height, density, rail="glass"):
    if rail == "original" and wide_layout(width, height, density):
        # AppContent places the persistent rail before the page, even for
        # secondary routes. NavigationRailDefaults uses 80 / 240 dp.
        dp = 240 if expanded_rail(width, density) else 80
        return (0, 0, int(dp * density + .5), height)
    # Bounds measured in Compose's 720x1563, 1.75x, small-screen output.
    # Include the rounded corners or divider. Do not warp to match Rust.
    if key not in CASES or key in {"5", "6"} or (width, height, density) != (720, 1563, 1.75):
        return None
    if key == "-docked":
        return (0, 1460, 720, 1563)
    if key == "-original":
        return (42, 1435, 678, 1526)
    return (42, 1431, 678, 1526)


def measure(reference, rust, key, density, rail="glass", *, localize=False):
    if reference.shape != rust.shape:
        raise ValueError(f"Different input sizes: {reference.shape}, {rust.shape}")
    if reference.ndim != 3 or reference.shape[2] != 3 or not reference.size:
        raise ValueError(f"Expected a nonempty RGB pair, got {reference.shape}")
    h, w, _ = reference.shape
    # Widen before subtraction, even for callers supplying uint8 arrays.
    diff = np.subtract(reference, rust, dtype=np.int16)
    np.abs(diff, out=diff)
    peak = np.maximum(diff[..., 0], diff[..., 1])
    np.maximum(peak, diff[..., 2], out=peak)
    over = peak > 16
    crop = region(key, w, h, density, rail)
    scores = {"size": [w, h], "bounds": crop, "nav": None}
    if localize:
        scores["mae"], scores["difference"] = locate(diff, peak, over)
        scores["percent"] = scores["difference"]["percent"]
    else:
        scores["mae"] = float(diff.mean())
        scores["percent"] = 100 * (int(np.count_nonzero(over)) / (w * h))
    if crop:
        x, y, right, bottom = crop
        scores["nav"] = float(diff[y:bottom, x:right].mean())
    return scores


def is_routes(info):
    # Before route capture was added, manifests described the main pages only.
    routes = info.get("routes", False)
    if not isinstance(routes, bool):
        raise ValueError("Expected a boolean routes flag")
    return routes


def is_details(info):
    details = info.get("details", False)
    if not isinstance(details, bool) or (details and is_routes(info)):
        raise ValueError("Expected a boolean details flag separate from routes")
    return details


def rail_style(info):
    # Legacy captures used AppState's glass default. The old "-original"
    # image suffix selected a bottom bar, never a navigation rail.
    rail = info.get("rail", "glass")
    validate_rail(rail, (info["width"], info["height"], info["density"]))
    return rail


def load_manifest(directory, engine):
    info = json.loads((directory / "manifest.json").read_text(encoding="utf-8"))
    if not isinstance(info, dict) or not isinstance(info.get("sha256"), dict):
        raise ValueError(f"Malformed capture manifest in {directory}")
    if info.get("engine") != engine or (engine == "compose" and info.get("revision") != REVISION):
        raise ValueError(f"Unexpected engine or version in {directory}")
    cases = capture_keys(is_routes(info), rail_style(info), is_details(info))
    expected = {mode + key + ".png" for mode in ("light", "dark") for key in cases}
    different = expected ^ info["sha256"].keys()
    if different:
        raise ValueError(f"Missing or unexpected manifest entries in {directory}: {sorted(different)}")
    for name, checksum in info["sha256"].items():
        path = directory / name
        if not path.is_file() or checksum != digest(path):
            raise ValueError(f"Capture has changed: {path}")
    return info


def check_pair(compose, rust):
    if is_routes(compose) != is_routes(rust):
        raise ValueError("Different routes flags: cannot compare secondary pages with main pages")
    if is_details(compose) != is_details(rust):
        raise ValueError("Different details flags: cannot compare distinct page sets")
    for field in ("width", "height", "density", "frame"):
        if compose[field] != rust[field]:
            raise ValueError(f"Different {field}: {compose[field]} vs {rust[field]}")
    if rail_style(compose) != rail_style(rust):
        raise ValueError("Different rail styles: cannot compare glass and original navigation rails")
    w, h, density = (compose[k] for k in ("width", "height", "density"))
    return wide_layout(w, h, density)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    group = parser.add_mutually_exclusive_group()
    group.add_argument("--routes", action="store_true", help="use the secondary pages under target/routes")
    group.add_argument("--details", action="store_true", help="use the pages under target/details")
    parser.add_argument("--rail", choices=RAILS, help="require captures of this navigation rail style")
    parser.add_argument("--reference", type=Path)
    parser.add_argument("--rust", type=Path)
    parser.add_argument("--html", type=Path)
    parser.add_argument("--json", type=Path)
    args = parser.parse_args(argv)
    default = TARGET / capture_folder(args.routes, args.rail, args.details)
    args.reference = args.reference or default / "compose"
    args.rust = args.rust or default / "rust"
    upstream = load_manifest(args.reference, "compose")
    port = load_manifest(args.rust, "rust")
    wide = check_pair(upstream, port)
    routes = is_routes(upstream)
    rail = rail_style(upstream)
    if args.rail and args.rail != rail:
        raise ValueError(f"--rail={args.rail} requested, captures use --rail={rail}")
    if args.routes and not routes:
        raise ValueError("--routes requires secondary page captures")
    details = is_details(upstream)
    if args.details and not details:
        raise ValueError("--details requires detail page captures")
    if details:
        cases = {"-ExpansionDetail": "组件展开详情", "-License": "第三方许可"}
    elif routes:
        cases = ROUTES
    elif rail == "original":
        cases = {key: "首页" if key == "-home" else CASES[key] for key in capture_keys(False, rail)}
    else:
        cases = CASES
    nav_label = "Rail" if rail == "original" else ("" if routes or details or wide else "Bar")
    column = max(18, max(map(len, cases)) + len("light") + 1)
    results = []
    print(f"{'Scene':<{column}} Whole RGB MAE    >16%" + (f"   {nav_label} RGB MAE" if nav_label else "") +
          "    Changed%   Peak (x,y)   Worst region [left,top,right,bottom)")
    for mode in ("light", "dark"):
        for key, label in cases.items():
            name = mode + key
            a, b = (folder / (name + ".png") for folder in (args.reference, args.rust))
            scores = measure(read(a), read(b), key, port["density"], rail, localize=True)
            if scores["size"] != [port["width"], port["height"]]:
                raise ValueError(f"Wrong PNG dimensions: {name}")
            row = {"key": key, "label": label, "mode": mode, **scores}
            nav = f"{row['nav']:8.3f}" if row["nav"] is not None else "       -"
            diff = row["difference"]
            peak = f"{diff['maxDelta']} {tuple(diff['maxAt'])}" if diff["maxAt"] else "-"
            worst = diff["regions"][0] if diff["regions"] else None
            area = f"[{','.join(map(str, worst['bounds']))}) MAE {worst['mae']:.3f}" if worst else "-"
            print(f"{name:<{column}} {row['mae']:12.3f} {row['percent']:7.2f}" +
                  (f" {nav:>13}" if nav_label else "") +
                  f" {diff['changedPercent']:10.2f}   {peak:<16} {area}")
            results.append(row)
    data = {"upstream": REVISION, "rust": port["revision"], "frame": port["frame"],
            "density": port["density"], "wide": wide, "routes": routes, "details": details, "rail": rail,
            "railExpanded": expanded_rail(port["width"], port["density"]), "items": results}
    if args.json:
        args.json.parent.mkdir(exist_ok=True, parents=True)
        args.json.write_text(json.dumps(data, indent=2, ensure_ascii=False), encoding="utf-8")
    if args.html:
        for row in results:
            filename = row["mode"] + row["key"] + ".png"
            row["a"] = embed(args.reference / filename)
            row["b"] = embed(args.rust / filename)
        template = with_region_panel(Path(__file__).with_name("desktop.html").read_text(encoding="utf-8-sig"))
        args.html.parent.mkdir(exist_ok=True, parents=True)
        args.html.write_text(template.replace("__DATA__", json.dumps(data).replace("<", "\\u003c")),
                             encoding="utf-8")


if __name__ == "__main__":
    main()
