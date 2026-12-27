# SPDX-License-Identifier: GPL-3.0-only
"""Compare native PNGs with an upstream checkout. Requires Pillow and NumPy."""
import argparse
import base64
import json
import subprocess
from pathlib import Path

import numpy as np
from PIL import Image


def measure(reference, rendered, region):
    x1, y1, x2, y2 = region
    diff = np.abs(reference[y1:y2, x1:x2] - rendered[y1:y2, x1:x2])
    return float(diff.mean()), float((diff.max(axis=2) > 16).mean()) * 100


def load(path):
    with Image.open(path) as image:
        if image.size != (720, 1563):
            raise ValueError(f"Unexpected size {image.size} for {path}")
        return np.asarray(image.convert("RGB"), dtype=np.int16)


def embedded(path):
    data = base64.b64encode(path.read_bytes()).decode("ascii")
    return f"data:image/{path.suffix[1:]};base64,{data}"


def revision(path, name, repo):
    try:
        sha = subprocess.check_output(
            ["git", "-C", str(path), "rev-parse", "--verify", "HEAD"],
            text=True, stderr=subprocess.DEVNULL,
        ).strip()
    except (OSError, subprocess.CalledProcessError):
        return name
    return f'<a href="https://github.com/{repo}/tree/{sha}">{name} {sha[:7]}</a>'


def report(upstream, items, target):
    template = Path(__file__).with_name("compare.html").read_text(encoding="utf-8-sig")
    refs = [
        revision(upstream, "上游", "compose-miuix-ui/miuix"),
        revision(Path(__file__).resolve().parent, "Rust", "L1angYun/miuix-rs"),
    ]
    html = template.replace("__REVISIONS__", "　".join(refs))
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_text(html.replace("__DATA__", json.dumps(items)), encoding="utf-8")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("upstream", type=Path)
    parser.add_argument("renders", type=Path)
    parser.add_argument("--switched", type=Path, help="optional --switch-theme captures")
    parser.add_argument("--html", type=Path, help="write self-contained interactive comparison")
    args = parser.parse_args()
    pages = ("Home", "Icon", "Color", "TextStyle", "Settings", "Theme", "About")
    items = [{} for _ in range(2 * len(pages))]
    for kind, root in (("cold", args.renders), ("switched", args.switched)):
        if root is None:
            continue
        if args.switched:
            print(kind)
        print("Mode   Page       Content MAE   >16%     Navigation MAE   >16%")
        for offset, mode in enumerate(("light", "dark")):
            for i, page in enumerate(pages):
                ref_path = args.upstream / "assets" / mode / f"{i+1:03}.webp"
                png = root / f"{mode}{i}.png"
                ref, out = load(ref_path), load(png)
                # Omit Android system bars only. The nav region includes corners.
                avg, pct = measure(ref, out, (0, 80, 720, 1530))
                line = f"{mode:<6} {page:<10} {avg:10.2f} {pct:7.2f}"
                shot = {"body": f"{avg:.2f}", "nav": ""}
                if i < 5:
                    avg, pct = measure(ref, out, (42, 1418, 678, 1513))
                    line += f" {avg:17.2f} {pct:7.2f}"
                    shot["nav"] = f"{avg:.2f}"
                print(line)
                if args.html:
                    item = items[offset * len(pages) + i]
                    if kind == "cold":
                        item["up"] = embedded(ref_path)
                    item[kind] = {**shot, "local": embedded(png)}
    if args.html:
        report(args.upstream, items, args.html)


if __name__ == "__main__":
    main()
