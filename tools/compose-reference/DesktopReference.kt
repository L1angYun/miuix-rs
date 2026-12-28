// SPDX-License-Identifier: GPL-3.0-only
@file:OptIn(androidx.compose.ui.ExperimentalComposeUiApi::class)
@file:Suppress("DEPRECATION", "DEPRECATION_ERROR")

import androidx.compose.runtime.remember
import androidx.compose.ui.ImageComposeScene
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

private fun destination(key: String): Route = when (key) {
    "PullToRefresh" -> Route.PullToRefresh
    "Glass" -> Route.Glass
    "Navigation" -> Route.Navigation("1")
    "MultiScaffold" -> Route.MultiScaffold
    "NestedNav" -> Route.NestedNav
    "OverscrollLoadMore" -> Route.OverscrollLoadMore
    else -> Route.Component(ComponentDemo.valueOf(key))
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
                referenceInitialPage = page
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
