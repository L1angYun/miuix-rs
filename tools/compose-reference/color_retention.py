# SPDX-License-Identifier: GPL-3.0-only
"""Run only ColorRetention on Compose Desktop (Windows x64).

python -B -X utf8 tools/compose-reference/color_retention.py --source ../miuix-upstream --offline
python -B -X utf8 tools/compose-reference/color_retention.py --reuse
"""
import argparse
import hashlib
import os
from pathlib import Path
import re
import subprocess

import capture


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--source", type=Path, help="pinned upstream checkout for the dedicated build")
    mode.add_argument("--reuse", action="store_true", help="run the existing probe without Gradle")
    parser.add_argument("--gradle", type=Path, help="local Gradle executable instead of the wrapper")
    parser.add_argument("--offline", action="store_true", help="use cached Gradle dependencies")
    args = parser.parse_args(argv)

    # Keep the regular checkout, runtime arguments, fingerprint and screenshots untouched.
    probe = (capture.HERE / "ColorRetention.kt").read_bytes()
    key = hashlib.sha256(capture.FINGERPRINT.digest() + probe).hexdigest()[:12]
    build = capture.TARGET / f"color-retention-{capture.REVISION[:8]}-{key}"
    app = build / "example/shared"
    extra = app / "src/desktopMain/kotlin/ColorRetention.kt"
    runtime = app / "color-retention.args"
    if not build.exists():
        if args.reuse:
            parser.error("No matching probe build. Run with --source first.")
        capture.prepare(args.source.resolve(), build)
        extra.write_bytes(probe)
    capture.check_prepared(build)
    if extra.read_bytes() != probe:
        raise ValueError(f"Modified probe source in {build}")

    if not args.reuse:
        capture.compile_reference(build, args.gradle.resolve() if args.gradle else None, args.offline)
    lines = (app / "reference.args").read_text(encoding="utf-8-sig").splitlines()
    if lines[-1:] != ["DesktopReferenceKt"]:
        raise ValueError("Unexpected reference entry point")
    runtime.write_text("\n".join([*lines[:-1], "ColorRetention"]) + "\n", encoding="utf-8")
    java = Path(os.environ["JAVA_HOME"]) / "bin/java.exe" if "JAVA_HOME" in os.environ else "java"
    result = subprocess.run(
        [java, "-XX:ActiveProcessorCount=2", "-Xmx2700m", "@" + runtime.name],
        cwd=app, stdout=subprocess.PIPE, text=True, encoding="utf-8", errors="replace",
        check=True, creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
    )
    print(result.stdout, end="")
    samples = re.findall(r"^coldDark=(true|false) frame=(\d+) darkCard=(\d+) lightError=(\d+) darkError=(\d+)$",
                         result.stdout, re.MULTILINE)
    expected = [(cold, frame) for cold in ("true", "false") for frame in (3, 11, 24)]
    if [(cold, int(frame)) for cold, frame, *_ in samples] != expected:
        raise ValueError("Missing or unexpected ColorRetention samples")
    for cold, frame, card, light, dark in samples:
        deep = cold == "true" or frame == "24"
        if (int(card) > 2000, int(light) > 2000, int(dark) > 2000) != (
                cold == "true" or frame != "3", not deep, deep):
            raise ValueError(f"Unexpected swatches at coldDark={cold} frame={frame}")


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, subprocess.CalledProcessError) as exc:
        raise SystemExit(f"Color retention check failed: {exc}") from exc
