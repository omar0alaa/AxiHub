package dev.axihub.screen

import android.content.Context
import android.hardware.display.DisplayManager
import android.util.DisplayMetrics
import android.util.Log
import android.view.Display
import dev.axihub.AxiHubApp

/** The default display as the capture and the gestures see it. */
data class DisplayState(
    /** Real size in the current rotation, cutout and system bars included. */
    val size: PxSize,
    /** 0, 90, 180 or 270. */
    val rotation: Int,
    val densityDpi: Int,
)

object ScreenDisplay {
    /**
     * Reads the default display. `Display.getRealMetrics` is deprecated from API 31 in favour of
     * `WindowManager.getMaximumWindowMetrics`, which needs a visual context (an activity or a
     * window context) that the capture service and the accessibility service do not have; for a
     * resizable app (this one) the real metrics are still the whole display in its current
     * rotation on every version from 29 to 36, which is exactly what a mirror captures and what
     * gesture coordinates refer to.
     */
    fun read(context: Context): DisplayState? {
        val display = context.getSystemService(DisplayManager::class.java)?.getDisplay(Display.DEFAULT_DISPLAY) ?: return null
        val metrics = DisplayMetrics()
        @Suppress("DEPRECATION")
        display.getRealMetrics(metrics)
        if (metrics.widthPixels <= 0 || metrics.heightPixels <= 0) return null
        val rotation = when (display.rotation) {
            android.view.Surface.ROTATION_90 -> 90
            android.view.Surface.ROTATION_180 -> 180
            android.view.Surface.ROTATION_270 -> 270
            else -> 0
        }
        val dpi = context.createDisplayContext(display).resources.configuration.densityDpi.takeIf { it > 0 } ?: metrics.densityDpi
        return DisplayState(PxSize(metrics.widthPixels, metrics.heightPixels), rotation, dpi)
    }
}

/** The engine's log lines: the app's activity log (and logcat, tag AxiHub, in debug builds). */
internal fun screenLog(context: Context, message: String) {
    val app = context.applicationContext as? AxiHubApp
    if (app != null) app.controller.log("screen: $message") else Log.i(LOG_TAG, "screen: $message")
}

internal const val LOG_TAG = "AxiHub"
