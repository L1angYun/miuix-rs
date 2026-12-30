// SPDX-License-Identifier: GPL-3.0-only
@file:OptIn(androidx.compose.ui.ExperimentalComposeUiApi::class, kotlinx.coroutines.InternalCoroutinesApi::class)
@file:Suppress("DEPRECATION", "DEPRECATION_ERROR")

import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.remember
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.ImageComposeScene
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.input.pointer.PointerButton
import androidx.compose.ui.input.pointer.PointerEventType as Event
import androidx.compose.ui.input.pointer.PointerId
import androidx.compose.ui.input.pointer.PointerType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalViewConfiguration
import androidx.compose.ui.scene.ComposeScenePointer
import androidx.compose.ui.semantics.SemanticsNode
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.unit.Density
import java.awt.EventQueue
import java.io.File
import kotlin.coroutines.CoroutineContext
import kotlinx.coroutines.CancellableContinuation
import kotlinx.coroutines.Delay
import kotlinx.coroutines.MainCoroutineDispatcher
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.internal.MainDispatcherFactory
import kotlinx.coroutines.withTimeoutOrNull
import ui.AppTheme

// FlushCoroutineDispatcher uses its parent for delay(), but forwards
// invokeOnTimeout() to kotlinx.coroutines' default Delay. Use the same
// clock for withTimeoutOrNull in ScrollBar.kt via this probe JVM's SPI.
class ProbeMainFactory : MainDispatcherFactory {
    override val loadPriority: Int = Int.MAX_VALUE
    override fun createDispatcher(allFactories: List<MainDispatcherFactory>): MainCoroutineDispatcher = ProbeMain
}

private object ProbeMain : MainCoroutineDispatcher(), Delay {
    lateinit var clock: ReferenceClock
    override val immediate: MainCoroutineDispatcher get() = this
    override fun isDispatchNeeded(context: CoroutineContext) = false
    override fun dispatch(context: CoroutineContext, block: Runnable) = clock.dispatch(context, block)
    override fun scheduleResumeAfterDelay(timeMillis: Long, continuation: CancellableContinuation<Unit>) =
        clock.scheduleResumeAfterDelay(timeMillis, continuation)
    override fun invokeOnTimeout(timeMillis: Long, block: Runnable, context: CoroutineContext) =
        clock.invokeOnTimeout(timeMillis, block, context)
}
internal fun newClock() = ReferenceClock().also { ProbeMain.clock = it }

private class Probe(
    val out: File, val width: Int, val height: Int, val scale: Float,
    val theme: String, val mode: String, val action: String,
    val timeline: Appendable,
    val scrollImages: File?,
) {
    val prefix = if (action == "click") "$theme-$mode" else "$theme-$mode-$action"
    val trace = StringBuilder()
    val clock = newClock()
    val dark = theme == "dark"
    val initial = AppState(
        colorMode = if (dark) 2 else 1,
        useFloatingNavigationBar = mode != "docked",
        floatingNavigationBarStyle = if (mode == "glass") 1 else 0,
    )
    val scene = ImageComposeScene(width = width, height = height, density = Density(scale), coroutineContext = clock) {
        val style = remember { referenceStyles() }
        AppTheme(colorMode = initial.colorMode, isDark = dark, textStyles = style) {
            App(appState = initial, onUpdateAppState = {})
        }
    }
    var frame = 0
    var pointer = Offset.Zero
    val labels = listOf("Home", "Icon", "Color", "TextStyle", "Settings")
    val targets = mutableMapOf<String, Offset>()

    fun inspect(stage: String?) {
        val choices = linkedMapOf<String, Boolean>()
        var position: Float? = null
        var bodyTop: Float? = null
        fun visit(n: SemanticsNode, parent: Pair<Rect,Boolean>? = null) {
            val c = n.config
            val text = c.getOrNull(SemanticsProperties.Text)?.joinToString(" ") { it.text }
            val desc = c.getOrNull(SemanticsProperties.ContentDescription)?.joinToString(" ")
            val selected = c.getOrNull(SemanticsProperties.Selected)
            val label = text ?: desc ?: ""
            val b = n.boundsInRoot
            // The root pager occupies the full viewport. Nested scrolling
            // tab strips have their own axes and must not replace its offset.
            if (position == null && b.width == width.toFloat() && b.height == height.toFloat()) {
                position = c.getOrNull(SemanticsProperties.HorizontalScrollAxisRange)?.value?.invoke()
            }
            val item = if (selected != null && b.top > height - 110 * scale) b to selected else parent
            if (!b.isEmpty && (label.isNotBlank() || selected != null)) {
                // The docked and original bars expose selected state on the
                // parent and the accessible name on its child. Use the whole
                // clickable item, not the text baseline or a mobile estimate.
                if (label in labels && item != null) {
                    if (stage == "idle") targets[label] = item.first.center
                    choices[label] = item.second
                }
                // This heading stays fully visible throughout both wheel impulses.
                // Measure the list that was laid out, independent of title motion.
                if (action == "scroll" && label == "Basic Component") {
                    check(bodyTop == null) { "$prefix frame $frame: ambiguous body anchor" }
                    bodyTop = b.top
                }
                if (stage != null) {
                    trace.appendLine("node\t$frame\t$selected\t$b\t" + label.replace('\n', ' ').take(90))
                }
            }
            n.children.forEach { visit(it, item) }
        }
        scene.semanticsOwners.forEach { visit(it.unmergedRootSemanticsNode) }
        val selected = checkNotNull(choices.filterValues { it }.keys.singleOrNull()) {
            "$prefix frame $frame: ambiguous selection $choices"
        }
        val offset = checkNotNull(position) { "$prefix frame $frame: missing pager" }
        val top = if (action == "scroll") {
            checkNotNull(bodyTop) { "$prefix frame $frame: missing body anchor" }.toString()
        } else ""
        timeline.appendLine("$prefix\t$frame\t$selected\t$offset\t$top")
        if (stage == null) return
        trace.appendLine("selected\t$frame\t$stage\t$selected")
        trace.appendLine("position\t$frame\t$stage\t$offset")
        if (stage == "idle") {
            require(targets.keys.containsAll(labels)) { "Missing bottom items: $targets" }
            targets.forEach { (name, point) -> trace.appendLine("target\t$name\t$point") }
        }
        if (stage == "idle" || stage == "restored" || stage == "held") check(selected == "Home")
        if (stage == "settled" && action in listOf("click", "hold")) check(selected == "Icon")
        if (stage == "settled" && action == "drag") {
            check(selected == if (mode == "glass") "Color" else "Home")
        }
    }

    fun event(type: Event, pos: Offset = pointer, scroll: Offset = Offset.Zero) {
        pointer = pos
        // Offset.toString rounds to one decimal place. Keep exact Float coordinates.
        trace.appendLine(listOf("event", frame, clock.millis, type, pos.x, pos.y, scroll.x, scroll.y).joinToString("\t"))
        scene.sendPointerEvent(
            eventType = type, position = pos, scrollDelta = scroll, timeMillis = clock.millis,
            type = PointerType.Mouse,
            button = if (type == Event.Press || type == Event.Release) PointerButton.Primary else null,
        )
    }

    fun render(stage: String? = null, events: Probe.() -> Unit = {}) {
        val ns = nanos(frame)
        clock.advance(ns / 1_000_000L)
        events()
        scene.render(ns).use { image ->
            if (stage != null) {
                image.encodeToData()!!.use { out.resolve("$prefix-$stage.png").writeBytes(it.bytes) }
                trace.appendLine("capture\t$frame\t$ns\t$stage")
                println("$prefix $stage frame=$frame ns=$ns")
            }
            // The first three frames bootstrap the scene before idle.
            if (frame >= 3) inspect(stage)
            // Optional physical evidence for the two padding updates in each
            // direction. Never render twice or add stages to the input trace.
            if (scrollImages != null && action == "scroll" &&
                (frame == 5 || frame == 6 || frame == 70 || frame == 71)
            ) {
                image.encodeToData()!!.use { scrollImages.resolve("$prefix-$frame.png").writeBytes(it.bytes) }
            }
        }
        frame++
    }
    fun until(n: Int, stage: String) {
        while (frame < n) render()
        check(frame == n)
        render(stage)
    }
    fun target(i: Int): Offset = targets.getValue(labels[i])

    fun run() {
        try {
            until(3, "idle")
            val icon = target(1)
            val home = target(0)
            when (action) {
                "click", "hold" -> {
                    render { event(Event.Move, icon); event(Event.Press) }
                    until(9, "press")
                    if (action == "hold") until(46, "held")
                    val release = frame
                    render("release") { event(Event.Move); event(Event.Release) }
                    render { event(Event.Exit) }
                    until(release + 5, "early")
                    until(release + 12, "middle")
                    until(release + 60, "settled")
                    render { event(Event.Move, home); event(Event.Press) }
                    render { event(Event.Move); event(Event.Release) }
                    render { event(Event.Exit) }
                    until(release + 122, "restored")
                }
                "drag" -> {
                    render { event(Event.Move, home); event(Event.Press) }
                    until(9, "press")
                    val end = target(2)
                    for (i in 1..12) render(when (i) {6 -> "drag1"; 12 -> "drag2"; else -> null}) {
                        event(Event.Move, home + (end - home) * (i / 12f))
                    }
                    render("release") { event(Event.Release) }
                    render { event(Event.Exit) }
                    until(27, "early")
                    until(34, "middle")
                    until(82, "settled")
                }
                "scroll" -> {
                    val at = Offset(width * .6f, height * .5f)
                    render("wheel") { event(Event.Move, at); event(Event.Scroll, at, Offset(0f, 3f)) }
                    until(9, "early")
                    until(16, "middle")
                    until(64, "settled")
                    render { event(Event.Scroll, at, Offset(0f, -3f)) }
                    until(125, "restored")
                }
                else -> error("unknown action")
            }
        } finally {
            out.resolve("$prefix.tsv").writeText(trace.toString())
            scene.close()
        }
    }
}

// Isolated control, never part of the reference application. Verify that
// pointer-input timeouts observe the same synthetic clock as render calls.
private fun checkTimer(folder: File) {
    val clock = newClock()
    var timeout = 0L
    var firedAt = -1L
    var expiredAt = -1L
    val scene = ImageComposeScene(width = 100, height = 100, density = Density(1f), coroutineContext = clock) {
        timeout = LocalViewConfiguration.current.longPressTimeoutMillis
        LaunchedEffect(Unit) {
            withTimeoutOrNull(500L) { awaitCancellation() }
            expiredAt = clock.millis
        }
        Box(Modifier.fillMaxSize().pointerInput(Unit) {
            detectTapGestures(onLongPress = { firedAt = clock.millis })
        })
    }
    fun tick(time: Long) {
        clock.advance(time)
        scene.render(time * 1_000_000L).close()
    }
    try {
        tick(0)
        check(timeout > 0)
        val start = 100L
        clock.advance(start)
        scene.sendPointerEvent(Event.Press, Offset(50f,50f), timeMillis = start, button = PointerButton.Primary)
        tick(start)
        tick(499)
        check(expiredAt == -1L)
        tick(500)
        tick(start + timeout - 1)
        check(firedAt == -1L)
        tick(start + timeout)
        tick(start + timeout + 1)
        val report = "press=$start timeout=$timeout fired=$firedAt withTimeoutAt=$expiredAt"
        println(report)
        folder.resolve("timer.txt").writeText(report + "\n")
        check(firedAt in (start + timeout)..(start + timeout + 1))
        check(expiredAt == 500L)
        scene.sendPointerEvent(Event.Release, Offset(50f,50f), timeMillis = clock.millis, button = PointerButton.Primary)
    } finally {
        scene.close()
    }
}
private fun choices(value: String, vararg all: String) = if (value == "all") all.toList() else listOf(value)
// Compose Desktop's RectManager also posts via Skiko's Swing dispatcher,
// independently of the virtual coroutine clock. Keep scene construction,
// event injection, layout, drawing and disposal in the same EDT turn.
// RootNodeOwner dispatches rect callbacks synchronously during layout/draw.
internal fun onSceneThread(block: () -> Unit) {
    if (EventQueue.isDispatchThread()) {
        block()
    } else {
        EventQueue.invokeAndWait { block() }
    }
}

// Independent Home diagnostic. The wheel action's name selects the same body
// anchor and filenames, but this path never calls Probe.run or sends Scroll.
@OptIn(androidx.compose.ui.InternalComposeUiApi::class)
private fun Probe.touch(type: Event, pos: Offset) {
    val pressed = type != Event.Release
    val contact = ComposeScenePointer(
        id = PointerId(1L), position = pos, pressed = pressed,
        type = PointerType.Touch, pressure = if (pressed) 1f else 0f,
    )
    scene.sendPointerEvent(eventType = type, pointers = listOf(contact), timeMillis = clock.millis)
    trace.appendLine("event\t$frame\t${clock.millis}\t$type\t${pos.x}\t${pos.y}\t0.0\t0.0")
}

private fun captureFlings(folder: File, theme: String, mode: String, tail: Int, cases: List<String>) {
    require(theme in listOf("light", "dark") && mode in listOf("glass", "original", "docked"))
    require(tail in 30..1200 && folder.list()?.isEmpty() == true) { "Use an empty output and 30..1200 tail frames" }
    onSceneThread { checkTimer(folder) }
    require(cases.size in 1..32)
    folder.resolve("cases.tsv").bufferedWriter().use { index ->
        for (case in cases) {
            val fields = case.split(",")
            require(fields.size == 4)
            val name = fields.first()
            require(name.matches(Regex("[a-z0-9]{1,24}")))
            val (steps, pause, distance) = fields.drop(1).map { it.toInt() }
            require(steps in 2..120 && pause in 0..60 && distance in 1..300)
            val dest = folder.resolve("$name/compose").apply { check(mkdirs()) }
            onSceneThread {
                dest.resolve("timeline.tsv").bufferedWriter().use { timeline ->
                    timeline.appendLine("scene\tframe\tpage\tposition\tbodyTopPx")
                    val probe = Probe(dest, 720, 1563, 1.75f, theme, mode, "scroll", timeline, null)
                    try {
                        with(probe) {
                            val start = Offset(width * .5f, height * .45f)
                            until(3, "idle")
                            render { touch(Event.Press, start) }
                            for (step in 1..steps) {
                                render(if (step == steps) "lastmove" else null) {
                                    touch(Event.Move, start - Offset(0f, distance.toFloat() * step / steps))
                                }
                            }
                            repeat(pause) { render() }
                            val up = frame
                            render("release") { touch(Event.Release, start - Offset(0f, distance.toFloat())) }
                            until(up + tail, "end")
                            dest.resolve("trace.tsv").writeText(trace.toString())
                        }
                    } finally {
                        probe.scene.close()
                    }
                }
            }
            index.appendLine("$name\t$theme\t$mode\t$steps\t$pause\t$tail\t$distance")
        }
    }
}

fun main(args: Array<String>) {
    val folder = File(args[0]).apply { mkdirs() }
    if (args.getOrNull(1) == "touch-fling") {
        require(args.size > 5)
        captureFlings(folder, args[2], args[3], args[4].toInt(), args.drop(5))
        return
    }
    if (args.getOrNull(1) == "controls") {
        require(args.size == 2)
        captureControls(folder)
        return
    }
    onSceneThread { checkTimer(folder) }
    if (args[6] == "timer") return
    val scrollImages = System.getenv("MIUIX_SCROLL_IMAGES")?.let { root ->
        require(File(root).isAbsolute) { "MIUIX_SCROLL_IMAGES must be absolute" }
        File(root, "compose").apply {
            check(mkdirs()) { "Use a fresh diagnostic directory: $this" }
        }
    }
    folder.resolve("timeline.tsv").bufferedWriter().use { timeline ->
        timeline.appendLine("scene\tframe\tpage\tposition\tbodyTopPx")
        for (theme in choices(args[4], "light", "dark")) {
            for (mode in choices(args[5], "glass", "original", "docked")) {
                for (action in choices(args[6], "click", "hold", "drag", "scroll")) {
                    onSceneThread {
                        Probe(
                            folder, args[1].toInt(), args[2].toInt(), args[3].toFloat(),
                            theme, mode, action, timeline, scrollImages,
                        ).run()
                    }
                }
            }
        }
    }
}
