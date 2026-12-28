# SPDX-License-Identifier: GPL-3.0-only
"""Inspect unmodified, equally sized Compose Desktop and Rust PNG pairs."""
import argparse
import base64
import json
from pathlib import Path

import numpy as np
from PIL import Image

from capture import REVISION, ROUTES, TARGET, digest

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


def region(key, width, height, density):
    # Bounds measured in Compose's 720x1563, 1.75x, small-screen output.
    # Include the rounded corners or divider. Do not warp to match Rust.
    if key not in CASES or key in {"5", "6"} or (width, height, density) != (720, 1563, 1.75):
        return None
    if key == "-docked":
        return (0, 1460, 720, 1563)
    if key == "-original":
        return (42, 1435, 678, 1526)
    return (42, 1431, 678, 1526)


def measure(reference, rust, key, density):
    if reference.shape != rust.shape:
        raise ValueError(f"Different input sizes: {reference.shape}, {rust.shape}")
    h, w, _ = reference.shape
    diff = np.abs(reference - rust)
    crop = region(key, w, h, density)
    scores = {
        "size": [w, h], "mae": float(diff.mean()),
        "percent": float(100 * (diff.max(axis=-1) > 16).mean()),
        "bounds": crop, "nav": None,
    }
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


def load_manifest(directory, engine):
    info = json.loads((directory / "manifest.json").read_text(encoding="utf-8"))
    if not isinstance(info, dict) or not isinstance(info.get("sha256"), dict):
        raise ValueError(f"Malformed capture manifest in {directory}")
    if info.get("engine") != engine or (engine == "compose" and info.get("revision") != REVISION):
        raise ValueError(f"Unexpected engine or version in {directory}")
    cases = ROUTES if is_routes(info) else CASES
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
    for field in ("width", "height", "density", "frame"):
        if compose[field] != rust[field]:
            raise ValueError(f"Different {field}: {compose[field]} vs {rust[field]}")
    w, h, density = (compose[k] for k in ("width", "height", "density"))
    return w / density >= 840 or (w / density >= 600 and h / w < 1.2)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--routes", action="store_true", help="use the secondary pages under target/routes")
    parser.add_argument("--reference", type=Path)
    parser.add_argument("--rust", type=Path)
    parser.add_argument("--html", type=Path)
    parser.add_argument("--json", type=Path)
    args = parser.parse_args(argv)
    default = TARGET / ("routes" if args.routes else "comparison")
    args.reference = args.reference or default / "compose"
    args.rust = args.rust or default / "rust"
    upstream = load_manifest(args.reference, "compose")
    port = load_manifest(args.rust, "rust")
    wide = check_pair(upstream, port)
    routes = is_routes(upstream)
    if args.routes and not routes:
        raise ValueError("--routes requires secondary page captures")
    cases = ROUTES if routes else CASES
    column = max(18, max(map(len, cases)) + len("light") + 1)
    results = []
    print(f"{'Scene':<{column}} Whole RGB MAE    >16%" + ("" if routes else "   Bar RGB MAE"))
    for mode in ("light", "dark"):
        for key, label in cases.items():
            name = mode + key
            a, b = (folder / (name + ".png") for folder in (args.reference, args.rust))
            scores = measure(read(a), read(b), key, port["density"])
            if scores["size"] != [port["width"], port["height"]]:
                raise ValueError(f"Wrong PNG dimensions: {name}")
            row = {"key": key, "label": label, "mode": mode, **scores}
            nav = f"{row['nav']:8.3f}" if row["nav"] is not None else "       -"
            print(f"{name:<{column}} {row['mae']:12.3f} {row['percent']:7.2f}" +
                  ("" if routes else f" {nav:>13}"))
            results.append(row)
    data = {"upstream": REVISION, "rust": port["revision"], "frame": port["frame"],
            "density": port["density"], "wide": wide, "routes": routes, "items": results}
    if args.json:
        args.json.parent.mkdir(exist_ok=True, parents=True)
        args.json.write_text(json.dumps(data, indent=2, ensure_ascii=False), encoding="utf-8")
    if args.html:
        for row in results:
            filename = row["mode"] + row["key"] + ".png"
            row["a"] = embed(args.reference / filename)
            row["b"] = embed(args.rust / filename)
        template = Path(__file__).with_name("desktop.html").read_text(encoding="utf-8-sig")
        args.html.parent.mkdir(exist_ok=True, parents=True)
        args.html.write_text(template.replace("__DATA__", json.dumps(data).replace("<", "\\u003c")),
                             encoding="utf-8")


if __name__ == "__main__":
    main()
