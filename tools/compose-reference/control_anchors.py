# SPDX-License-Identifier: GPL-3.0-only
"""Check color, ordinary preference and secure field anchors in a separate Compose Desktop build.

python -B -X utf8 tools/compose-reference/control_anchors.py --source ../miuix-upstream --offline
python -B -X utf8 tools/compose-reference/control_anchors.py --reuse

ANCHOR columns are theme, route, frame, label and physical left/top/right/bottom at 720 x 1563 @ 1.75.
"""
import argparse
import hashlib
import os
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory

import capture
import controls


def traces():
    def case(name):
        result, = (c for c in (*controls.CASES, *controls.BOUNDARIES) if c.name == name)
        return result

    # The standard Kotlin runner validates the existing disabled and editable targets.
    # The diagnostic also replays the exact glass launch and hue drag in its own scenes.
    files, _, _ = controls.batch([case("preference-field"), case("preference-disabled")])
    extra, _, _ = controls.batch([case("glass-dialog"), case("color-hue")])
    extra.pop("scenes.tsv")
    return files | extra


def run_diagnostic(*command, cwd):
    # Windows GUI parents can leave the nested JVM with invalid inherited handles.
    # Give it real pipes and preserve the diagnostic bytes for anchor_replay.
    result = subprocess.run(list(map(str, command)), cwd=cwd, capture_output=True,
                            creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
    sys.stdout.buffer.write(result.stdout)
    sys.stderr.buffer.write(result.stderr)
    result.check_returncode()


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--source", type=Path)
    mode.add_argument("--reuse", action="store_true")
    parser.add_argument("--gradle", type=Path)
    parser.add_argument("--offline", action="store_true")
    args = parser.parse_args(argv)

    probe = capture.HERE / "ControlAnchors.kt"
    code = probe.read_bytes()
    key = hashlib.sha256(capture.FINGERPRINT.digest() + code).hexdigest()[:12]
    build = capture.TARGET / f"control-anchors-{capture.REVISION[:8]}-{key}"
    app = build / "example/shared"
    extra = app / "src/desktopMain/kotlin" / probe.name
    if not build.exists():
        if args.reuse:
            parser.error("No matching probe build. Run with --source first.")
        capture.prepare(args.source.resolve(), build)
        extra.write_bytes(code)
    capture.check_prepared(build)
    if extra.read_bytes() != code:
        raise ValueError("Modified control anchor probe")
    if not args.reuse:
        capture.compile_reference(build, args.gradle.resolve() if args.gradle else None, args.offline)
    lines = (app / "gestures.args").read_text(encoding="utf-8-sig").splitlines()
    if lines[-1:] != ["GestureProbeKt"]:
        raise ValueError("Unexpected gesture entry point")
    java = Path(os.environ["JAVA_HOME"]) / "bin/java.exe" if "JAVA_HOME" in os.environ else "java"
    with TemporaryDirectory() as tmp:
        folder = Path(tmp).resolve()
        runtime = folder / "anchors.args"
        runtime.write_text("\n".join([*lines[:-1], probe.stem]) + "\n", encoding="utf8")
        for name, trace in traces().items():
            (folder / name).write_bytes(trace.encode("utf8"))
        run_diagnostic(java, "@" + str(runtime), folder, cwd=app)


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, subprocess.CalledProcessError) as exc:
        raise SystemExit(f"Control anchor probe failed: {exc}") from exc
