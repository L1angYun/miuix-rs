// SPDX-License-Identifier: GPL-3.0-only
@file:OptIn(androidx.compose.ui.ExperimentalComposeUiApi::class)
@file:Suppress("DEPRECATION", "DEPRECATION_ERROR")

import androidx.compose.runtime.remember
import androidx.compose.ui.ImageComposeScene
import androidx.compose.ui.semantics.SemanticsNode
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.platform.Font
import androidx.compose.ui.unit.Density
import java.io.File
import navigation.ComponentDemo
import navigation.Route
import top.yukonga.miuix.kmp.theme.defaultTextStyles
import ui.AppTheme
import ui.withFontFamily
import utils.SimpleJsonParser

internal fun referenceStyles() = defaultTextStyles().let { base ->
    val fonts = File(System.getenv("MIUIX_REFERENCE_FONTS") ?: "C:/Windows/Fonts")
    base.withFontFamily(
        FontFamily(
            Font(fonts.resolve("MiSans-Medium.ttf"), FontWeight.Normal),
            Font(fonts.resolve("MiSans-Medium.ttf"), FontWeight.Medium),
            Font(fonts.resolve("MiSans-Semibold.ttf"), FontWeight.SemiBold),
            Font(fonts.resolve("MiSans-Bold.ttf"), FontWeight.Bold),
        ),
    )
}

internal fun destination(key: String): Route = when (key) {
    "PullToRefresh" -> Route.PullToRefresh
    "Glass" -> Route.Glass
    "Navigation" -> Route.Navigation("1")
    "ExpansionDetail" -> Route.ExpansionDetail(Route.Navigation("1").toString(), 5)
    "License" -> Route.License
    "MultiScaffold" -> Route.MultiScaffold
    "NestedNav" -> Route.NestedNav
    "OverscrollLoadMore" -> Route.OverscrollLoadMore
    else -> Route.Component(ComponentDemo.valueOf(key))
}

// LicensePage loads on Dispatchers.Default and catches read/parse failures.
// Inspect the requested frame after rendering. Never advance the clock, scroll
// the list, or provide a replacement loader to make a failed capture pass.
private fun ImageComposeScene.licenseKeys(prefix: String, frame: Int): List<String> {
    val context = "$prefix at frame $frame"
    val stream = checkNotNull(Thread.currentThread().contextClassLoader?.getResourceAsStream("aboutlibraries.json")) {
        "$context: desktop aboutlibraries.json is absent from the classpath"
    }
    val libraries = stream.bufferedReader().use { SimpleJsonParser(it.readText()).parseLibs().libraries }
    val first = checkNotNull(libraries.firstOrNull()) { "$context: empty desktop license list" }
    val summary = "${first.artifactVersion}, ${first.licenses.firstOrNull()}"
    val keys = libraries.map { it.uniqueId }

    fun visible(node: SemanticsNode, value: String): Boolean {
        if (!node.boundsInRoot.isEmpty && node.config.getOrNull(SemanticsProperties.Text)?.any { it.text == value } == true) {
            return true
        }
        return node.children.any { visible(it, value) }
    }

    fun populated(node: SemanticsNode): Boolean {
        // LazyColumn exposes its key lookup even for rows outside the viewport.
        val index = node.config.getOrNull(SemanticsProperties.IndexForKey)
        if (index != null && keys.indices.all { index(keys[it]) == it } &&
            visible(node, first.name) && visible(node, summary)
        ) return true
        return node.children.any { populated(it) }
    }

    check(semanticsOwners.any { populated(it.unmergedRootSemanticsNode) }) {
        "$context: expected ${keys.size} desktop license keys and visible '${first.name}' / '$summary'"
    }
    return keys
}

fun main(args: Array<String>) {
    val output = File(args.first()).apply { mkdirs() }
    val width = args[1].toInt()
    val height = args[2].toInt()
    val density = Density(args[3].toFloat())
    val last = args.getOrNull(4)?.toInt()?.also { require(it in 0..3600) } ?: 5
    // Leave the original positional route list valid for direct invocations.
    val railOption = args.getOrNull(5)?.takeIf { it.startsWith("--rail=") }
    val rail = railOption?.substringAfter('=') ?: "glass"
    require(rail == "glass" || rail == "original") { "Unknown navigation rail: $rail" }
    val routes = args.drop(if (railOption == null) 5 else 6)
    val cases = routes.ifEmpty {
        if (rail == "original") listOf("home") else listOf("glass", "original", "docked")
    }
    for (color in listOf("light", "dark")) {
        for (key in cases) {
            val mode = if (routes.isEmpty() && key != "home") key else "glass"
            referenceRoute = if (routes.isEmpty()) null else destination(key)
            val pages = if (referenceRoute == null && mode == "glass") 0..6 else 0..0
            for (page in pages) {
                referenceInitialPage = if (referenceRoute == Route.License) 4 else page
                val prefix = if (page == 0) "$color-$key" else "$color$page"
                val initial = AppState(
                    colorMode = if (color == "dark") 2 else 1,
                    navigationRailStyle = if (rail == "original") 0 else 1,
                    useFloatingNavigationBar = mode != "docked",
                    floatingNavigationBarStyle = if (mode == "glass") 1 else 0,
                )
                val clock = ReferenceClock()
                val scene = ImageComposeScene(
                    width = width, height = height, density = density, coroutineContext = clock,
                ) {
                    val style = remember { referenceStyles() }
                    AppTheme(colorMode = initial.colorMode, isDark = color == "dark", textStyles = style) {
                        App(appState = initial, onUpdateAppState = {})
                    }
                }
                try {
                    for (i in 0..last) {
                        val ns = nanos(i)
                        clock.advance(ns / 1_000_000L)
                        scene.render(ns).use { image ->
                            if (i == last) {
                                if (referenceRoute == Route.License) {
                                    val keys = scene.licenseKeys(prefix, i)
                                    output.resolve("$prefix.keys").writeText(keys.joinToString("\n"))
                                }
                                image.encodeToData()!!.use { data ->
                                    output.resolve("$prefix.png").writeBytes(data.bytes)
                                }
                                println("Captured $prefix")
                            }
                        }
                    }
                } finally {
                    scene.close()
                }
            }
        }
    }
}
