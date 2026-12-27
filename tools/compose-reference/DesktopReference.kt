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
import top.yukonga.miuix.kmp.theme.defaultTextStyles
import ui.AppTheme
import ui.withFontFamily

private fun referenceStyles() = defaultTextStyles().let { base ->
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

fun main(args: Array<String>) {
    val output = File(args.first()).apply { mkdirs() }
    val width = args[1].toInt()
    val height = args[2].toInt()
    val density = Density(args[3].toFloat())
    val last = args.getOrNull(4)?.toInt()?.also { require(it in 0..3600) } ?: 5
    for (color in listOf("light", "dark")) {
        for (mode in listOf("glass", "original", "docked")) {
            val pages = if (mode == "glass") 0..6 else 0..0
            for (page in pages) {
                referenceInitialPage = page
                val prefix = if (page == 0) "$color-$mode" else "$color$page"
                val initial = AppState(
                    colorMode = if (color == "dark") 2 else 1,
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
