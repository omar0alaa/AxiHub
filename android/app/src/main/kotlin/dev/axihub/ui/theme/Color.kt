package dev.axihub.ui.theme

import androidx.compose.runtime.Immutable
import androidx.compose.ui.graphics.Color
import kotlin.math.cos
import kotlin.math.pow
import kotlin.math.sin

/**
 * OKLCH to sRGB, so the tokens below are written exactly as in the desktop app's
 * `desktop/src/styles/tokens.css` and the two apps cannot drift apart. Out-of-gamut values are
 * clipped per channel, as browsers do for these mild colours.
 *
 * @param l lightness in percent (0 to 100), as in CSS `oklch(62% ...)`
 * @param c chroma
 * @param h hue in degrees
 */
fun oklch(l: Double, c: Double, h: Double, alpha: Double = 1.0): Color {
    val rad = Math.toRadians(h)
    val a = c * cos(rad)
    val b = c * sin(rad)
    val lightness = l / 100.0
    val l1 = (lightness + 0.3963377774 * a + 0.2158037573 * b).pow(3)
    val m1 = (lightness - 0.1055613458 * a - 0.0638541728 * b).pow(3)
    val s1 = (lightness - 0.0894841775 * a - 1.2914855480 * b).pow(3)
    val r = 4.0767416621 * l1 - 3.3077115913 * m1 + 0.2309699292 * s1
    val g = -1.2684380046 * l1 + 2.6097574011 * m1 - 0.3413193965 * s1
    val bl = -0.0041960863 * l1 - 0.7034186147 * m1 + 1.7076147010 * s1
    return Color(encode(r), encode(g), encode(bl), alpha.toFloat().coerceIn(0f, 1f))
}

private fun encode(linear: Double): Float {
    val x = linear.coerceIn(0.0, 1.0)
    val v = if (x <= 0.0031308) 12.92 * x else 1.055 * x.pow(1 / 2.4) - 0.055
    return v.toFloat().coerceIn(0f, 1f)
}

/**
 * The colour tokens of the AxiHub design system (desktop/DESIGN.md). Each hue owns one meaning:
 * teal for action, green for live (the lamp only), brass for attention, lilac for simulated data,
 * red and amber for trouble.
 */
@Immutable
data class AxiColors(
    val isDark: Boolean,
    val ground: Color,
    val groundSunk: Color,
    val surface: Color,
    val line: Color,
    val lineStrong: Color,
    val ink: Color,
    val inkMuted: Color,
    val inkFaint: Color,
    val inkOnAccent: Color,
    val rail: Color,
    val railHover: Color,
    val railLine: Color,
    val railRule: Color,
    val railInk: Color,
    val railInkMuted: Color,
    val accent: Color,
    val accentHover: Color,
    val accentSoft: Color,
    val accentInk: Color,
    val live: Color,
    val liveHalo: Color,
    val liveOnRail: Color,
    val liveHaloOnRail: Color,
    val lampOff: Color,
    val lampOffOnRail: Color,
    val lampGlass: Color,
    val lampGlassOnRail: Color,
    val brass: Color,
    val brassOnRail: Color,
    val danger: Color,
    val dangerSoft: Color,
    val warn: Color,
    val warnSoft: Color,
    val qrDark: Color,
    val qrLight: Color,
    val scrim: Color,
    /** Mock lilac (hue 305): marks simulated data (the debug demo) and nothing else. */
    val mockBg: Color,
    val mockInk: Color,
    val mockLine: Color,
)

val LightColors = AxiColors(
    isDark = false,
    ground = oklch(97.4, 0.005, 182.0),
    groundSunk = oklch(95.2, 0.007, 182.0),
    surface = oklch(99.4, 0.002, 182.0),
    line = oklch(89.5, 0.009, 186.0),
    lineStrong = oklch(81.0, 0.013, 186.0),
    ink = oklch(23.0, 0.022, 205.0),
    inkMuted = oklch(44.0, 0.02, 200.0),
    inkFaint = oklch(53.0, 0.016, 200.0),
    inkOnAccent = oklch(98.5, 0.006, 180.0),
    rail = oklch(30.5, 0.047, 186.0),
    railHover = oklch(34.0, 0.05, 186.0),
    railLine = oklch(40.0, 0.045, 186.0),
    railRule = oklch(96.0, 0.01, 180.0, 0.09),
    railInk = oklch(96.0, 0.01, 180.0),
    railInkMuted = oklch(80.0, 0.028, 182.0),
    accent = oklch(39.0, 0.068, 186.0),
    accentHover = oklch(34.0, 0.065, 186.0),
    accentSoft = oklch(92.5, 0.025, 184.0),
    accentInk = oklch(36.0, 0.068, 186.0),
    live = oklch(62.0, 0.165, 148.0),
    liveHalo = oklch(72.0, 0.17, 148.0, 0.32),
    liveOnRail = oklch(80.0, 0.19, 146.0),
    liveHaloOnRail = oklch(80.0, 0.19, 146.0, 0.3),
    lampOff = oklch(62.0, 0.012, 200.0),
    lampOffOnRail = oklch(66.0, 0.03, 186.0),
    lampGlass = oklch(86.0, 0.008, 200.0),
    lampGlassOnRail = oklch(22.0, 0.03, 188.0),
    brass = oklch(55.0, 0.11, 72.0),
    brassOnRail = oklch(83.0, 0.12, 82.0),
    danger = oklch(52.0, 0.19, 27.0),
    dangerSoft = oklch(95.0, 0.03, 27.0),
    warn = oklch(52.0, 0.13, 62.0),
    warnSoft = oklch(95.5, 0.04, 80.0),
    qrDark = oklch(20.0, 0.02, 205.0),
    qrLight = Color.White,
    scrim = oklch(20.0, 0.03, 200.0, 0.38),
    mockBg = oklch(93.5, 0.03, 305.0),
    mockInk = oklch(38.0, 0.11, 305.0),
    mockLine = oklch(85.0, 0.05, 305.0),
)

val DarkColors = AxiColors(
    isDark = true,
    ground = oklch(21.5, 0.013, 196.0),
    groundSunk = oklch(19.0, 0.013, 196.0),
    surface = oklch(25.5, 0.015, 196.0),
    line = oklch(30.5, 0.016, 196.0),
    lineStrong = oklch(39.0, 0.018, 196.0),
    ink = oklch(94.5, 0.008, 186.0),
    inkMuted = oklch(77.0, 0.014, 190.0),
    inkFaint = oklch(67.0, 0.014, 192.0),
    inkOnAccent = oklch(19.0, 0.03, 190.0),
    rail = oklch(14.5, 0.02, 196.0),
    railHover = oklch(19.5, 0.024, 194.0),
    railLine = oklch(26.0, 0.022, 194.0),
    railRule = oklch(93.0, 0.01, 186.0, 0.07),
    railInk = oklch(93.0, 0.01, 186.0),
    railInkMuted = oklch(72.0, 0.02, 188.0),
    accent = oklch(79.0, 0.09, 180.0),
    accentHover = oklch(84.0, 0.085, 180.0),
    accentSoft = oklch(30.0, 0.04, 186.0),
    accentInk = oklch(82.0, 0.085, 180.0),
    live = oklch(78.0, 0.18, 148.0),
    liveHalo = oklch(78.0, 0.18, 148.0, 0.28),
    liveOnRail = oklch(80.0, 0.19, 146.0),
    liveHaloOnRail = oklch(80.0, 0.19, 146.0, 0.28),
    lampOff = oklch(55.0, 0.014, 196.0),
    lampOffOnRail = oklch(52.0, 0.02, 194.0),
    lampGlass = oklch(27.0, 0.012, 196.0),
    lampGlassOnRail = oklch(20.0, 0.02, 196.0),
    brass = oklch(82.0, 0.12, 82.0),
    brassOnRail = oklch(82.0, 0.12, 82.0),
    danger = oklch(70.0, 0.16, 25.0),
    dangerSoft = oklch(27.0, 0.05, 25.0),
    warn = oklch(80.0, 0.13, 78.0),
    warnSoft = oklch(28.0, 0.04, 78.0),
    qrDark = oklch(20.0, 0.02, 205.0),
    qrLight = Color.White,
    scrim = oklch(8.0, 0.01, 200.0, 0.6),
    mockBg = oklch(27.0, 0.045, 305.0),
    mockInk = oklch(88.0, 0.06, 305.0),
    mockLine = oklch(36.0, 0.06, 305.0),
)
