# SPDX-License-Identifier: GPL-3.0-only
"""Exercise the Windows UI Automation bridge in a hidden downstream NativeWindow.

Python 3.11+, Windows, the local Cargo cache and a working native rendering adapter.
Use --check-only to check the separate Tauri consumer without creating a window.
Exit 4 means one or more protected channels could not be observed. It is not a pass.
"""
import argparse
import os
from pathlib import Path
import runpy
import shutil
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent
MARKERS = ("UIA_NAMES_OK", "UIA_INVOKE_OK", "UIA_LOGICAL_FOCUS_OK",
           "UIA_EDIT_ROLES_OK", "UIA_PLAIN_SET_VALUE_OK")
CHANNELS = tuple(f"UIA_{field}_{check}_" for field in ("BOX", "PREFERENCE")
                 for check in ("DESCRIPTION", "VALUE_MASK", "TEXT_MASK", "SET_VALUE"))


def check_output(result):
    # Never relay raw logs, panic text, provider diagnostics, names or values.
    # Emit only a fixed vocabulary, even on failure or malformed output.
    allowed = {*MARKERS, "HIDDEN_UIA_OK", "HIDDEN_UIA_UNOBSERVABLE", "UIA_PROTECTED_OUTPUT_INVALID",
               "UIA_EDIT_MODEL_INVALID", "UIA_EDIT_CONFIRMATION_TIMEOUT"}
    allowed.update(key + suffix for key in CHANNELS for suffix in ("OK", "UNOBSERVABLE"))
    lines = [line for line in result.stdout.decode("utf8", errors="replace").splitlines() if line in allowed]
    missing = [key for key in CHANNELS if key + "UNOBSERVABLE" in lines]
    expected = [*MARKERS, *(key + ("UNOBSERVABLE" if key in missing else "OK") for key in CHANNELS),
                "HIDDEN_UIA_UNOBSERVABLE" if missing else "HIDDEN_UIA_OK"]
    if lines != expected or result.returncode != (4 if missing else 0):
        last = lines[-1] if lines else "none"
        raise SystemExit(f"UIA fixture failed (exit {result.returncode}, last marker {last})")
    print("\n".join(lines))
    if missing:
        raise SystemExit(4)


def prepare(repo, app, native):
    # Reuse the normal downstream consumer's no-gallery dependencies, Tauri
    # metadata and build script. The COM client only exists in this fixture.
    env = native["prepare"](repo, app)
    with (app / "Cargo.toml").open("a", encoding="utf8") as manifest:
        manifest.write("""
[target.'cfg(windows)'.dependencies.windows]
version = "=0.61.3"
features = [
    "Win32_Foundation",
    "Win32_System_Com",
    "Win32_UI_Accessibility",
    "Win32_UI_WindowsAndMessaging",
]
""")
    source = app / "src/bin/accessibility"
    source.mkdir()
    for name in ("main.rs", "client.rs", "edits.rs"):
        shutil.copyfile(HERE / "accessibility-fixture" / name, source / name)
    return env


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--repo", type=Path, default=HERE.parent)
    parser.add_argument("--target-dir", type=Path)
    parser.add_argument("--timeout", type=int, default=80, help="Seconds per hidden application run")
    parser.add_argument("--repeat", type=int, default=1)
    parser.add_argument("--check-only", action="store_true")
    args = parser.parse_args(argv)
    if os.name != "nt":
        parser.error("The UI Automation fixture requires Windows.")
    if args.timeout <= 0 or args.repeat <= 0:
        parser.error("Timeout and repeat count must be positive.")
    repo = args.repo.resolve()
    target = (args.target_dir or repo / "target").resolve()
    target.mkdir(exist_ok=True, parents=True)
    native = runpy.run_path(str(HERE / "test-native-window.py"))
    with tempfile.TemporaryDirectory(prefix="miuix-uia-", dir=target) as folder:
        app = Path(folder)
        env = prepare(repo, app, native)
        bins = native["_cargo"](app, target, env, args.check_only, ("accessibility",))
        if args.check_only:
            print("Checked the Windows UIA fixture without the gallery.")
            return
        for _ in range(args.repeat):
            result = subprocess.run([bins["accessibility"]], cwd=app, env=env,
                                    creationflags=subprocess.CREATE_NO_WINDOW,
                                    timeout=args.timeout, stdin=subprocess.DEVNULL,
                                    stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
            check_output(result)


if __name__ == "__main__":
    try:
        main()
    except subprocess.TimeoutExpired as error:
        raise SystemExit(f"Hidden UIA fixture timed out after {error.timeout}s") from error
    except (OSError, subprocess.CalledProcessError) as error:
        raise SystemExit(str(error)) from error
