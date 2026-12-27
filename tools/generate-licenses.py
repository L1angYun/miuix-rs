# SPDX-License-Identifier: GPL-3.0-only
"""Refresh the desktop license list on Windows x64 after changing Cargo.lock.

Run manually with Python 3.11+ and an already populated Cargo cache. Use
--check to compare against the checked-in snapshot without writing it.
This script is not part of the application build.
"""

import argparse
from collections import defaultdict
import json
from pathlib import Path
import subprocess
import tomllib


ROOT = Path(__file__).resolve().parents[1]
OUTPUT = ROOT / "desktop/src/settings/licenses/windows.tsv"
TOOLCHAIN = "+nightly-2026-11-03"
TARGET = "x86_64-pc-windows-msvc"
REGISTRY = "registry+https://github.com/rust-lang/crates.io-index"


def cargo(command, *args):
    return json.loads(subprocess.check_output(
        ["cargo", TOOLCHAIN, command, "--locked", "--offline", *args], cwd=ROOT
    ))


def snapshot():
    version = subprocess.check_output(["rustc", TOOLCHAIN, "-vV"], cwd=ROOT, text=True)
    if f"host: {TARGET}" not in version.splitlines():
        raise SystemExit(f"Regenerate on {TARGET} to resolve the correct build dependencies")
    metadata = cargo("metadata", "--format-version", "1", "--filter-platform", TARGET)
    packages = {p["id"]: p for p in metadata["packages"]}
    with (ROOT / "Cargo.lock").open("rb") as lock:
        locked = {(p["name"], p["version"], p.get("source"))
                  for p in tomllib.load(lock)["package"]}

    # --unit-graph prints Cargo's plan without compiling or running build scripts.
    # Metadata alone can merge host and target features, including unused edges.
    plan = cargo("build", "-Z", "unstable-options", "--unit-graph",
                 "--target", TARGET, "-p", "miuix-desktop")
    if plan["version"] != 1:
        raise SystemExit("Unexpected Cargo unit graph version")
    roles = defaultdict(set)
    for unit in plan["units"]:
        key = unit["pkg_id"]
        # A library with its own build.rs is still a normal dependency. Its
        # build dependencies and procedural macros have separate host units.
        if key in metadata["workspace_members"] or "custom-build" in unit["target"]["kind"]:
            continue
        roles[key].add({TARGET: "normal", None: "build"}[unit["platform"]])

    rows = []
    for key, uses in roles.items():
        package = packages[key]
        name, version = package["name"], package["version"]
        if (name, version, REGISTRY) not in locked or package["source"] != REGISTRY:
            raise SystemExit(f"Review source and link for {name} {version}")
        # Preserve Cargo's exact declaration including legacy slash syntax.
        license = package["license"]
        if not license or any(c in license for c in "\t\r\n"):
            raise SystemExit(f"Review license declaration for {name} {version}")
        role = "both" if len(uses) == 2 else next(iter(uses))
        rows.append((role, name, version, license))
    rows.sort(key=lambda r: (("normal", "both", "build").index(r[0]), r[1].casefold(), r[2]))
    return "".join("\t".join(row) + "\n" for row in rows)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    data = snapshot()
    if args.check:
        if OUTPUT.read_text(encoding="utf-8") != data:
            raise SystemExit("Outdated license list. Run python tools/generate-licenses.py")
    else:
        OUTPUT.parent.mkdir(exist_ok=True)
        OUTPUT.write_text(data, encoding="utf-8", newline="\n")
    print(f"{data.count(chr(10))} packages for {TARGET}")
