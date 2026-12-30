// SPDX-License-Identifier: GPL-3.0-only
@file:OptIn(androidx.compose.ui.ExperimentalComposeUiApi::class)
@file:Suppress("DEPRECATION", "DEPRECATION_ERROR")

import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.snapshots.Snapshot
import androidx.compose.ui.ImageComposeScene
import androidx.compose.ui.unit.Density
import javax.imageio.ImageIO
import ui.AppTheme

// Standalone main for a disposable copy of the prepared Compose Desktop harness.
object ColorRetention {
    @JvmStatic
    fun main(args: Array<String>) {
        referenceInitialPage = 2
        referenceRoute = null
        for (coldDark in listOf(true, false)) {
            val dark = mutableStateOf(coldDark)
            val mounted = mutableStateOf(true)
            val initial = AppState(colorMode = 0)
            val clock = ReferenceClock()
            val scene = ImageComposeScene(
                width = 420, height = 840, density = Density(1f), coroutineContext = clock,
            ) {
                val style = remember { referenceStyles() }
                AppTheme(colorMode = 0, isDark = dark.value, textStyles = style) {
                    if (mounted.value) App(appState = initial, onUpdateAppState = {})
                }
            }
            try {
                for (frame in 0..24) {
                    if (frame == 4) dark.value = true
                    if (frame == 12) mounted.value = false
                    if (frame == 14) mounted.value = true
                    Snapshot.sendApplyNotifications()
                    val ns = nanos(frame)
                    clock.advance(ns / 1_000_000L)
                    scene.render(ns).use { image ->
                        if (frame == 3 || frame == 11 || frame == 24) {
                            val capture = image.encodeToData()!!.use { data ->
                                ImageIO.read(data.bytes.inputStream())
                            }
                            val pixels = capture.getRGB(0, 0, 420, 840, null, 0, 420)
                            fun count(rgb: Int) = pixels.count { (it and 0xffffff) == rgb }
                            val card = count(0x242424)
                            val light = count(0xfdf6f4)
                            val deep = count(0x2e0603)
                            println("coldDark=$coldDark frame=$frame darkCard=$card lightError=$light darkError=$deep")
                            // Count solid interiors, not anti-aliased lettering or strokes.
                            if (dark.value) check(card > 2000) { "Expected a live dark card" }
                            if (coldDark || frame == 24) {
                                check(deep > 2000 && light < 2000) { "Expected dark swatches" }
                            } else {
                                check(light > 2000 && deep < 2000) { "Expected retained light swatches" }
                            }
                        }
                    }
                }
            } finally {
                scene.close()
            }
        }
    }
}
