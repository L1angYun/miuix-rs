# SPDX-License-Identifier: GPL-3.0-only
"""Compare actual upstream Compose Desktop scenes with the Rust desktop demo (Windows x64)."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
TARGET = ROOT / "target"
REVISION = "3834c4f779a2009968786870632f47cd2d7748b3"
HARNESS = ("DesktopReference.kt", "ReferenceClock.kt", "GestureProbe.kt", "ControlProbe.kt", "runtime.gradle.kts")
FINGERPRINT = hashlib.sha256(b"\0".join((HERE / path).read_bytes() for path in HARNESS))
BUILD = TARGET / ("kotlin-" + REVISION[:8] + "-" + FINGERPRINT.hexdigest()[:8])


CASES = ("-glass", "-original", "-docked", "1", "2", "3", "4", "5", "6")
RAILS = ("glass", "original")
# The ordinary rail replaces all three bottom bars. Capture Home just once.
RAIL_CASES = ("-home", *(key for key in CASES if not key.startswith("-")))
# The About and navigation detail pages require a parent stack of their own.
DETAILS = {"-ExpansionDetail": "--route=Expansion detail", "-License": "--page=7"}
ROUTES = {
    "-PullToRefresh": "PullToRefresh",
    "-Dialog": "Dialog",
    "-BottomSheet": "BottomSheet",
    "-Snackbar": "Snackbar",
    "-Slider": "Slider",
    "-ColorPicker": "ColorPicker",
    "-ColorPalette": "ColorPalette",
    "-NumberPicker": "NumberPicker",
    "-Preferences": "Preferences",
    "-TextureBlur": "Texture Blur",
    "-ForegroundBlur": "Foreground Blur",
    "-ProgressiveBlur": "Progressive Blur",
    "-Glass": "Glass Component",
    "-Navigation": "Navigation test",
    "-MultiScaffold": "MultiScaffold Test",
    "-NestedNav": "Nested Navigation Test",
    "-OverscrollLoadMore": "Overscroll + Load More Test",
}


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def wide_layout(width, height, density):
    # AdaptiveUtils.kt: shouldShowSplitPane, including landscape medium windows.
    return width / density >= 840 or (width / density >= 600 and height / width < 1.2)


def validate_rail(rail, size):
    if rail not in RAILS:
        raise ValueError(f"Unknown rail style: {rail!r}")
    if rail == "original" and not wide_layout(*size):
        raise ValueError("--rail=original requires a --size with a visible navigation rail "
                         "(width >= 840 dp, or >= 600 dp with height/width < 1.2)")


def capture_keys(routes, rail, details=False):
    if details:
        if routes:
            raise ValueError("Select either routes or details, not both")
        return DETAILS
    if routes:
        return ROUTES
    return RAIL_CASES if rail == "original" else CASES


def capture_folder(routes, rail, details=False):
    folder = "details" if details else "routes" if routes else "comparison"
    return folder + ("-original" if rail == "original" else "")


def record(dest, size, frame, engine, revision, draw, routes=False, rail="glass", details=False):
    """Write the manifest only after every expected image has been produced."""
    validate_rail(rail, size)
    dest.mkdir(parents=True, exist_ok=True)
    manifest = dest / "manifest.json"
    manifest.unlink(missing_ok=True)
    cases = capture_keys(routes, rail, details)
    names = [mode + key + ".png" for mode in ("light", "dark") for key in cases]
    with TemporaryDirectory(dir=dest) as tmp:
        fresh = Path(tmp)
        draw(fresh)
        hashes = {n: digest(fresh / n) for n in names}
        info = dict(engine=engine, revision=revision, width=size[0], height=size[1],
                    density=size[2], frame=frame, routes=routes, details=details, rail=rail, sha256=hashes)
        for n in names:
            (fresh / n).replace(dest / n)
        result = fresh / manifest.name
        result.write_text(json.dumps(info, indent=2) + "\n", encoding="utf-8")
        result.replace(manifest)


def run(*command, cwd=None, env=None):
    subprocess.run([str(x) for x in command], cwd=cwd, env=env, check=True,
                   creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))


def prepare(source, build, *, gesture_probe=None):
    """Only modify files in a new, dedicated clone. Never edit a caller's checkout."""
    revision = subprocess.check_output(
        ["git", "-C", source, "rev-parse", "HEAD"], text=True
    ).strip()
    if revision != REVISION:
        raise ValueError(f"Expected upstream {REVISION}, got {revision}. Review the harness first.")
    if build.exists():
        raise FileExistsError(f"{build} already exists. Use --reuse for this prepared tree.")
    build.parent.mkdir(parents=True, exist_ok=True)
    # A shallow linked worktree shares its history boundary with the main
    # checkout. A plain local clone may copy the commits but lose .git/shallow,
    # breaking the version count used by the About page.
    shallow = subprocess.check_output(
        ["git", "-C", source, "rev-parse", "--is-shallow-repository"], text=True
    ).strip() == "true"
    clone = ["--no-local", "--single-branch"] if shallow else ["--no-hardlinks"]
    run("git", "-c", "core.longpaths=true", "clone", *clone, "--no-checkout", "--quiet",
        "--", source, build)
    run("git", "checkout", "--quiet", "--detach", REVISION, cwd=build)
    app = build / "example/shared"
    for name, text in overlays(build, gesture_probe=gesture_probe).items():
        (app / name).write_text(text, encoding="utf-8")


def overlays(build, *, gesture_probe=None):
    def original(name):
        return subprocess.check_output(
            ["git", "show", f"{REVISION}:example/shared/{name}"], cwd=build,
            text=True, encoding="utf-8"
        )

    source = "src/commonMain/kotlin/AppContent.kt"
    code = original(source)
    # Seed page state and expose a default-empty input modifier on the existing root.
    for before, after in [
        ("        Scaffold(\n            containerColor = Color.Transparent,\n            contentWindowInsets = WindowInsets(0),",
         "        Scaffold(\n            modifier = LocalReferencePointerObserver.current,\n"
         "            containerColor = Color.Transparent,\n            contentWindowInsets = WindowInsets(0),"),
        ("rememberPagerState(pageCount = { UIConstants.PAGE_COUNT })",
         "rememberPagerState(initialPage = referenceInitialPage.coerceIn(0, 4), "
         "pageCount = { UIConstants.PAGE_COUNT })"),
        ("rememberNavBackStack<Route>(Route.Main)",
         "rememberNavBackStack<Route>(*when (val destination = referenceRoute) { "
         "null -> when (referenceInitialPage) { "
         "5 -> arrayOf(Route.Main, Route.ThemeSettings); "
         "6 -> arrayOf(Route.Main, Route.About); else -> arrayOf(Route.Main) }; "
         "Route.License -> arrayOf(Route.Main, Route.About, Route.License); "
         'is Route.ExpansionDetail -> arrayOf(Route.Main, Route.Navigation("1"), destination); '
         "else -> arrayOf(Route.Main, destination) })"),
    ]:
        if code.count(before) != 1:
            raise ValueError(f"Upstream page initializer changed: {before}")
        code = code.replace(before, after)
    files = {
        source: code + "\ninternal var referenceInitialPage: Int = 0\ninternal var referenceRoute: Route? = null\n"
            "internal val LocalReferencePointerObserver = staticCompositionLocalOf<Modifier> { Modifier }\n",
        "build.gradle.kts": original("build.gradle.kts") + "\n" +
            (HERE / "runtime.gradle.kts").read_text(encoding="utf-8-sig"),
        **{"src/desktopMain/kotlin/" + name: (HERE / name).read_text(encoding="utf-8-sig")
           for name in ("DesktopReference.kt", "ReferenceClock.kt", "GestureProbe.kt", "ControlProbe.kt")},
    }
    # Optional, separately fingerprinted probes use their own build directory.
    if gesture_probe is not None:
        files["src/desktopMain/kotlin/GestureProbe.kt"] = gesture_probe
    return files


def check_prepared(build, *, gesture_probe=None):
    """A reused directory must still match the pinned source and current harness."""
    head = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=build, text=True).strip()
    if head != REVISION:
        raise ValueError(f"Wrong upstream revision in {build}.")
    app = build / "example/shared"
    expected = overlays(build, gesture_probe=gesture_probe)
    for name, text in expected.items():
        if (app / name).read_text(encoding="utf-8-sig") != text:
            raise ValueError(f"Stale overlay {name}. Prepare a fresh clone with --source.")
    exclusions = [f":(exclude)example/shared/{name}" for name in expected]
    run("git", "diff", "--quiet", "HEAD", "--", ".", *exclusions, cwd=build)


def compile_reference(build, gradle, offline):
    options = ["--offline"] if offline else []
    env = dict(os.environ, CI="true", JAVA_TOOL_OPTIONS="-Dfile.encoding=UTF-8")
    run(gradle or build / "gradlew.bat", "--no-daemon", "--max-workers=2",
        "--no-build-cache", "--no-configuration-cache", "--no-parallel",
        "--configure-on-demand", "-Dorg.gradle.jvmargs=-Xmx2800m",
        "-Pkotlin.compiler.execution.strategy=in-process", *options,
        ":example:shared:referenceRuntime", cwd=build, env=env)


def capture_reference(build, dest, size, frame, routes=False, rail="glass", details=False):
    app = build / "example/shared"
    java = Path(os.environ["JAVA_HOME"]) / "bin/java.exe" if "JAVA_HOME" in os.environ else "java"
    dest.mkdir(parents=True, exist_ok=True)
    cases = capture_keys(routes, rail, details)
    keys = [name[1:] for name in cases] if routes or details else []
    run(java, "@reference.args", dest.resolve(), *size, frame, f"--rail={rail}", *keys, cwd=app)
    if details:
        # Verify the classpath resource against the desktop source, independently
        # of the Kotlin parser. record() keeps the two probe files temporary.
        source = build / "example/desktop/src/desktopMain/resources/aboutlibraries.json"
        inventory = json.loads(source.read_text(encoding="utf-8"))["libraries"]
        expected = [lib["uniqueId"] for lib in inventory]
        if not expected or any(not key.strip() for key in expected) or len(set(expected)) != len(expected):
            raise ValueError("Expected a nonempty desktop license inventory with distinct keys")
        for mode in ("light", "dark"):
            proof = dest / f"{mode}-License.keys"
            if not proof.is_file() or proof.read_text(encoding="utf-8").splitlines() != expected:
                raise ValueError(f"Missing or mismatched desktop license keys for {mode} at frame {frame}")


def capture_rust(binary, dest, size, frame, routes=False, rail="glass", details=False):
    dest.mkdir(parents=True, exist_ok=True)
    viewport = f"--viewport={size[0]}x{size[1]}@{size[2]}"
    for mode in ("light", "dark"):
        for suffix in capture_keys(routes, rail, details):
            if details:
                case = DETAILS[suffix]
            elif routes:
                case = "--route=" + ROUTES[suffix]
            elif suffix == "-home":
                case = "--page=0"
            else:
                case = "--bar=" + suffix[1:] if suffix.startswith("-") else "--page=" + suffix
            flags = ["--dark"] if mode == "dark" else []
            run(binary, "--snapshot", dest / f"{mode}{suffix}.png", viewport,
                f"--snapshot-time={frame / 60}", "--fixed-theme", f"--rail={rail}", case, *flags)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source", type=Path, help="checkout at the pinned upstream revision")
    parser.add_argument("--gradle", type=Path, help="use a local Gradle 9.9.4 instead of the wrapper")
    parser.add_argument("--offline", action="store_true", help="use cached Gradle dependencies")
    parser.add_argument("--reuse", action="store_true", help="reuse the prepared Kotlin clone")
    parser.add_argument("--rust", type=Path, help="path to the Rust desktop executable")
    group = parser.add_mutually_exclusive_group()
    group.add_argument("--routes", action="store_true", help="compare all 17 Home destinations")
    group.add_argument("--details", action="store_true", help="compare component expansion and licenses")
    parser.add_argument("--rail", choices=RAILS, default="glass",
                        help="navigation rail style for medium and wide layouts (default: glass)")
    parser.add_argument("--frame", type=int, default=5, help="60 Hz frame number, starting at zero")
    parser.add_argument("--size", nargs=3, metavar=("WIDTH", "HEIGHT", "DENSITY"),
                        default=["720", "1563", "1.75"])
    parser.add_argument("--output", type=Path)
    args = parser.parse_args(argv)
    args.output = args.output or TARGET / capture_folder(args.routes, args.rail, args.details)
    if not args.source and not args.reuse and not args.rust:
        parser.error("Specify --source, --reuse or --rust.")
    width, height, density = int(args.size[0]), int(args.size[1]), float(args.size[2])
    if not (1 <= width <= 8192 and 1 <= height <= 8192 and width * height <= 16_777_216
            and 0.5 <= density <= 8):
        parser.error("Invalid window size or density.")
    if not 0 <= args.frame <= 3600:
        parser.error("Frame must be in 0..3600.")
    size = (width, height, density)
    try:
        validate_rail(args.rail, size)
    except ValueError as exc:
        parser.error(str(exc))
    if args.source and not args.reuse:
        prepare(args.source.resolve(), BUILD)
    if args.source or args.reuse:
        shared = BUILD / "example/shared"
        if not (shared / "src/desktopMain/kotlin/DesktopReference.kt").is_file():
            parser.error("Missing prepared clone. First run with --source.")
        check_prepared(BUILD)
        if not args.reuse or not (shared / "reference.args").is_file():
            compile_reference(BUILD, args.gradle.resolve() if args.gradle else None, args.offline)
        dest = args.output / "compose"
        record(dest, size, args.frame, "compose", REVISION,
               lambda tmp: capture_reference(BUILD, tmp, size, args.frame, args.routes, args.rail, args.details),
               args.routes, args.rail, args.details)
    if args.rust:
        dest = args.output / "rust"
        binary = args.rust.resolve()
        record(dest, size, args.frame, "rust", digest(binary),
               lambda tmp: capture_rust(binary, tmp, size, args.frame, args.routes, args.rail, args.details),
               args.routes, args.rail, args.details)


if __name__ == "__main__":
    main()
