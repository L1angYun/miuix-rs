// SPDX-License-Identifier: GPL-3.0-only
@file:OptIn(androidx.compose.ui.ExperimentalComposeUiApi::class, androidx.compose.ui.InternalComposeUiApi::class)
@file:Suppress("DEPRECATION", "DEPRECATION_ERROR")

import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.ui.ImageComposeScene
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.pointer.PointerButton
import androidx.compose.ui.input.pointer.PointerEventType as Event
import androidx.compose.ui.input.pointer.PointerType
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsNode
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.unit.Density
import java.io.File
import ui.AppTheme

// Independent runner for the two keyed lists in ControlAnchors.kt.
// Only the empty password fields' bounds and the action descriptions are read.
object SecureFieldProbe {
    @JvmStatic
    fun main(args: Array<String>) {
        val folder = File(args.single())
        val lines = folder.resolve("scenes.tsv").readLines()
        require(lines.first() == "scene\tpage\troute")
        for (line in lines.drop(1)) {
            val parts = line.split('\t')
            require(parts.size == 3 && parts[1] == "0")
            val name = parts[0]
            require(name.matches(Regex("(light|dark)-(home-eye|preference-eye)")))
            val home = name.endsWith("-home-eye")
            require(parts[2] == if (home) "-" else "Preferences")
            onSceneThread { replay(folder, name, home) }
        }
    }

    private fun ImageComposeScene.nodes(): List<SemanticsNode> {
        val result = mutableListOf<SemanticsNode>()
        fun visit(node: SemanticsNode) {
            if (!node.boundsInRoot.isEmpty) result.add(node)
            node.children.forEach { visit(it) }
        }
        semanticsOwners.forEach { visit(it.unmergedRootSemanticsNode) }
        return result
    }

    private fun ImageComposeScene.position(key: String) {
        val list = nodes().single {
            (it.config.getOrNull(SemanticsProperties.IndexForKey)?.invoke(key) ?: -1) >= 0
        }
        val index = list.config.getOrNull(SemanticsProperties.IndexForKey)?.invoke(key) ?: error(key)
        check(list.config.getOrNull(SemanticsActions.ScrollToIndex)?.action?.invoke(index) == true)
    }

    private fun ImageComposeScene.eye(home: Boolean, visible: Boolean): Offset {
        val all = nodes()
        val fields = all.filter { it.config.getOrNull(SemanticsProperties.Password) != null }
            .sortedBy { it.boundsInRoot.top }
        check(fields.size == if (home) 2 else 3)
        val label = if (visible) "Hide password" else "Show password"
        val point = all.single {
            label in it.config.getOrNull(SemanticsProperties.ContentDescription).orEmpty()
        }.boundsInRoot.center
        check(fields[if (home) 1 else 0].boundsInRoot.contains(point))
        return point
    }

    private fun replay(folder: File, name: String, home: Boolean) {
        referenceInitialPage = 0
        referenceRoute = if (home) null else destination("Preferences")
        val frames = folder.resolve("$name.tsv").readLines().map { it.split('\t') }
            .groupBy { row -> row[1].toInt().also { require(it in 0..3600) } }
        val clock = newClock()
        val scene = ImageComposeScene(width = 720, height = 1563, density = Density(1.75f), coroutineContext = clock) {
            val dark = name.startsWith("dark-")
            val style = remember { referenceStyles() }
            val state = remember { mutableStateOf(AppState(colorMode = if (dark) 2 else 1)) }
            AppTheme(colorMode = state.value.colorMode, isDark = dark, textStyles = style) {
                App(appState = state.value, onUpdateAppState = { update -> state.value = update(state.value) })
            }
        }
        try {
            var step = 0
            val taps = listOf("Move", "Press", "Release", "Move", "Press", "Release")
            for (frame in 0..frames.keys.max()) {
                val ns = nanos(frame)
                clock.advance(ns / 1_000_000L)
                if (frame == 5) scene.position(if (home) "secureTextField" else "textFieldPreference")
                var stage: String? = null
                for (row in frames[frame].orEmpty()) {
                    when (row[0]) {
                        "capture" -> {
                            require(stage == null && row.size == 4 && row[2].toLong() == ns)
                            stage = row[3].also { require(it.matches(Regex("[a-zA-Z0-9]+"))) }
                        }
                        "event" -> {
                            require(frame > 5 && row.size == 8 && row[2].toLong() == clock.millis)
                            require(row[3] == taps[step] && row.drop(6) == listOf("0", "0"))
                            val point = Offset(row[4].toFloat(), row[5].toFloat())
                            check(point == scene.eye(home, step >= 3)) { "$name frame $frame: stale eye coordinates" }
                            val event = when (row[3]) {
                                "Move" -> Event.Move
                                "Press" -> Event.Press
                                else -> Event.Release
                            }
                            scene.sendPointerEvent(
                                eventType = event, position = point, scrollDelta = Offset.Zero,
                                type = PointerType.Mouse, timeMillis = clock.millis,
                                button = if (event == Event.Move) null else PointerButton.Primary,
                            )
                            step++
                        }
                        else -> error("Invalid $name trace")
                    }
                }
                scene.render(ns).use { image ->
                    if (stage != null) {
                        if (stage in setOf("idle", "shown", "restored")) {
                            val point = scene.eye(home, stage == "shown")
                            println("EYE\t$name\t$frame\t$stage\t${point.x}\t${point.y}")
                        }
                        val output = folder.resolve("$name-$stage.png")
                        require(!output.exists())
                        image.encodeToData()!!.use { output.writeBytes(it.bytes) }
                    }
                }
            }
            check(step == taps.size)
            scene.eye(home, false)
        } finally {
            scene.close()
        }
    }
}
