// SPDX-License-Identifier: GPL-3.0-only
@file:OptIn(androidx.compose.ui.ExperimentalComposeUiApi::class, androidx.compose.ui.InternalComposeUiApi::class)
@file:Suppress("DEPRECATION", "DEPRECATION_ERROR")

import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.ImageComposeScene
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.pointer.PointerButton
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.PointerEventType as Event
import androidx.compose.ui.input.pointer.PointerType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInRoot
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.LayoutDirection
import java.awt.EventQueue
import java.nio.file.Files
import java.nio.file.Path
import java.nio.file.StandardOpenOption.CREATE_NEW
import top.yukonga.miuix.kmp.basic.RangeSlider
import top.yukonga.miuix.kmp.basic.Slider
import top.yukonga.miuix.kmp.basic.VerticalSlider
import top.yukonga.miuix.kmp.theme.MiuixTheme

// The input contains gestures, never expected values. Preserve every callback,
// including a one-ULP change to a controlled value when no magnet wins.
private fun Float.bits() = toRawBits().toUInt().toString(16).padStart(8, '0')

private fun measure(row: List<String>): String {
    require(row.size == 13)
    val name = row[0]
    val kind = row[1]
    val direction = if (row[2].toBooleanStrict()) LayoutDirection.Rtl else LayoutDirection.Ltr
    val reverse = row[3].toBooleanStrict()
    val limits = row[4].toFloat()..row[5].toFloat()
    val value = row[6].toFloat()
    val steps = row[8].toInt()
    val marks = listOf(row[9].toFloat())
    val threshold = row[10].toFloat()
    val tap = Offset(row[11].toFloat(), row[12].toFloat())
    val size = if (kind == "v") IntSize(28, 128) else IntSize(128, 28)
    var measured = IntSize.Zero
    val positions = mutableListOf<Pair<Boolean, Offset>>()
    val callbacks = mutableListOf<String>()
    val changed: (Float) -> Unit = { callbacks.add("change:" + it.bits()) }
    val finished: () -> Unit = { callbacks.add("finish") }
    val observer = Modifier.onGloballyPositioned {
        check(it.positionInRoot() == Offset.Zero && it.size == size) { "$name: unexpected bounds" }
        measured = it.size
    }.pointerInput(Unit) {
        awaitPointerEventScope {
            while (true) {
                for (c in awaitPointerEvent(PointerEventPass.Initial).changes) {
                    if (c.pressed != c.previousPressed) positions.add(c.pressed to c.position)
                }
            }
        }
    }
    val clock = ReferenceClock()
    val scene = ImageComposeScene(
        width = size.width, height = size.height, density = Density(1f), coroutineContext = clock,
    ) {
        MiuixTheme {
            CompositionLocalProvider(LocalLayoutDirection provides direction) {
                when (kind) {
                    "h" -> Slider(
                        value, changed, observer, valueRange = limits, steps = steps,
                        onValueChangeFinished = finished, reverseDirection = reverse,
                        keyPoints = marks, magnetThreshold = threshold,
                    )
                    "v" -> VerticalSlider(
                        value, changed, observer, valueRange = limits, steps = steps,
                        onValueChangeFinished = finished, reverseDirection = reverse,
                        keyPoints = marks, magnetThreshold = threshold,
                    )
                    "range" -> RangeSlider(
                        value..row[7].toFloat(),
                        { callbacks.add("change:" + it.start.bits() + ":" + it.endInclusive.bits()) },
                        observer, valueRange = limits, steps = steps, onValueChangeFinished = finished,
                        keyPoints = marks, magnetThreshold = threshold,
                    )
                    else -> error("Unknown widget $kind")
                }
            }
        }
    }
    try {
        for (frame in 0..7) {
            val ns = nanos(frame)
            clock.advance(ns / 1_000_000L)
            if (frame in 3..5) {
                val event = when (frame) {
                    3 -> Event.Move
                    4 -> Event.Press
                    else -> Event.Release
                }
                scene.sendPointerEvent(
                    eventType = event, position = tap, timeMillis = clock.millis, type = PointerType.Mouse,
                    button = if (event == Event.Move) null else PointerButton.Primary,
                )
            }
            scene.render(ns).use { }
        }
    } finally {
        scene.close()
    }
    check(measured == size && positions == listOf(true to tap, false to tap)) { "$name: $measured $positions" }
    val coords = positions.flatMap { listOf(it.second.x, it.second.y) }.joinToString("\t")
    return "$name\t${measured.width}\t${measured.height}\t$coords\t${callbacks.joinToString(",")}"
}

object SliderBoundaryProbe {
    @JvmStatic
    fun main(args: Array<String>) {
        require(args.size == 2)
        val cases = Files.readAllLines(Path.of(args[0])).drop(1)
        val log = mutableListOf("name\tw\th\tdownX\tdownY\tupX\tupY\tevents")
        for (line in cases) {
            EventQueue.invokeAndWait { log.add(measure(line.split('\t'))) }
        }
        Files.write(Path.of(args[1]), log, CREATE_NEW)
    }
}
