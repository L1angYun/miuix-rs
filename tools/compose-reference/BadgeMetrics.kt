// SPDX-License-Identifier: GPL-3.0-only
@file:OptIn(androidx.compose.ui.ExperimentalComposeUiApi::class, top.yukonga.miuix.kmp.internal.InternalNavigationBarApi::class)
@file:Suppress("DEPRECATION", "DEPRECATION_ERROR")

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.ImageComposeScene
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInRoot
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.platform.Font
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import java.awt.EventQueue
import java.awt.image.BufferedImage
import java.io.File
import java.nio.file.Files
import java.nio.file.Path
import javax.imageio.ImageIO
import kotlin.math.roundToInt
import top.yukonga.miuix.kmp.basic.Badge
import top.yukonga.miuix.kmp.basic.BadgedBox
import top.yukonga.miuix.kmp.basic.badgeBounds
import top.yukonga.miuix.kmp.basic.Text
import top.yukonga.miuix.kmp.glass.GlassNavigationBar
import top.yukonga.miuix.kmp.glass.GlassNavigationItem
import top.yukonga.miuix.kmp.icon.MiuixIcons
import top.yukonga.miuix.kmp.icon.symbol.Search
import top.yukonga.miuix.kmp.symbol.toImageVector
import top.yukonga.miuix.kmp.theme.defaultTextStyles
import ui.AppTheme
import ui.withFontFamily

/** A standalone entry point in example/shared/src/desktopMain/kotlin. */
object BadgeMetrics {
    private val directions = listOf(LayoutDirection.Ltr, LayoutDirection.Rtl)

    private data class Bounds(val x: Int, val y: Int, val w: Int, val h: Int) {
        val right get() = x + w
        val bottom get() = y + h
    }

    // Plain observers. Never feed the measured size back into composition.
    private class Sample {
        val bounds = mutableMapOf<String, Bounds>()
        val layout = mutableMapOf<String, TextLayoutResult>()

        fun observe(key: String) = Modifier.onGloballyPositioned { c ->
            val pos = c.positionInRoot()
            bounds[key] = Bounds(pos.x.roundToInt(), pos.y.roundToInt(), c.size.width, c.size.height)
        }
    }

    @Composable
    private fun Badges(sample: Sample, labels: List<String>) {
        Row {
            for (label in labels) {
                // Centering inside a loose Box prevents a size constraint from
                // the row or image root from forcing the badge to fill a cell.
                Box(sample.observe("cell:$label").size(80.dp, 72.dp), contentAlignment = Alignment.Center) {
                    val marker = sample.observe(label)
                    if (label == "dot") {
                        Badge(modifier = marker, containerColor = Color.Black)
                    } else {
                        Badge(modifier = marker, containerColor = Color.Black, contentColor = Color.White) {
                            Text(
                                text = label,
                                modifier = sample.observe("text:$label"),
                                onTextLayout = { sample.layout[label] = it },
                            )
                        }
                    }
                }
            }
        }
    }

    @Composable
    private fun Anchors(sample: Sample, labels: List<String>, bounded: Boolean) {
        val mode = if (bounded) "bounded" else "free"
        Row {
            for (label in labels) {
                Box(Modifier.size(80.dp, 72.dp), contentAlignment = Alignment.Center) {
                    BadgedBox(
                        modifier = if (bounded) Modifier.badgeBounds() else Modifier,
                        badge = {
                            val marker = sample.observe("$mode:$label")
                            if (label == "dot") Badge(modifier = marker)
                            else Badge(modifier = marker) { Text(label) }
                        },
                    ) {
                        Box(sample.observe("$mode:anchor:$label").size(25.dp))
                    }
                }
            }
        }
    }

    @Composable
    private fun Bar(sample: Sample, direction: LayoutDirection) {
        CompositionLocalProvider(LocalLayoutDirection provides direction) {
            val icon = MiuixIcons.Symbol.Search.toImageVector()
            val items = remember(sample, direction, icon) {
                listOf(
                    GlassNavigationItem(icon, "Home", badge = {
                        Badge(modifier = sample.observe("$direction:first")) { Text("1") }
                    }),
                    GlassNavigationItem(icon, "Settings", badge = {
                        Badge(modifier = sample.observe("$direction:last")) { Text("99+") }
                    }),
                )
            }
            Box(Modifier.size(220.dp, 120.dp), contentAlignment = Alignment.BottomCenter) {
                GlassNavigationBar(
                    items = items,
                    selectedIndex = 0,
                    onSelect = {},
                    backdrop = null,
                    modifier = sample.observe("$direction:bar"),
                    defaultWindowInsetsPadding = false,
                    stroke = null,
                    shadow = null,
                )
            }
        }
    }

    // White on black, blue outside the badge. Red >= 128 isolates actual glyph pixels.
    // Coordinates are relative to the badge. The right and bottom edges are exclusive.
    private fun ink(image: BufferedImage, b: Bounds, cell: Bounds): List<Int> {
        check(b.x >= 0 && b.y >= 0 && b.right <= image.width && b.bottom <= image.height)
        var left = b.w
        var top = b.h
        var right = 0
        var bottom = 0
        var count = 0
        for (y in 0 until b.h) for (x in 0 until b.w) {
            if (((image.getRGB(b.x + x, b.y + y) ushr 16) and 255) >= 128) {
                left = minOf(left, x)
                top = minOf(top, y)
                right = maxOf(right, x + 1)
                bottom = maxOf(bottom, y + 1)
                count++
            }
        }
        var outside = 0
        for (y in cell.y until cell.bottom) for (x in cell.x until cell.right) {
            if (x in b.x until b.right && y in b.y until b.bottom) continue
            if (((image.getRGB(x, y) ushr 16) and 255) != 0) outside++
        }
        return if (count == 0) listOf(0, 0, 0, 0, 0, outside)
        else listOf(left, top, right, bottom, count, outside)
    }

    private fun mask(image: BufferedImage, b: Bounds) = buildString {
        val hex = "0123456789abcdef"
        for (y in b.y until b.bottom) {
            if (y != b.y) append('/')
            for (x in b.x until b.right) {
                val red = (image.getRGB(x, y) ushr 16) and 255
                append(hex[red shr 4])
                append(hex[red and 15])
            }
        }
    }

    private fun fonts(): FontFamily {
        val dir = File(System.getenv("MIUIX_REFERENCE_FONTS") ?: "C:/Windows/Fonts")
        fun face(name: String, weight: FontWeight) = Font(
            dir.resolve(name).also { require(it.isFile) { "Missing reference face: $it" } },
            weight,
        )
        return FontFamily(
            face("MiSans-Medium.ttf", FontWeight.Normal),
            face("MiSans-Medium.ttf", FontWeight.Medium),
            face("MiSans-Semibold.ttf", FontWeight.SemiBold),
            face("MiSans-Bold.ttf", FontWeight.Bold),
        )
    }

    @JvmStatic
    fun main(args: Array<String>) {
        require(args.isNotEmpty() && args.drop(1).all { it in listOf("--glass", "--default-font", "--mask", "--zero") }) {
            "BadgeMetrics NEW_OUTPUT_DIRECTORY [--glass] [--default-font] [--mask] [--zero]"
        }
        val glass = "--glass" in args
        val withMask = "--mask" in args
        val labels = listOf("dot", "1", "88", "99+") + if ("--zero" in args) listOf("0") else emptyList()
        val useDefault = "--default-font" in args
        val output = Files.createDirectory(Path.of(args[0]))
        val metrics = StringBuilder(
            "density\tfontScale\tlabel\twidthPx\theightPx\tinkLeftPx\tinkTopPx\tinkRightPx\tinkBottomPx" +
                "\tinkCount\tfontPx\tlines\toutsidePx\tanchorPx\tfreeXPx\tfreeYPx\tboundedXPx\tboundedYPx\tfontSp" +
                (if (withMask) "\tmaskA8\n" else "\n"),
        )
        val textBoxes = StringBuilder(
            "density\tfontScale\tlabel\txPx\tyPx\ttextXPx\ttextYPx\ttextWidthPx\ttextHeightPx\tbaselinePx\tfontSp\tlines\n",
        )
        val edges = StringBuilder(
            "density\tfontScale\tdirection\tslot\tlabel\tbarWidthPx\tbarHeightPx\tleftPx\ttopPx\trightPx\tbottomPx\n",
        )
        EventQueue.invokeAndWait {
            val styles = if (useDefault) defaultTextStyles() else defaultTextStyles().withFontFamily(fonts())
            for (d in listOf(1f, 1.75f, 2f)) for (scale in listOf(1f, 1.2f, 2f)) {
                val density = Density(d, fontScale = scale)
                val sample = Sample()
                val scene = ImageComposeScene(
                    width = (400 * d).roundToInt(),
                    height = ((if (glass) 472 else 232) * d).roundToInt(),
                    density = density,
                ) {
                    CompositionLocalProvider(
                        LocalDensity provides density,
                        LocalLayoutDirection provides LayoutDirection.Ltr,
                    ) {
                        AppTheme(colorMode = 1, isDark = false, textStyles = styles) {
                            Column(Modifier.fillMaxSize().background(Color.Blue)) {
                                Badges(sample, labels)
                                Anchors(sample, labels, bounded = false)
                                Anchors(sample, labels, bounded = true)
                                if (glass) for (direction in directions) Bar(sample, direction)
                            }
                        }
                    }
                }
                try {
                    // Warm composition and placement, then correlate the callbacks with this image.
                    repeat(3) { i -> scene.render((i * 1_000_000_000L + 30L) / 60L).use { } }
                    val png = scene.render(50_000_000L).use { image ->
                        image.encodeToData()!!.use { it.bytes }
                    }
                    val image = checkNotNull(ImageIO.read(png.inputStream()))
                    Files.write(output.resolve("badge-$d-$scale.png"), png)
                    for (label in labels) {
                        val b = sample.bounds.getValue(label)
                        check(b.w > 0 && b.h > 0)
                        val text = if (label == "dot") {
                            listOf(0, 0, 0, 0, 0, 0, 0)
                        } else {
                            val box = sample.bounds.getValue("text:$label")
                            val result = sample.layout.getValue(label)
                            listOf(
                                box.x - b.x, box.y - b.y, box.w, box.h,
                                box.y - b.y + result.firstBaseline,
                                result.layoutInput.style.fontSize.value,
                                result.lineCount,
                            )
                        }
                        textBoxes.appendLine((listOf(d, scale, label, b.x, b.y) + text).joinToString("\t"))
                        val pixels = ink(image, b, sample.bounds.getValue("cell:$label"))
                        check((pixels[4] == 0) == (label == "dot")) { "Check badge ink: $d $scale $label" }
                        val em = sample.layout[label]?.layoutInput?.let { input ->
                            with(input.density) { input.style.fontSize.toPx() }
                        } ?: 0f
                        val free = sample.bounds.getValue("free:$label")
                        val limited = sample.bounds.getValue("bounded:$label")
                        val a = sample.bounds.getValue("free:anchor:$label")
                        val z = sample.bounds.getValue("bounded:anchor:$label")
                        check(a.w == z.w && b.w == free.w && b.h == free.h && b.w == limited.w && b.h == limited.h)
                        val row = listOf(d, scale, label, b.w, b.h) + pixels.take(5) +
                            listOf(java.lang.String.format(java.util.Locale.ROOT, "%.3f", em), text[6], pixels[5],
                                a.w, free.x - a.x, free.y - a.y, limited.x - z.x, limited.y - z.y, text[5])
                        metrics.append(row.joinToString("\t"))
                        if (withMask) metrics.append('\t').append(mask(image, b))
                        metrics.appendLine()
                    }
                    if (glass) for (direction in directions) {
                        val bar = sample.bounds.getValue("$direction:bar")
                        for ((slot, label) in listOf("first" to "1", "last" to "99+")) {
                            val b = sample.bounds.getValue("$direction:$slot")
                            val row = listOf(
                                d, scale, direction, slot, label, bar.w, bar.h,
                                b.x - bar.x, b.y - bar.y, b.right - bar.x, b.bottom - bar.y,
                            )
                            edges.appendLine(row.joinToString("\t"))
                        }
                    }
                } finally {
                    scene.close()
                }
            }
        }
        Files.writeString(output.resolve("text.tsv"), textBoxes)
        if (glass) Files.writeString(output.resolve("glass.tsv"), edges)
        Files.writeString(output.resolve("badges.tsv"), metrics)
        println("BadgeMetrics written to $output")
    }
}
