// SPDX-License-Identifier: GPL-3.0-only
@file:OptIn(androidx.compose.ui.ExperimentalComposeUiApi::class, androidx.compose.ui.InternalComposeUiApi::class)
@file:Suppress("DEPRECATION", "DEPRECATION_ERROR")

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.snapshots.Snapshot
import androidx.compose.ui.Alignment
import androidx.compose.ui.ImageComposeScene
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInRoot
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.LocalPlatformWindowInsets
import androidx.compose.ui.platform.PlatformInsets
import androidx.compose.ui.platform.PlatformWindowInsets
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import java.awt.EventQueue
import java.nio.file.Files
import java.nio.file.Path
import kotlin.math.roundToInt
import top.yukonga.miuix.kmp.basic.Badge
import top.yukonga.miuix.kmp.basic.NavigationBar
import top.yukonga.miuix.kmp.basic.NavigationBarDisplayMode
import top.yukonga.miuix.kmp.basic.NavigationBarItem
import top.yukonga.miuix.kmp.basic.Text
import top.yukonga.miuix.kmp.icon.MiuixIcons
import top.yukonga.miuix.kmp.icon.symbol.Search
import top.yukonga.miuix.kmp.symbol.toImageVector
import ui.AppTheme

/** Compiled beside DesktopReference.kt and ReferenceClock.kt in the prepared copy. */
object NavigationBadgeMotion {
    private const val WIDTH = 284
    private const val HEIGHT = 104
    private val scenarios = listOf("retarget", "insets", "combined")
    private val mode = NavigationBarDisplayMode.IconWithSelectedLabel
    private val captions = listOf("A", "B", "C", "D", "E")
    private val labels = listOf("1", "dot", "88", "99+")

    private data class BoxPx(val x: Int, val y: Int, val w: Int, val h: Int) {
        fun relativeTo(bar: BoxPx) = listOf(x - bar.x, y - bar.y, x + w - bar.x, y + h - bar.y)
    }

    private class Probe(val count: Int, val scenario: String, val direction: LayoutDirection) {
        private val bounds = mutableMapOf<String, BoxPx>()
        private var committed = -1

        private fun observe(key: String) = Modifier.onGloballyPositioned { c ->
            val p = c.positionInRoot()
            bounds[key] = BoxPx(p.x.roundToInt(), p.y.roundToInt(), c.size.width, c.size.height)
        }

        private fun badgeLabel(i: Int) = if (i == count - 1) "999+" else labels[i]

        @Composable
        fun Render(phase: Int) {
            val selected = when (if (scenario == "insets") 0 else phase) {
                0 -> 0
                1 -> count - 1
                else -> count / 2
            }
            SideEffect { committed = selected }
            CompositionLocalProvider(LocalLayoutDirection provides direction) {
                val search = MiuixIcons.Symbol.Search.toImageVector()
                Box(Modifier.size(WIDTH.dp, HEIGHT.dp), contentAlignment = Alignment.BottomCenter) {
                    NavigationBar(
                        modifier = observe("bar"),
                        mode = mode,
                        showDivider = false,
                        defaultWindowInsetsPadding = scenario != "retarget",
                    ) {
                        for (i in 0 until count) {
                            NavigationBarItem(
                                selected = i == selected,
                                onClick = {},
                                icon = search,
                                label = captions[i],
                                modifier = observe("item$i"),
                                badge = {
                                    val marker = observe("badge$i")
                                    val label = badgeLabel(i)
                                    if (label == "dot") Badge(modifier = marker)
                                    else Badge(modifier = marker) { Text(label) }
                                },
                            )
                        }
                    }
                }
            }
        }

        fun record(out: StringBuilder, density: Float, scale: Float, frame: Int, hz: Int, ns: Long, bottom: Int) {
            val bar = bounds.getValue("bar")
            check(committed in 0 until count)
            for (i in 0 until count) {
                val row = listOf(density, scale, count, mode, direction, frame, committed, i, badgeLabel(i), bar.w, bar.h) +
                    bounds.getValue("item$i").relativeTo(bar) + bounds.getValue("badge$i").relativeTo(bar) +
                    listOf(hz, ns, scenario, if (scenario == "retarget") 0 else bottom)
                out.appendLine(row.joinToString("\t"))
            }
        }
    }

    @JvmStatic
    fun main(args: Array<String>) {
        val output = Path.of(args.single())
        require(!Files.exists(output))
        val rows = StringBuilder(
            "density\tfontScale\tcount\tmode\tdirection\tframe\tselected\tindex\tlabel\tbarWidthPx\tbarHeightPx" +
                "\titemLeftPx\titemTopPx\titemRightPx\titemBottomPx\tleftPx\ttopPx\trightPx\tbottomPx" +
                "\thz\tnanos\tscenario\tsystemBottomPx\n",
        )
        EventQueue.invokeAndWait {
            val styles = referenceStyles()
            val profiles = listOf(1f to 1f, 1.75f to 1f, 2f to 1f, 1.75f to 2f)
            for (hz in listOf(60, 90, 120)) for ((d, scale) in profiles) {
                val density = Density(d, fontScale = scale)
                val phase = mutableIntStateOf(0)
                // Same platform input as upstream NavigationBarLabelSpacingTest.
                // Leave the component's threshold, compaction and animation intact.
                val bottom = mutableIntStateOf((32 * d).roundToInt())
                val insets = object : PlatformWindowInsets {
                    override val navigationBars = PlatformInsets(getBottom = { bottom.intValue })
                }
                val pairs = (3..5).flatMap { count ->
                    scenarios.map { scenario ->
                        listOf(LayoutDirection.Ltr, LayoutDirection.Rtl).map { Probe(count, scenario, it) }
                    }
                }
                val clock = ReferenceClock()
                val scene = ImageComposeScene(
                    width = (WIDTH * 2 * d).roundToInt(),
                    height = (HEIGHT * pairs.size * d).roundToInt(),
                    density = density,
                    coroutineContext = clock,
                ) {
                    CompositionLocalProvider(
                        LocalDensity provides density,
                        LocalLayoutDirection provides LayoutDirection.Ltr,
                        LocalPlatformWindowInsets provides insets,
                    ) {
                        AppTheme(colorMode = 1, isDark = false, textStyles = styles) {
                            Column {
                                for (pair in pairs) Row {
                                    for (probe in pair) probe.Render(phase.intValue)
                                }
                            }
                        }
                    }
                }
                try {
                    for (frame in 0..(22 + 3 * hz / 10)) {
                        val ns = (frame * 1_000_000_000L + hz / 2) / hz
                        clock.advance(ns / 1_000_000L)
                        if (frame == 4 || frame == 11 || frame == 14 || frame == 19) {
                            phase.intValue = when (frame) {
                                11 -> 0
                                14 -> 2
                                else -> 1
                            }
                            bottom.intValue = when (frame) {
                                4 -> (4 * d).roundToInt()
                                11 -> 0
                                14 -> (21 * d).roundToInt() + 1
                                else -> (32 * d).roundToInt()
                            }
                            Snapshot.sendApplyNotifications()
                        }
                        scene.render(ns).close()
                        if (frame >= 3) {
                            for (pair in pairs) for (probe in pair) {
                                probe.record(rows, d, scale, frame, hz, ns, bottom.intValue)
                            }
                        }
                    }
                } finally {
                    scene.close()
                }
            }
        }
        Files.writeString(output, rows)
    }
}
