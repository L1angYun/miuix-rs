# SPDX-License-Identifier: GPL-3.0-only
"""Build both Rust snippets in docs/MATERIALS.md as independent library users.

Run python tools/test-materials.py. No graphics adapter or window is required.
"""

import json
from pathlib import Path
import re
import shutil
import subprocess
import tempfile


ROOT = Path(__file__).resolve().parents[1]
GUIDE = ROOT / "docs/MATERIALS.md"


def swatch_inputs(directory):
    # Preserve the example's stdout bytes even on older Windows shells.
    command = ["cargo", "run", "--locked", "--quiet", "-p", "miuix",
               "--example", "material_wgsl"]
    shader = subprocess.check_output(command, cwd=ROOT)
    profile = subprocess.check_output([*command, "--", "--profile"], cwd=ROOT)
    if not shader.strip() or len(profile) != 96:
        raise SystemExit("Expected WGSL source and a 96-byte profile from material_wgsl")
    (directory / "swatch.wgsl").write_bytes(shader)
    (directory / "profile.bin").write_bytes(profile)


def main():
    text = GUIDE.read_text(encoding="utf-8")
    blocks = re.findall(r"^```rust[ \t]*\n(.*?)^```[ \t]*$", text, re.MULTILINE | re.DOTALL)
    names = ("panel", "draw_swatch")
    if len(blocks) != len(names):
        raise SystemExit(f"{GUIDE}: expected two Rust blocks, found {len(blocks)}")

    metadata = subprocess.check_output(
        ["cargo", "metadata", "--locked", "--no-deps", "--format-version", "1"], cwd=ROOT
    )
    target = Path(json.loads(metadata)["target_directory"])
    target.mkdir(parents=True, exist_ok=True)
    root = json.dumps(ROOT.as_posix(), ensure_ascii=False)
    for name, source in zip(names, blocks):
        if f"pub fn {name}(" not in source:
            raise SystemExit(f"{GUIDE}: missing public function {name}")
        with tempfile.TemporaryDirectory(prefix=f"materials-{name}-", dir=target) as tmp:
            directory = Path(tmp)
            manifest = directory / "Cargo.toml"
            (directory / "lib.rs").write_text(source, encoding="utf-8")
            # Cargo adds this consumer and prunes unused packages in the copy.
            shutil.copyfile(ROOT / "Cargo.lock", directory / "Cargo.lock")
            package = f"""[workspace]
[package]
name = "miuix-materials-{name}"
version = "0.0.0"
edition = "2024"
publish = false
[profile.dev]
debug = 0
[lib]
path = "lib.rs"
[dependencies]
miuix = {{ path = {root} }}
"""
            if name == "draw_swatch":
                package += 'wgpu = "25"\n'
                swatch_inputs(directory)
            manifest.write_text(package, encoding="utf-8")
            subprocess.run(
                ["cargo", "build", "--lib", "--manifest-path", manifest, "--target-dir", target],
                cwd=ROOT, check=True,
            )


if __name__ == "__main__":
    main()
