package dev.axihub.ui.components

import android.provider.Settings
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.axihub.core.ConnectionState
import dev.axihub.ui.theme.Axi

/** True when the user switched animations off in system settings (reduced motion). */
@Composable
fun reducedMotion(): Boolean {
    val context = LocalContext.current
    return remember {
        Settings.Global.getFloat(context.contentResolver, Settings.Global.ANIMATOR_DURATION_SCALE, 1f) == 0f
    }
}

/**
 * The lamp: the design system's signature. A lens that is lit green while the device is online,
 * warms and cools while it is connecting, and is dark glass in a rim while it is offline. Green
 * means live and nothing else. Decorative: the state is always also written next to it.
 *
 * @param size the lens diameter: 10dp in lists, 14dp beside a page's state line
 * @param onRail use the brighter on-rail green and the darker on-rail glass
 */
@Composable
fun Lamp(state: ConnectionState, modifier: Modifier = Modifier, size: Dp = 10.dp, onRail: Boolean = false) {
    val c = Axi.colors
    val live = if (onRail) c.liveOnRail else c.live
    val halo = if (onRail) c.liveHaloOnRail else c.liveHalo
    val glass = if (onRail) c.lampGlassOnRail else c.lampGlass
    val rim = if (onRail) c.lampOffOnRail else c.lampOff

    val warmth = if (state == ConnectionState.CONNECTING) {
        if (reducedMotion()) {
            0.5f
        } else {
            val t = rememberInfiniteTransition(label = "lamp")
            val v by t.animateFloat(
                initialValue = 0.25f, targetValue = 0.75f,
                animationSpec = infiniteRepeatable(tween(1400, easing = LinearEasing), RepeatMode.Reverse),
                label = "warmth",
            )
            v
        }
    } else {
        0f
    }

    // Room for the 3dp halo around the lens.
    Canvas(modifier.size(size + 6.dp)) {
        val r = size.toPx() / 2f
        val center = Offset(this.size.width / 2f, this.size.height / 2f)
        when (state) {
            ConnectionState.ONLINE -> {
                drawCircle(halo, radius = r + 3.dp.toPx(), center = center)
                drawCircle(live, radius = r, center = center)
                // Specular highlight at the upper left.
                drawCircle(
                    Brush.radialGradient(
                        listOf(Color.White.copy(alpha = 0.75f), Color.White.copy(alpha = 0f)),
                        center = center + Offset(-r * 0.35f, -r * 0.4f),
                        radius = r * 0.7f,
                    ),
                    radius = r, center = center,
                )
            }
            ConnectionState.CONNECTING -> {
                drawCircle(glass, radius = r, center = center)
                drawCircle(live.copy(alpha = warmth), radius = r * 0.62f, center = center)
                drawCircle(live, radius = r - 0.75.dp.toPx(), center = center, style = Stroke(1.5.dp.toPx()))
            }
            ConnectionState.OFFLINE -> {
                drawCircle(glass, radius = r, center = center)
                // Inner shadow, then a faint highlight: dark glass, not a grey dot.
                drawCircle(
                    Brush.radialGradient(listOf(Color.Transparent, Color.Black.copy(alpha = 0.22f)), center = center, radius = r),
                    radius = r, center = center,
                )
                drawCircle(Color.White.copy(alpha = 0.18f), radius = r * 0.22f, center = center + Offset(-r * 0.35f, -r * 0.38f))
                drawCircle(rim, radius = r - 0.6.dp.toPx(), center = center, style = Stroke(1.2.dp.toPx()))
            }
        }
    }
}
