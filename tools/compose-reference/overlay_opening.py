# SPDX-License-Identifier: GPL-3.0-only
"""Inspect overlay semantics during and after opening in Compose Desktop.

Use capture.py to prepare the pinned Kotlin checkout. Run this tool with
--check, then --output NEW_DIR [--offline]. Use --verify DIR to validate
an archive without a checkout or JVM, or --trace FILE to check just a TSV.
"""
import argparse
from hashlib import sha256
import json
import os
from pathlib import Path
import re
import subprocess
import sys

import capture


TEST = "miuix-ui/src/desktopTest/kotlin/top/yukonga/miuix/kmp/overlay/OverlayContentUpdateTest.kt"
SOURCE_ID = "3ac088ed023f118ce58a585a13eafc5b9d15a1d8fd386a4e268e5b82201996c7"
PROBE_ID = "b53394bc05549fb67e38f4705dfe1edf6775fd2c4469d6481e7f47babb88ddaa"
PROBE = "probe/OverlayOpeningTraceTest.kt"
HEADER = "scene\tstage\telapsedMs\tinput\tLoading\tReady\tComplete"
SCENES = {"bottomSheet": 2, "dialog": 2, "listPopup": 3}
EXPECTED = {"before": "Loading\t0\t0\t0", "first": "Ready\t0\t1\t0",
            "idle": "Ready\t0\t1\t0", "after": "Complete\t0\t0\t1"}

# One semantics query at each assertion point, including the frozen clock.
# No extra frame, sleep, repeated content installation or stale-label fallback.
OBSERVER = r'''        val started = mainClock.currentTime
        fun observe(stage: String) {
            val labels = listOf("Loading", "Ready", "Complete")
            val nodes = onAllNodes(hasText("Loading") or hasText("Ready") or hasText("Complete"))
                .fetchSemanticsNodes()
            val shown = nodes.flatMap { node ->
                node.config.getOrNull(SemanticsProperties.Text).orEmpty().map { it.text }
            }
            val counts = labels.map { name -> shown.count { it == name } }
            val row = listOf(component, stage, mainClock.currentTime - started, label) + counts
            java.io.File(System.getProperty("miuix.overlay.trace")).appendText(row.joinToString("\t") + "\n")
        }
'''

# Only this invocation sees the extra source folder. No changes to upstream
# tests, reference jars, gestures.args, or the production controls schedule.
INIT = r'''gradle.beforeProject { p ->
    if (p.path == ':miuix-ui') {
        def dir = new File(System.getProperty('miuix.overlay.output'))
        p.pluginManager.withPlugin('org.jetbrains.kotlin.multiplatform') {
            p.extensions.getByName('kotlin').sourceSets.configureEach { s ->
                if (s.name == 'desktopTest') s.kotlin.srcDir(new File(dir, 'probe'))
            }
        }
        p.tasks.withType(org.gradle.api.tasks.testing.Test).configureEach { t ->
            if (t.name == 'desktopTest') {
                t.maxParallelForks = 1
                t.reports.junitXml.outputLocation.set(new File(dir, 'junit'))
                t.reports.html.required.set(false)
                t.binaryResultsDirectory.set(new File(dir, 'binary'))
                t.systemProperty('miuix.overlay.trace', new File(dir, 'nodes.tsv').absolutePath)
                t.systemProperty('java.awt.headless', 'true')
                t.outputs.upToDateWhen { false }
            }
        }
    }
}
'''


def build_source(source):
    text = (source / TEST).read_text(encoding="utf-8-sig")
    if sha256(text.encode()).hexdigest() != SOURCE_ID:
        raise ValueError("Review the new upstream test before using this probe")
    text = text.replace("class OverlayContentUpdateTest", "class OverlayOpeningTraceTest")
    text = text.replace("import androidx.compose.ui.test.onNodeWithText", """import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.onNodeWithText""")
    for name, frames in SCENES.items():
        text = text.replace(f"checkOpeningUpdate(framesBeforeUpdate = {frames})",
                            f'checkOpeningUpdate(component = "{name}", framesBeforeUpdate = {frames})', 1)
    text = text.replace("        framesBeforeUpdate: Int,", "        component: String,\n        framesBeforeUpdate: Int,")
    text = text.replace("        show = true", OBSERVER + "        show = true")
    lines, stages = [], iter(EXPECTED)
    for line in text.splitlines():
        if line.startswith("        onNodeWithText("):
            lines.append(f'        observe("{next(stages)}")')
        lines.append(line)
    if next(stages, None) is not None:
        raise ValueError("Incomplete test")
    data = ("\n".join(lines) + "\n").encode("utf8")
    if sha256(data).hexdigest() != PROBE_ID:
        raise ValueError("Generated test changed. Review the observation points.")
    return data


def trace(data):
    lines = data.decode("utf-8-sig").splitlines()
    if not lines or lines[0] != HEADER:
        raise ValueError("Unexpected nodes.tsv header")
    times = {scene: {} for scene in SCENES}
    for line in lines[1:]:
        scene, stage, tick, values = line.split("\t", 3)
        if (scene not in times or stage not in EXPECTED or stage in times[scene]
                or values != EXPECTED[stage] or not re.fullmatch("[1-9][0-9]*", tick)):
            raise ValueError(f"Invalid or duplicated observation: {line}")
        times[scene][stage] = int(tick)
    for scene, observations in times.items():
        if list(observations) != list(EXPECTED):
            raise ValueError(f"Missing or reordered observations: {scene}")
        before, first, idle, after = observations.values()
        # The upstream desktop test clock steps by 16 ms. It stays frozen
        # between the Ready assignment and its single advanceTimeByFrame.
        if before != 16 * SCENES[scene] or first != before + 16 or not first <= idle <= after:
            raise ValueError(f"Unexpected test clock for {scene}: {observations}")
    return dict(observations=len(lines) - 1, elapsedMs=times, trace=sha256(data).hexdigest())


def report(folder):
    if capture.digest(folder / PROBE) != PROBE_ID:
        raise ValueError("Unexpected Kotlin observer")
    init = sha256(INIT.encode("utf8")).hexdigest()
    if capture.digest(folder / "probe.gradle") != init:
        raise ValueError("Unexpected Gradle init script")
    return dict(upstream=capture.REVISION, harness=capture.FINGERPRINT.hexdigest(),
                source=SOURCE_ID, probe=PROBE_ID, init=init, framesBeforeUpdate=SCENES,
                **trace((folder / "nodes.tsv").read_bytes()))


def record(build, dest, gradle, offline, kotlin):
    if dest.exists() or build in dest.parents:
        raise ValueError("Use a new output directory outside the prepared checkout")
    dest.mkdir(parents=True)
    (dest / "probe").mkdir()
    (dest / PROBE).write_bytes(kotlin)
    (dest / "probe.gradle").write_bytes(INIT.encode("utf8"))
    (dest / "nodes.tsv").write_bytes((HEADER + "\n").encode("utf8"))
    jvm_options = os.environ.get("JAVA_TOOL_OPTIONS", "")
    env = dict(os.environ, CI="true",
               JAVA_TOOL_OPTIONS=f"{jvm_options} -Dfile.encoding=UTF-8 -Djava.awt.headless=true".strip())
    options = ["--offline"] if offline else []
    capture.run(gradle, "--no-daemon", "--max-workers=2", "--no-build-cache",
                "--no-configuration-cache", "--no-parallel", "--configure-on-demand",
                "-Dorg.gradle.jvmargs=-Xmx2800m", "-Pkotlin.compiler.execution.strategy=in-process",
                *options, "-Dmiuix.overlay.output=" + str(dest), "-I", dest / "probe.gradle",
                ":miuix-ui:desktopTest", "--tests", "top.yukonga.miuix.kmp.overlay.OverlayOpeningTraceTest",
                cwd=build, env=env)
    capture.check_prepared(build)
    result = report(dest)
    with (dest / "result.json").open("x", encoding="utf8") as out:
        json.dump(result, out, indent=2)
    return result


def main(argv=None):
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--build", type=Path, default=capture.BUILD, help="prepared capture.py checkout")
    p.add_argument("--gradle", type=Path, help="installed Gradle executable instead of the wrapper")
    p.add_argument("--offline", action="store_true", help="use Gradle's local dependency cache")
    mode = p.add_mutually_exclusive_group(required=True)
    mode.add_argument("--check", action="store_true", help="check the prepared sources without Java")
    mode.add_argument("--output", type=Path, help="run the tests and create a new result directory")
    mode.add_argument("--verify", type=Path, help="validate a complete result directory without Java")
    mode.add_argument("--trace", type=Path, help="check TSV observations only, without provenance")
    args = p.parse_args(argv)
    if args.trace:
        result = dict(traceOnly=True, **trace(args.trace.read_bytes()))
    elif args.verify:
        result = report(args.verify)
        if result != json.loads((args.verify / "result.json").read_text(encoding="utf-8-sig")):
            raise ValueError("Stale or incomplete opening report")
    else:
        build = args.build.resolve(strict=True)
        capture.check_prepared(build)
        kotlin = build_source(build)
        if args.check:
            print(f"Prepared {capture.REVISION}, probe {PROBE_ID}, 3 tests")
            return
        gradle = args.gradle.resolve(strict=True) if args.gradle else build / "gradlew.bat"
        result = record(build, args.output.resolve(), gradle, args.offline, kotlin)
    print(json.dumps(result, indent=2))


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, subprocess.CalledProcessError) as exc:
        sys.exit(f"Overlay opening check failed: {exc}")
