# SPDX-License-Identifier: GPL-3.0-only
"""Measure the Home screenshot with automatic font selection and local MiSans faces."""
import argparse
import os
from pathlib import Path
import subprocess
import tempfile

import numpy as np
from PIL import Image


FACES = ("Normal", "Regular", "Medium", "Demibold", "Semibold")
# All coordinates are in physical pixels, with the upper bound excluded.
REGIONS = {
    "content": (0, 80, 720, 1418),
    "bar": (42, 1418, 678, 1513),
    "labels": (42, 1476, 678, 1506),
    "icons": (42, 1425, 678, 1476),
}


def load(path):
    with Image.open(path) as image:
        if image.size != (720, 1563):
            raise ValueError(f"Expected 720 × 1563 for {path}, got {image.size}")
        return np.asarray(image.convert("RGB"), dtype=np.int16)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("upstream", type=Path)
    parser.add_argument("executable", type=Path)
    parser.add_argument("--fonts", type=Path, default=Path("C:/Windows/Fonts"))
    args = parser.parse_args()
    executable = args.executable.resolve(strict=True)
    references = {
        mode: load(args.upstream / "assets" / mode / "001.webp")
        for mode in ("light", "dark")
    }
    print("Face       Theme  " + "".join(f"{region:>10}" for region in REGIONS))
    target = Path("target").absolute()
    target.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="miuix-fonts-", dir=target) as folder:
        for face in ("Auto", *FACES):
            env = os.environ.copy()
            env.pop("MIUIX_FONT", None)
            if face != "Auto":
                font = args.fonts / f"MiSans-{face}.ttf"
                if not font.is_file():
                    print(f"{face:<10} skipped, missing {font}")
                    continue
                env["MIUIX_FONT"] = str(font.resolve())
            for mode, reference in references.items():
                out = Path(folder) / f"{face}-{mode}.png"
                cmd = [str(executable), "--snapshot", str(out), "--readme", "--page=0"]
                if mode == "dark":
                    cmd.append("--dark")
                result = subprocess.run(
                    cmd, capture_output=True, env=env, timeout=60,
                    creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
                )
                if result.returncode:
                    reason = result.stderr.decode("utf-8", errors="replace")
                    raise RuntimeError(f"{face} {mode} failed ({result.returncode}) {reason}")
                diff = np.abs(reference - load(out))
                values = [diff[t:b, l:r].mean() for l, t, r, b in REGIONS.values()]
                print(f"{face:<10} {mode:<6} " + "".join(f"{v:10.2f}" for v in values))


if __name__ == "__main__":
    main()
