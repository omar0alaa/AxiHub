package dev.axihub.ui.theme

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.LocalTextSelectionColors
import androidx.compose.foundation.text.selection.TextSelectionColors
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Shapes
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect

val LocalTtColors = staticCompositionLocalOf { LightColors }
val LocalTtType = staticCompositionLocalOf { TtType() }

/** The Tabletop design system: `Tt.colors`, `Tt.type`, `Tt.shapes`. */
object Tt {
    val colors: TtColors @Composable get() = LocalTtColors.current
    val type: TtType @Composable get() = LocalTtType.current

    /** Radii (DESIGN.md 2.3): pills for controls, 8 small, 12 slips, 18 cards, 22 the code card, 28 sheets and dialogs. */
    val pill = RoundedCornerShape(percent = 50)
    val r8 = RoundedCornerShape(8.dp)
    val r11 = RoundedCornerShape(11.dp)
    val r12 = RoundedCornerShape(12.dp)
    val r14 = RoundedCornerShape(14.dp)
    val r18 = RoundedCornerShape(18.dp)
    val r22 = RoundedCornerShape(22.dp)
    val r28 = RoundedCornerShape(28.dp)
    val sheetTop = RoundedCornerShape(topStart = 28.dp, topEnd = 28.dp)
}

/** The user's theme choice (Settings > Appearance). */
enum class ThemeMode { SYSTEM, LIGHT, DARK }

/**
 * Both themes follow the system unless the user forced one. Reduced motion follows the system's
 * animator and transition scales, read again whenever the app comes back.
 */
@Composable
fun TabletopTheme(darkTheme: Boolean = isSystemInDarkTheme(), reducedMotion: Boolean? = null, content: @Composable () -> Unit) {
    val context = LocalContext.current
    var systemReduced by remember { mutableStateOf(ReducedMotion.fromSystem(context)) }
    LifecycleEventEffect(Lifecycle.Event.ON_RESUME) { systemReduced = ReducedMotion.fromSystem(context) }
    val colors = if (darkTheme) DarkColors else LightColors
    val type = remember { TtType() }
    val scheme = (if (darkTheme) darkColorScheme() else lightColorScheme()).copy(
        primary = colors.accent, onPrimary = colors.onAccent, background = colors.wall, onBackground = colors.ink,
        surface = colors.paper, onSurface = colors.ink, surfaceVariant = colors.paper2, onSurfaceVariant = colors.ink2,
        surfaceContainer = colors.paper, surfaceContainerHigh = colors.paper, surfaceContainerHighest = colors.paper3,
        surfaceContainerLow = colors.paper, surfaceContainerLowest = colors.paper, surfaceTint = colors.paper,
        outline = colors.ink3, outlineVariant = colors.paperLine, error = colors.danger, scrim = colors.scrim,
        inverseSurface = colors.ink, inverseOnSurface = colors.inkInv,
    )
    CompositionLocalProvider(
        LocalTtColors provides colors,
        LocalTtType provides type,
        LocalReducedMotion provides (reducedMotion ?: systemReduced),
        LocalTextSelectionColors provides TextSelectionColors(colors.accent, colors.accentSoft),
    ) {
        MaterialTheme(
            colorScheme = scheme,
            typography = Typography(bodyLarge = type.body, bodyMedium = type.body, bodySmall = type.meta, labelLarge = type.button, titleMedium = type.title),
            shapes = Shapes(extraSmall = Tt.r8, small = Tt.r12, medium = Tt.r18, large = Tt.r22, extraLarge = Tt.r28),
            content = content,
        )
    }
}
