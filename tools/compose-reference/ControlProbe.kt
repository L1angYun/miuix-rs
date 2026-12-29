// SPDX-License-Identifier: GPL-3.0-only
@file:OptIn(androidx.compose.ui.ExperimentalComposeUiApi::class)
@file:Suppress("DEPRECATION", "DEPRECATION_ERROR")

import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.ui.ImageComposeScene
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEvent
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.pointer.PointerButton
import androidx.compose.ui.input.pointer.PointerEventType as Event
import androidx.compose.ui.input.pointer.PointerType
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsNode
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.unit.Density
import java.io.File
import ui.AppTheme

// These are the demo's public desktop route names, shared with --replay-controls.
private fun destinationKey(route: String): String = when (route) {
    "Glass Component" -> "Glass"
    "Navigation test" -> "Navigation"
    "MultiScaffold Test" -> "MultiScaffold"
    "Nested Navigation Test" -> "NestedNav"
    "Overscroll + Load More Test" -> "OverscrollLoadMore"
    else -> route.replace(" ", "")
}

// ImageComposeScene has no platform IME. Ask the focused editor to insert
// committed text at its current selection through its accessibility action.
// Neither this path nor the pointer events set focus or mutate demo state.
// A pointer press on the clear action can move focus away. Track the
// original editor by its semantics ID to verify both value and focus.
private fun ImageComposeScene.editor(id: Int? = null): SemanticsNode {
    val editors = mutableListOf<SemanticsNode>()
    fun visit(node: SemanticsNode) {
        val config = node.config
        val matches = if (id == null) config.getOrNull(SemanticsProperties.Focused) == true else node.id == id
        if (matches &&
            config.getOrNull(SemanticsProperties.Disabled) == null &&
            config.getOrNull(SemanticsProperties.Password) == null &&
            config.getOrNull(SemanticsProperties.EditableText) != null
        ) {
            editors.add(node)
        }
        node.children.forEach { visit(it) }
    }
    semanticsOwners.forEach { visit(it.unmergedRootSemanticsNode) }
    check(editors.size == 1) { "Expected one enabled editor (id=$id), got ${editors.size}" }
    return editors.single()
}

@OptIn(androidx.compose.ui.InternalComposeUiApi::class)
private fun ImageComposeScene.inject(fields: List<String>, millis: Long) {
    require(fields.size == 8 && fields[2].toLong() == millis)
    if (fields[3] == "Commit") {
        val text = fields[4]
        require(fields.drop(5).all { it == "0" } && Character.codePointCount(text, 0, text.length) == 1)
        require(!Character.isISOControl(text.codePointAt(0)))
        val action = editor().config.getOrNull(SemanticsActions.InsertTextAtCursor)?.action
        check(action?.invoke(AnnotatedString(text)) == true) { "Commit rejected by the focused editor" }
        return
    }
    if (fields[3] == "Backspace") {
        require(fields.drop(4).all { it == "0" })
        editor()
        for (type in listOf(KeyEventType.KeyDown, KeyEventType.KeyUp)) {
            sendKeyEvent(KeyEvent(Key.Backspace, type, 8))
        }
        return
    }
    val event = when (fields[3]) {
        "Move" -> Event.Move
        "Press" -> Event.Press
        "Release" -> Event.Release
        "Exit" -> Event.Exit
        "Scroll" -> Event.Scroll
        else -> error("Unknown pointer event: $fields")
    }
    val p = fields.drop(4).map { it.toFloat().also { v -> require(v.isFinite()) } }
    sendPointerEvent(
        eventType = event, position = Offset(p[0], p[1]), scrollDelta = Offset(p[2], p[3]),
        timeMillis = millis, type = PointerType.Mouse,
        button = if (event == Event.Press || event == Event.Release) PointerButton.Primary else null,
    )
}

// GlassPage's action callback deliberately has no side effects. Check the
// pointer against the enabled button's bounds and its unmerged text child.
private fun ImageComposeScene.requireMoveButton(point: Offset) {
    fun hitsMove(node: SemanticsNode, insideButton: Boolean): Boolean {
        val config = node.config
        val hit = if (config.getOrNull(SemanticsProperties.Role) == Role.Button) {
            node.boundsInRoot.contains(point) && config.getOrNull(SemanticsProperties.Disabled) == null
        } else {
            insideButton
        }
        if (hit && config.getOrNull(SemanticsProperties.Text)?.any { it.text == "Move" } == true) return true
        return node.children.any { hitsMove(it, hit) }
    }
    check(semanticsOwners.any { hitsMove(it.unmergedRootSemanticsNode, false) }) {
        "Glass action release at $point missed the enabled Move button"
    }
}

// Use the list's public accessibility actions, preserving the top bar and
// all preceding preference sections. A changed item order needs no new offset.
private fun ImageComposeScene.showPreferenceFields() {
    fun scroll(node: SemanticsNode): Boolean {
        val config = node.config
        val index = config.getOrNull(SemanticsProperties.IndexForKey)?.invoke("textFieldPreference") ?: -1
        if (index >= 0) {
            val action = config.getOrNull(SemanticsActions.ScrollToIndex)?.action
            check(action?.invoke(index) == true) { "Could not scroll to textFieldPreference" }
            return true
        }
        return node.children.any { scroll(it) }
    }
    check(semanticsOwners.any { scroll(it.unmergedRootSemanticsNode) }) { "Missing textFieldPreference item" }
}

// An unchanged disabled probe is only meaningful if the pointer really hit
// the disabled editor. Likewise, a nearby editable row could accept the same
// commit. Match the visible rows in the order used by TextFieldSection.kt.
private fun ImageComposeScene.preferenceTarget(point: Offset, disabled: Boolean): Int {
    val fields = mutableListOf<SemanticsNode>()
    // The home page's SearchBar can remain in the semantics tree under this
    // route. Match the title inside each editor, never the global field index.
    val labels = listOf(
        "IP address", "Router", "Prefix length",
        "DNS 1 (unless overridden by Private DNS)", "Disabled",
    )
    fun hasTitle(node: SemanticsNode, title: String): Boolean =
        node.config.getOrNull(SemanticsProperties.Text)?.any { it.text == title } == true ||
            node.children.any { hasTitle(it, title) }
    fun visit(node: SemanticsNode) {
        if (node.boundsInRoot.height > 0f &&
            node.config.getOrNull(SemanticsProperties.EditableText) != null
        ) fields.add(node)
        node.children.forEach { visit(it) }
    }
    semanticsOwners.forEach { visit(it.unmergedRootSemanticsNode) }
    val rows = labels.map { title ->
        fields.singleOrNull { hasTitle(it, title) } ?: error("Missing or duplicate preference editor: $title")
    }
    check(rows.zipWithNext().all { (a, b) -> a.boundsInRoot.bottom <= b.boundsInRoot.top }) {
        "Overlapping or out-of-order preference fields"
    }
    val target = rows[if (disabled) 4 else 1]
    check(target.boundsInRoot.contains(point)) { "Preference press $point missed ${target.boundsInRoot}" }
    check((target.config.getOrNull(SemanticsProperties.Disabled) != null) == disabled)
    if (disabled) {
        check(target.config.getOrNull(SemanticsProperties.EditableText)?.text == "Text")
        check(rows.none { it.config.getOrNull(SemanticsProperties.Focused) == true }) {
            "Disabled preference took keyboard focus"
        }
    }
    return target.id
}

private fun playControls(folder: File, name: String, page: Int, route: String) {
    val dark = name.startsWith("dark-")
    referenceInitialPage = page
    referenceRoute = if (route == "-") null else destination(destinationKey(route))
    val frames = folder.resolve("$name.tsv").readLines().map { it.split('\t') }
        .groupBy { row -> row[1].toInt().also { require(it in 0..3600) } }
    val input = frames.values.flatten().singleOrNull { it[0] == "event" && it[3] == "Commit" }?.get(4)
    val disabled = name.endsWith("-preference-disabled")
    val preference = disabled || name.endsWith("-preference-field")
    val point = if (preference) {
        require(route == "Preferences" && (input == null) == disabled)
        val down = frames.values.flatten().single { it[0] == "event" && it[3] == "Press" }
        Offset(down[4].toFloat(), down[5].toFloat())
    } else null
    var editorId: Int? = null
    val clock = newClock()
    val scene = ImageComposeScene(width = 720, height = 1563, density = Density(1.75f), coroutineContext = clock) {
        val style = remember { referenceStyles() }
        val state = remember { mutableStateOf(AppState(colorMode = if (dark) 2 else 1)) }
        AppTheme(colorMode = state.value.colorMode, isDark = dark, textStyles = style) {
            App(appState = state.value, onUpdateAppState = { update -> state.value = update(state.value) })
        }
    }
    try {
        for (frame in 0..frames.keys.max()) {
            val ns = nanos(frame)
            clock.advance(ns / 1_000_000L)
            if (preference && frame == 5) scene.showPreferenceFields()
            var stage: String? = null
            for (record in frames[frame].orEmpty()) {
                when (record[0]) {
                    "event" -> scene.inject(record, clock.millis)
                    "capture" -> {
                        require(stage == null && record.size == 4 && record[2].toLong() == ns)
                        stage = record[3].also { require(it.matches(Regex("[a-zA-Z0-9]+"))) }
                    }
                    else -> error("Unexpected trace record in $name: $record")
                }
            }
            scene.render(ns).use { image ->
                if (stage != null) {
                    if (point != null) {
                        val id = scene.preferenceTarget(point, disabled)
                        if (editorId == null) editorId = id
                        check(editorId == id) { "$name-$stage: preference editor changed" }
                    }
                    if (input != null && stage in setOf("settled", "filled", "cleared")) {
                        val expected = if (stage == "filled") input else ""
                        val field = scene.editor(editorId)
                        editorId = field.id
                        val actual = field.config.getOrNull(SemanticsProperties.EditableText)
                        check(actual?.text == expected) { "$name-$stage: expected '$expected', got '$actual'" }
                        val focused = field.config.getOrNull(SemanticsProperties.Focused)
                        val clearingByClick = stage == "cleared" && name.endsWith("-search-clear")
                        check(focused == !clearingByClick) { "$name-$stage: unexpected editor focus $focused" }
                    }
                    if (name.endsWith("-glass-action") && stage == "release") {
                        val up = frames.getValue(frame).single { it[0] == "event" && it[3] == "Release" }
                        scene.requireMoveButton(Offset(up[4].toFloat(), up[5].toFloat()))
                    }
                    val output = folder.resolve("$name-$stage.png")
                    require(!output.exists()) { "Duplicate capture: $output" }
                    image.encodeToData()!!.use { output.writeBytes(it.bytes) }
                }
            }
        }
    } finally {
        scene.close()
    }
}

internal fun captureControls(folder: File) {
    val lines = folder.resolve("scenes.tsv").readLines()
    require(lines.first() == "scene\tpage\troute" && lines.size > 1)
    for (line in lines.drop(1)) {
        val fields = line.split('\t')
        require(fields.size == 3 && fields[0].matches(Regex("(light|dark)-[a-z0-9-]+")))
        val (name, page, route) = fields
        require(page.toInt() in 0..6)
        onSceneThread { playControls(folder, name, page.toInt(), route) }
        println("Captured $name")
    }
}
