# SPDX-License-Identifier: GPL-3.0-only
"""Compare native PNGs with an upstream checkout. Requires Pillow and NumPy."""
import argparse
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


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("upstream", type=Path)
    parser.add_argument("renders", type=Path)
    args = parser.parse_args()
    print("Mode   Page       Content MAE   >16%     Navigation MAE   >16%")
    pages = ("Home", "Icon", "Color", "TextStyle", "Settings", "Theme", "About")
    for mode in ("light", "dark"):
        for i, page in enumerate(pages):
            ref = load(args.upstream / "assets" / mode / f"{i+1:03}.webp")
            out = load(args.renders / f"{mode}{i}.png")
            # Omit the Android system bars only. The nav rectangle includes corners.
            avg, pct = measure(ref, out, (0, 80, 720, 1530))
            line = f"{mode:<6} {page:<10} {avg:10.2f} {pct:7.2f}"
            if i < 5:
                avg, pct = measure(ref, out, (42, 1418, 678, 1513))
                line += f" {avg:17.2f} {pct:7.2f}"
            print(line)


if __name__ == "__main__":
    main()
