package dev.axihub.screen

import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt

/** A size in pixels. */
data class PxSize(val width: Int, val height: Int) {
    val longest get() = max(width, height)
    val landscape get() = width > height
    fun swapped() = PxSize(height, width)
    override fun toString() = "${width}x$height"
}

/** A rectangle in pixels, in floats (left, top, width, height). */
data class Area(val left: Float, val top: Float, val width: Float, val height: Float) {
    val right get() = left + width
    val bottom get() = top + height
    fun contains(x: Float, y: Float) = x >= left && x <= right && y >= top && y <= bottom
}

/** A point in pixels. */
data class Pt(val x: Float, val y: Float)

/**
 * The size and placement maths of the screen engine. Pure.
 *
 * How the picture is made: the source's virtual display mirrors the whole logical display (in its
 * current rotation, cutout area included) and the system scales it uniformly into the virtual
 * display's surface, centred, letterboxed when the aspects differ (Android documents this for
 * 12L and later; the mirror has letterboxed to keep the aspect since long before). The encoder
 * gets that surface at the video size. So the video shows the display upright, and a point in the
 * video maps to the display through the same fit.
 */
object VideoGeometry {
    /** Encoders want even sizes; 8 is what most hardware encoders accept without padding artefacts. */
    const val ALIGN = 8

    /**
     * The video size for a display of [display] with the longest side at most [maxSize]: the
     * display's aspect, never larger than the display, each side a multiple of [align].
     */
    fun videoSize(display: PxSize, maxSize: Int, align: Int = ALIGN): PxSize {
        require(display.width > 0 && display.height > 0) { "empty display" }
        val limit = if (maxSize <= 0) ScreenRequest.DEFAULT_MAX_SIZE else maxSize
        val scale = min(1.0, limit.toDouble() / display.longest)
        fun side(v: Int): Int {
            val scaled = v * scale
            // Round to the nearest multiple, but never above the limit or the display.
            var r = (scaled / align).roundToInt() * align
            while (r > limit || r > v) r -= align
            return max(align, r)
        }
        return PxSize(side(display.width), side(display.height))
    }

    /**
     * Smaller sizes to try when an encoder refuses [first] (scrcpy's approach: some encoders
     * reject sizes they advertise). Longest sides below the first, largest first.
     */
    fun fallbackSizes(display: PxSize, first: PxSize, align: Int = ALIGN): List<PxSize> =
        listOf(1920, 1600, 1280, 1024, 800, 640)
            .filter { it < first.longest }
            .map { videoSize(display, it, align) }
            .distinct()

    /** Where content of [content] lands when fitted (uniform scale, centred) into a box of [boxWidth] x [boxHeight]. */
    fun fit(content: PxSize, boxWidth: Float, boxHeight: Float): Area {
        if (content.width <= 0 || content.height <= 0 || boxWidth <= 0f || boxHeight <= 0f) return Area(0f, 0f, boxWidth, boxHeight)
        val scale = min(boxWidth / content.width, boxHeight / content.height)
        val w = content.width * scale
        val h = content.height * scale
        return Area((boxWidth - w) / 2f, (boxHeight - h) / 2f, w, h)
    }

    /**
     * Source side: a point in 0..1 of the video ([video] pixels) to the display's pixels, where
     * [display] is the display's size in its current rotation (cutout included: the real size, not
     * an app window). While the display has rotated and the video has not been resized yet, the
     * display sits letterboxed in the video, and the fit takes care of it.
     *
     * Outside the picture: null when [clamp] is false (a touch starting on a black bar is
     * dropped), otherwise pulled to the nearest edge (a drag that leaves the picture).
     */
    fun videoToDisplay(nx: Float, ny: Float, video: PxSize, display: PxSize, clamp: Boolean): Pt? {
        if (nx.isNaN() || ny.isNaN()) return null
        val picture = fit(display, video.width.toFloat(), video.height.toFloat())
        var px = nx * video.width
        var py = ny * video.height
        // Half a pixel of slack: the edges of the picture are on it, whatever the float rounding.
        val inside = px >= picture.left - 0.5f && px <= picture.right + 0.5f && py >= picture.top - 0.5f && py <= picture.bottom + 0.5f
        if (!inside) {
            if (!clamp) return null
            px = px.coerceIn(picture.left, picture.right)
            py = py.coerceIn(picture.top, picture.bottom)
        }
        val x = (px - picture.left) / picture.width * display.width
        val y = (py - picture.top) / picture.height * display.height
        // Gesture paths must not be negative; the last pixel is width - 1.
        return Pt(x.coerceIn(0f, display.width - 1f), y.coerceIn(0f, display.height - 1f))
    }

    /**
     * Viewer side: a point in the view to 0..1 of the video, where [picture] is where the video is
     * drawn in the view. Points on the bars are pulled to the nearest edge.
     */
    fun viewToVideo(px: Float, py: Float, picture: Area): Pt {
        if (picture.width <= 0f || picture.height <= 0f) return Pt(0f, 0f)
        return Pt(((px - picture.left) / picture.width).coerceIn(0f, 1f), ((py - picture.top) / picture.height).coerceIn(0f, 1f))
    }

    /** Whether a captured size is the whole display in either orientation (not one app's window). */
    fun isWholeDisplay(captured: PxSize, display: PxSize, tolerance: Int = 2): Boolean {
        fun near(a: PxSize, b: PxSize) = kotlin.math.abs(a.width - b.width) <= tolerance && kotlin.math.abs(a.height - b.height) <= tolerance
        return near(captured, display) || near(captured, display.swapped())
    }
}
