@file:OptIn(ExperimentalTextApi::class)

package dev.axihub.ui.theme

import androidx.compose.ui.text.ExperimentalTextApi
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Shapes
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontVariation
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.LineHeightStyle
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp
import dev.axihub.R

/** Hanken Grotesk at the design system's variable weights: 420, 520, 620, 700. */
private fun hanken(weight: Int) = Font(
    R.font.hanken_grotesk,
    weight = FontWeight(weight),
    variationSettings = FontVariation.Settings(FontVariation.weight(weight)),
)

val Hanken = FontFamily(hanken(Weights.REGULAR), hanken(Weights.MEDIUM), hanken(Weights.SEMIBOLD), hanken(Weights.BOLD))

/** JetBrains Mono, only for strings a machine wrote (IDs, tokens, paths, logs). */
val JetBrainsMono = FontFamily(
    Font(R.font.jetbrains_mono, weight = FontWeight(Weights.REGULAR), variationSettings = FontVariation.Settings(FontVariation.weight(Weights.REGULAR))),
    Font(R.font.jetbrains_mono, weight = FontWeight(Weights.SEMIBOLD), variationSettings = FontVariation.Settings(FontVariation.weight(Weights.SEMIBOLD))),
)

object Weights {
    const val REGULAR = 420
    const val MEDIUM = 520
    const val SEMIBOLD = 620
    const val BOLD = 700
}

private val trimNone = LineHeightStyle(LineHeightStyle.Alignment.Center, LineHeightStyle.Trim.None)

/** The type hierarchy of desktop/DESIGN.md, in sp so it follows the system font size. */
@Immutable
data class AxiType(
    val display: TextStyle = TextStyle(fontFamily = Hanken, fontWeight = FontWeight(Weights.BOLD), fontSize = 30.sp, lineHeight = 1.15.em, letterSpacing = (-0.022).em, lineHeightStyle = trimNone),
    val headline: TextStyle = TextStyle(fontFamily = Hanken, fontWeight = FontWeight(Weights.BOLD), fontSize = 24.sp, lineHeight = 1.2.em, letterSpacing = (-0.02).em, lineHeightStyle = trimNone),
    val heading: TextStyle = TextStyle(fontFamily = Hanken, fontWeight = FontWeight(Weights.SEMIBOLD), fontSize = 19.sp, lineHeight = 1.25.em, letterSpacing = (-0.01).em),
    val title: TextStyle = TextStyle(fontFamily = Hanken, fontWeight = FontWeight(Weights.SEMIBOLD), fontSize = 16.sp, lineHeight = 1.25.em, letterSpacing = (-0.005).em),
    val body: TextStyle = TextStyle(fontFamily = Hanken, fontWeight = FontWeight(Weights.REGULAR), fontSize = 15.sp, lineHeight = 1.5.em),
    val bodyMedium: TextStyle = TextStyle(fontFamily = Hanken, fontWeight = FontWeight(Weights.MEDIUM), fontSize = 15.sp, lineHeight = 1.5.em),
    val bodySmall: TextStyle = TextStyle(fontFamily = Hanken, fontWeight = FontWeight(Weights.REGULAR), fontSize = 13.5.sp, lineHeight = 1.5.em),
    val label: TextStyle = TextStyle(fontFamily = Hanken, fontWeight = FontWeight(Weights.REGULAR), fontSize = 12.5.sp, lineHeight = 1.35.em),
    val button: TextStyle = TextStyle(fontFamily = Hanken, fontWeight = FontWeight(Weights.MEDIUM), fontSize = 15.sp, lineHeight = 1.2.em),
    /** The six-digit pairing code: the biggest type in the app, tabular figures, slashed zero. */
    val code: TextStyle = TextStyle(fontFamily = Hanken, fontWeight = FontWeight(Weights.BOLD), fontSize = 48.sp, lineHeight = 1.em, letterSpacing = 0.05.em, fontFeatureSettings = "tnum, zero", lineHeightStyle = trimNone),
    val mono: TextStyle = TextStyle(fontFamily = JetBrainsMono, fontWeight = FontWeight(Weights.REGULAR), fontSize = 12.5.sp, lineHeight = 1.55.em, fontFeatureSettings = "calt 0, liga 0"),
)

/** Tabular figures, for numbers that change (latency, battery, countdowns). */
fun TextStyle.tabular(): TextStyle = copy(fontFeatureSettings = "tnum")

val LocalAxiColors = staticCompositionLocalOf { LightColors }
val LocalAxiType = staticCompositionLocalOf { AxiType() }

object Axi {
    val colors: AxiColors @Composable get() = LocalAxiColors.current
    val type: AxiType @Composable get() = LocalAxiType.current

    // Shapes: gently rounded, never pill-shaped controls.
    val sm = RoundedCornerShape(6.dp)
    val md = RoundedCornerShape(8.dp)
    val slot = RoundedCornerShape(10.dp)
    val lg = RoundedCornerShape(12.dp)
}

private fun materialScheme(c: AxiColors): ColorScheme {
    val base = if (c.isDark) darkColorScheme() else lightColorScheme()
    return base.copy(
        primary = c.accent,
        onPrimary = c.inkOnAccent,
        primaryContainer = c.accentSoft,
        onPrimaryContainer = c.ink,
        secondary = c.accent,
        onSecondary = c.inkOnAccent,
        secondaryContainer = c.accentSoft,
        onSecondaryContainer = c.ink,
        tertiary = c.accentInk,
        background = c.ground,
        onBackground = c.ink,
        surface = c.surface,
        onSurface = c.ink,
        surfaceVariant = c.groundSunk,
        onSurfaceVariant = c.inkMuted,
        surfaceTint = c.surface,
        surfaceBright = c.surface,
        surfaceDim = c.groundSunk,
        surfaceContainerLowest = c.surface,
        surfaceContainerLow = c.surface,
        surfaceContainer = c.surface,
        surfaceContainerHigh = c.surface,
        surfaceContainerHighest = c.groundSunk,
        inverseSurface = c.ink,
        inverseOnSurface = c.ground,
        inversePrimary = c.accentSoft,
        outline = c.lineStrong,
        outlineVariant = c.line,
        error = c.danger,
        onError = if (c.isDark) c.inkOnAccent else c.surface,
        errorContainer = c.dangerSoft,
        onErrorContainer = c.danger,
        scrim = c.scrim,
    )
}

@Composable
fun AxiHubTheme(darkTheme: Boolean = isSystemInDarkTheme(), content: @Composable () -> Unit) {
    val colors = if (darkTheme) DarkColors else LightColors
    val type = AxiType()
    CompositionLocalProvider(LocalAxiColors provides colors, LocalAxiType provides type) {
        MaterialTheme(
            colorScheme = materialScheme(colors),
            typography = Typography(
                headlineSmall = type.headline,
                titleLarge = type.heading,
                titleMedium = type.title,
                titleSmall = type.title,
                bodyLarge = type.body,
                bodyMedium = type.body,
                bodySmall = type.bodySmall,
                labelLarge = type.button,
                labelMedium = type.label,
                labelSmall = type.label,
            ),
            shapes = Shapes(extraSmall = Axi.sm, small = Axi.md, medium = Axi.md, large = Axi.lg, extraLarge = Axi.lg),
            content = content,
        )
    }
}
