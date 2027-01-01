// SPDX-License-Identifier: GPL-3.0-only
@file:OptIn(androidx.compose.ui.ExperimentalComposeUiApi::class, androidx.compose.ui.InternalComposeUiApi::class)
@file:Suppress("DEPRECATION", "DEPRECATION_ERROR")

import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.ui.ImageComposeScene
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.input.pointer.PointerButton
import androidx.compose.ui.input.pointer.PointerEventType as Event
import androidx.compose.ui.input.pointer.PointerType
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsNode
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.state.ToggleableState
import androidx.compose.ui.unit.Density
import java.io.File
import ui.AppTheme

// Optional desktop diagnostic. Only report geometry of known labels, never editor values.
object ControlAnchors {
    @JvmStatic
    fun main(args: Array<String>) {
        val traces = File(args.single())
        // Reuse both original preference traces and all their correctness checks.
        captureControls(traces)
        for (theme in listOf("light", "dark")) {
            for (route in listOf("ColorPicker", "ColorPalette", "Home", "Preferences", "Dialog")) {
                onSceneThread {
                    referenceInitialPage = 0
                    referenceRoute = if (route == "Home") null else destination(route)
                    val probe = AnchorScene(theme, route, traces)
                    try {
                        probe.run()
                    } finally {
                        probe.scene.close()
                    }
                }
            }
        }
    }
}

private class AnchorScene(val theme: String, val route: String, val traces: File) {
    private val clock = newClock()
    private var frame = -1
    val scene = ImageComposeScene(width = 720, height = 1563, density = Density(1.75f), coroutineContext = clock) {
        val dark = theme == "dark"
        val style = remember { referenceStyles() }
        val state = remember { mutableStateOf(AppState(colorMode = if (dark) 2 else 1)) }
        AppTheme(colorMode = state.value.colorMode, isDark = dark, textStyles = style) {
            App(appState = state.value, onUpdateAppState = { update -> state.value = update(state.value) })
        }
    }

    private fun tick(input: () -> Unit = {}) {
        val ns = nanos(++frame)
        clock.advance(ns / 1_000_000L)
        input()
        scene.render(ns).close()
    }

    private fun mouse(kind: Event, at: Offset) {
        scene.sendPointerEvent(
            eventType = kind, position = at, scrollDelta = Offset.Zero, type = PointerType.Mouse, timeMillis = clock.millis,
            button = if (kind == Event.Move) null else PointerButton.Primary,
        )
    }

    // Replay the original pointer coordinates and clock, including the drag samples.
    private fun replay(name: String, stage: String) {
        val rows = traces.resolve("$theme-$name.tsv").readLines().map { it.split('\t') }
        val stop = rows.single { it[0] == "capture" && it[3] == stage }[1].toInt()
        while (frame < stop) tick {
            for (row in rows.filter { it[0] == "event" && it[1].toInt() == frame }) {
                val kind = when (row[3]) {
                    "Move" -> Event.Move
                    "Press" -> Event.Press
                    "Release" -> Event.Release
                    else -> error("Unexpected input in $name")
                }
                require(row[2].toLong() == clock.millis)
                mouse(kind, Offset(row[4].toFloat(), row[5].toFloat()))
            }
        }
    }

    private fun tap(at: Offset) {
        tick { mouse(Event.Move, at) }
        tick { mouse(Event.Press, at) }
        tick()
        tick { mouse(Event.Release, at) }
        repeat(48) { tick() }
    }

    private fun nodes(): List<SemanticsNode> {
        val result = mutableListOf<SemanticsNode>()
        fun visit(n: SemanticsNode) {
            if (!n.boundsInRoot.isEmpty) result.add(n)
            n.children.forEach { visit(it) }
        }
        scene.semanticsOwners.forEach { visit(it.unmergedRootSemanticsNode) }
        return result
    }

    private fun target(name: String, match: (SemanticsNode) -> Boolean): SemanticsNode =
        nodes().singleOrNull(match) ?: error("$theme $route frame $frame: expected one visible $name")

    private fun label(name: String): Rect = target(name) { n ->
        n.config.getOrNull(SemanticsProperties.Text).orEmpty().any { it.text == name }
    }.boundsInRoot

    private fun report(name: String, b: Rect) {
        println("ANCHOR\t$theme\t$route\t$frame\t$name\t${b.left}\t${b.top}\t${b.right}\t${b.bottom}")
    }

    private fun hex(): String = nodes().flatMap { it.config.getOrNull(SemanticsProperties.Text).orEmpty() }
        .map { it.text }.single { it.matches(Regex("#[0-9A-F]{6}([0-9A-F]{2})?")) }

    private fun toggle(title: String, expected: ToggleableState): Rect {
        val y = label(title).center.y
        val switch = target(title) {
            it.config.getOrNull(SemanticsProperties.ToggleableState) == expected &&
                y >= it.boundsInRoot.top && y < it.boundsInRoot.bottom
        }
        return switch.boundsInRoot
    }

    private fun colors() {
        if (route == "ColorPicker") {
            val initial = hex()
            replay("color-hue", "settled")
            check(hex() != initial) { "The original hue drag did not change the color" }
        }
        // At 1.75x, a 26 dp track and a 12 dp gap round separately to 46 + 21 px.
        // The default 7 x 13 palette grid is capped at 180 dp (315 px).
        val alpha = if (route == "ColorPicker") 258f + 3 * 67 else 258f + 315 + 21
        tap(Offset(360f, alpha))
        val color = hex()
        check(color.length == 9) { "$route: expected a translucent selection" }
        val start = label("Color Code").top
        val on = ToggleableState.On
        val off = ToggleableState.Off
        fun change(title: String, from: ToggleableState, delta: Int) {
            val rect = toggle(title, from)
            report(title, rect)
            tap(rect.center)
            toggle(title, if (from == on) off else on)
            check(hex() == color) { "$route: $title changed the selection" }
            val after = label("Color Code")
            report("Color Code", after)
            check(after.top == start + delta) { "$route: $title displaced Color Code by ${after.top - start} px" }
        }
        change("Alpha Slider", on, -67)
        change("Color Preview", off, 0)
        change("Alpha Slider", off, 67)
        change("Color Preview", on, 0)
    }

    private fun fields() {
        if (route == "Dialog") {
            replay("glass-dialog", "settled")
        } else {
            val key = if (route == "Home") "secureTextField" else "textFieldPreference"
            tick {
                val list = target(key) { (it.config.getOrNull(SemanticsProperties.IndexForKey)?.invoke(key) ?: -1) >= 0 }
                val index = list.config.getOrNull(SemanticsProperties.IndexForKey)?.invoke(key) ?: error("Missing $key")
                check(list.config.getOrNull(SemanticsActions.ScrollToIndex)?.action?.invoke(index) == true)
            }
            repeat(48) { tick() }
        }
        val fields = nodes().filter { it.config.getOrNull(SemanticsProperties.Password) != null }
            .sortedBy { it.boundsInRoot.top }
        val count = when (route) {
            "Home" -> 2
            "Preferences" -> 3
            else -> 1
        }
        check(fields.size == count) { "$route: expected $count visible password fields, got ${fields.size}" }
        fields.forEachIndexed { i, node -> report("secure${i + 1}", node.boundsInRoot) }
        if (route == "Dialog") {
            val input = label("Input something...")
            val nested = label("Show Another Dialog")
            report("input", input)
            report("nested", nested)
            check(input.bottom <= fields.single().boundsInRoot.top && fields.single().boundsInRoot.bottom <= nested.top)
        }
        fun eye(description: String) = target(description) {
            description in it.config.getOrNull(SemanticsProperties.ContentDescription).orEmpty()
        }.boundsInRoot
        val show = eye("Show password")
        report("toggle", show)
        check(fields[if (route == "Home") 1 else 0].boundsInRoot.contains(show.center))
        tap(show.center)
        tap(eye("Hide password").center)
        eye("Show password")
    }

    fun run() {
        repeat(5) { tick() }
        if (route.startsWith("Color")) {
            tick()
            colors()
        } else {
            fields()
        }
        println("CHECKED\t$theme\t$route")
    }
}
