package dev.axihub.ui.theme

import android.content.Context
import android.provider.Settings
import androidx.compose.animation.core.AnimationSpec
import androidx.compose.animation.core.FiniteAnimationSpec
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.SpringSpec
import androidx.compose.animation.core.snap
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.runtime.Composable
import androidx.compose.runtime.ReadOnlyComposable
import androidx.compose.runtime.staticCompositionLocalOf

/**
 * The motion vocabulary (DESIGN.md 9.1, spec/android.md section 6). Every interruptible motion is
 * a spring that keeps its velocity when retargeted. dampingRatio = damping / (2 sqrt(k m)).
 *
 *   snappy  520 / 40        crisp, ~220 ms     thumbs, exits, menus
 *   smooth  260 / 30        ~380 ms, no bounce page parts entering, sheets, dialogs
 *   bouncy  380 / 22        one small overshoot arrivals: digits, a device landing, new items
 *   gentle  140 / 22        ~600 ms            pick up and put down
 *   drag    900 / 55 / 0.6  follows a finger   a carried thing
 */
object Springs {
    const val SNAPPY_RATIO = 0.88f
    const val SNAPPY_STIFFNESS = 520f
    const val SMOOTH_RATIO = 0.93f
    const val SMOOTH_STIFFNESS = 260f
    const val BOUNCY_RATIO = 0.56f
    const val BOUNCY_STIFFNESS = 380f
    const val GENTLE_RATIO = 0.93f
    const val GENTLE_STIFFNESS = 140f
    const val DRAG_RATIO = 1.18f
    const val DRAG_STIFFNESS = 1500f

    fun <T> snappy(threshold: T? = null): SpringSpec<T> = spring(SNAPPY_RATIO, SNAPPY_STIFFNESS, threshold)
    fun <T> smooth(threshold: T? = null): SpringSpec<T> = spring(SMOOTH_RATIO, SMOOTH_STIFFNESS, threshold)
    fun <T> bouncy(threshold: T? = null): SpringSpec<T> = spring(BOUNCY_RATIO, BOUNCY_STIFFNESS, threshold)
    fun <T> gentle(threshold: T? = null): SpringSpec<T> = spring(GENTLE_RATIO, GENTLE_STIFFNESS, threshold)
    fun <T> drag(threshold: T? = null): SpringSpec<T> = spring(DRAG_RATIO, DRAG_STIFFNESS, threshold)

    /** The ring's rocking: a stiff, lightly damped spring that each kick sets swinging. */
    fun <T> ringRock(): SpringSpec<T> = spring(dampingRatio = 8f / (2f * kotlin.math.sqrt(900f * 0.6f)), stiffness = 900f / 0.6f)

    /** Press feedback (scale .97 over 120 ms) and the face's 200 ms crossfade. */
    const val PRESS_MS = 120
    const val FACE_FADE_MS = 200

    /** Under reduced motion, travel becomes this crossfade. */
    const val REDUCED_FADE_MS = 150

    /** Not a spring: Spring.StiffnessMedium as the neutral fallback where the vocabulary has no say. */
    const val NEUTRAL = Spring.StiffnessMedium
}

/**
 * Whether the system asks for reduced motion: animator or transition scale set to 0 in the
 * developer or accessibility settings (spec/android.md section 6).
 */
object ReducedMotion {
    fun fromSystem(context: Context): Boolean {
        val cr = context.contentResolver
        val animator = runCatching { Settings.Global.getFloat(cr, Settings.Global.ANIMATOR_DURATION_SCALE, 1f) }.getOrDefault(1f)
        val transition = runCatching { Settings.Global.getFloat(cr, Settings.Global.TRANSITION_ANIMATION_SCALE, 1f) }.getOrDefault(1f)
        return animator == 0f || transition == 0f
    }
}

val LocalReducedMotion = staticCompositionLocalOf { false }

/** A spring from the vocabulary, or a jump to the end under reduced motion. */
@Composable
@ReadOnlyComposable
fun <T> motion(spec: SpringSpec<T>): FiniteAnimationSpec<T> = if (LocalReducedMotion.current) snap() else spec

/** Travel (things moving across the screen): a spring, or a short crossfade-length jump when reduced. */
@Composable
@ReadOnlyComposable
fun <T> travel(spec: SpringSpec<T>): AnimationSpec<T> = if (LocalReducedMotion.current) tween(Springs.REDUCED_FADE_MS) else spec
