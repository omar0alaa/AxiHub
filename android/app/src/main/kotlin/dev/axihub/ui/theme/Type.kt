@file:OptIn(ExperimentalTextApi::class)

package dev.axihub.ui.theme

import androidx.compose.runtime.Immutable
import androidx.compose.ui.text.ExperimentalTextApi
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontVariation
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.LineHeightStyle
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp
import dev.axihub.R

/**
 * Bricolage Grotesque, the one family (variable: `opsz` 12 to 96, `wght` 200 to 800, SIL OFL),
 * bundled in res/font. Each style picks its weight and optical size, as the browser does with
 * `font-optical-sizing: auto` in the prototype (optical size = the size in px).
 */
object Bricolage {
    /** The weights the interface uses; each is an instance of the variable font at one optical size. */
    private val WEIGHTS = listOf(300, 380, 400, 500, 560, 600, 620, 650, 680, 690, 700)
    private val cache = HashMap<Int, FontFamily>()

    /**
     * The family at optical size [opsz], with every weight the interface uses, so a span that
     * asks for 650 inside a 400 paragraph gets the real 650 instance.
     */
    @Synchronized
    fun family(opsz: Float): FontFamily = cache.getOrPut((opsz * 10).toInt()) {
        FontFamily(
            WEIGHTS.map { w ->
                Font(
                    R.font.bricolage_grotesque,
                    weight = FontWeight(w),
                    variationSettings = FontVariation.Settings(
                        FontVariation.weight(w),
                        FontVariation.Setting("opsz", opsz.coerceIn(12f, 96f)),
                    ),
                )
            },
        )
    }

    @Suppress("UNUSED_PARAMETER")
    fun family(weight: Int, opsz: Float): FontFamily = family(opsz)
}

private val trimNone = LineHeightStyle(LineHeightStyle.Alignment.Center, LineHeightStyle.Trim.None)

private fun style(size: TextUnit, weight: Int, opsz: Float, lineHeight: Float, tracking: Float = 0f) = TextStyle(
    fontFamily = Bricolage.family(weight, opsz),
    fontWeight = FontWeight(weight),
    fontSize = size,
    lineHeight = lineHeight.em,
    letterSpacing = tracking.em,
    lineHeightStyle = trimNone,
)

/**
 * The six sizes (DESIGN.md 2.2), each at least 1.25 times the one below, in sp so they follow the
 * system font size. No uppercase labels, no monospace anywhere.
 */
@Immutable
data class TtType(
    /** The device's name in its own view. */
    val hero: TextStyle = style(32.sp, 700, 96f, 1.02f, -0.03f),
    /** Screen titles. */
    val display: TextStyle = style(32.sp, 700, 72f, 1.08f, -0.025f),
    /** Section and dialog headings, a device page's name. */
    val head: TextStyle = style(24.sp, 690, 24f, 1.15f, -0.015f),
    /** Card titles, device names, h2. */
    val title: TextStyle = style(19.sp, 650, 19f, 1.2f, -0.01f),
    val body: TextStyle = style(15.sp, 400, 15f, 1.45f),
    val bodyStrong: TextStyle = style(15.sp, 600, 15f, 1.45f),
    val bodyLarge: TextStyle = style(16.sp, 400, 16f, 1.45f),
    val meta: TextStyle = style(12.5.sp, 400, 12.5f, 1.4f),
    val metaStrong: TextStyle = style(12.5.sp, 600, 12.5f, 1.4f),
    val button: TextStyle = style(15.sp, 600, 15f, 1.2f),
    val buttonLarge: TextStyle = style(16.sp, 600, 16f, 1.2f),
    /** The pairing code: 64 sp on a phone (80 on a tablet), tabular figures. */
    val code: TextStyle = style(64.sp, 600, 96f, 1f, 0.02f).copy(fontFeatureSettings = "tnum"),
)

/** Tabular figures, for numbers that change (battery, progress, times, counts). */
fun TextStyle.tabular(): TextStyle = copy(fontFeatureSettings = "tnum")
