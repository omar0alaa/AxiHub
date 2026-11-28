package dev.axihub.screen

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class VideoGeometryTest {
    private val phonePortrait = PxSize(1080, 2400)
    private val phoneLandscape = PxSize(2400, 1080)

    private fun assertPt(x: Float, y: Float, p: Pt?, eps: Float = 0.6f) {
        requireNotNull(p) { "expected a point" }
        assertEquals("x", x, p.x, eps)
        assertEquals("y", y, p.y, eps)
    }

    @Test
    fun `video size keeps the aspect, the limit and multiples of eight`() {
        assertEquals(PxSize(720, 1600), VideoGeometry.videoSize(phonePortrait, 1600))
        assertEquals(PxSize(1600, 720), VideoGeometry.videoSize(phoneLandscape, 1600))
        // A tablet-like 2800 x 1840 display.
        assertEquals(PxSize(1600, 1048), VideoGeometry.videoSize(PxSize(2800, 1840), 1600))
        // Never larger than the display.
        assertEquals(PxSize(720, 1280), VideoGeometry.videoSize(PxSize(720, 1280), 1600))
        // 0 means the default.
        assertEquals(PxSize(720, 1600), VideoGeometry.videoSize(phonePortrait, 0))
        for (d in listOf(PxSize(1080, 2412), PxSize(1264, 2780), PxSize(1600, 2560), PxSize(1366, 768), PxSize(1001, 1999))) {
            for (max in listOf(640, 800, 1280, 1600, 1920)) {
                val v = VideoGeometry.videoSize(d, max)
                assertTrue("$d/$max -> $v", v.width % 8 == 0 && v.height % 8 == 0)
                assertTrue("$d/$max -> $v", v.longest <= max && v.width <= d.width && v.height <= d.height)
                val aspectError = Math.abs(v.width.toDouble() / v.height - d.width.toDouble() / d.height) / (d.width.toDouble() / d.height)
                assertTrue("$d/$max -> $v off by $aspectError", aspectError < 0.02)
            }
        }
    }

    @Test
    fun `fallback sizes get smaller`() {
        val first = VideoGeometry.videoSize(phonePortrait, 1600)
        val sizes = VideoGeometry.fallbackSizes(phonePortrait, first)
        assertEquals(listOf(1280, 1024, 800, 640), sizes.map { it.longest })
    }

    @Test
    fun `fit centres and keeps the aspect`() {
        val a = VideoGeometry.fit(PxSize(9, 16), 1000f, 1000f)
        assertEquals(562.5f, a.width, 0.01f)
        assertEquals(1000f, a.height, 0.01f)
        assertEquals(218.75f, a.left, 0.01f)
        assertEquals(0f, a.top, 0.01f)
    }

    @Test
    fun `rotation 0 and 180 map the portrait video onto the portrait display`() {
        val video = VideoGeometry.videoSize(phonePortrait, 1600)
        // The video is the display upright in both rotations, so 180 maps exactly like 0.
        for (rotation in listOf(0, 180)) {
            assertPt(540f, 1200f, VideoGeometry.videoToDisplay(0.5f, 0.5f, video, phonePortrait, clamp = false))
            assertPt(108f, 480f, VideoGeometry.videoToDisplay(0.1f, 0.2f, video, phonePortrait, clamp = false))
            assertPt(0f, 0f, VideoGeometry.videoToDisplay(0f, 0f, video, phonePortrait, clamp = false))
            // The last pixel, not one past it.
            assertPt(1079f, 2399f, VideoGeometry.videoToDisplay(1f, 1f, video, phonePortrait, clamp = false), eps = 0.01f)
        }
    }

    @Test
    fun `rotation 90 and 270 map the landscape video onto the landscape display`() {
        val video = VideoGeometry.videoSize(phoneLandscape, 1600)
        assertEquals(PxSize(1600, 720), video)
        for (rotation in listOf(90, 270)) {
            assertPt(600f, 810f, VideoGeometry.videoToDisplay(0.25f, 0.75f, video, phoneLandscape, clamp = false))
            assertPt(2400f * 0.9f, 1080f * 0.1f, VideoGeometry.videoToDisplay(0.9f, 0.1f, video, phoneLandscape, clamp = false))
        }
    }

    @Test
    fun `just after a turn the display sits letterboxed in the old video`() {
        // The display already turned to landscape; the video is still the portrait size.
        val video = PxSize(720, 1600)
        // The landscape display scaled by 0.3 into 720 x 324, centred: top bar 638 px.
        assertPt(1200f, 540f, VideoGeometry.videoToDisplay(0.5f, 0.5f, video, phoneLandscape, clamp = false))
        // On the bar: dropped for a down, held at the edge for a drag.
        assertNull(VideoGeometry.videoToDisplay(0.5f, 0.1f, video, phoneLandscape, clamp = false))
        assertPt(1200f, 0f, VideoGeometry.videoToDisplay(0.5f, 0.1f, video, phoneLandscape, clamp = true))
        // And the other way round: portrait display in a landscape video, pillarboxed.
        val wide = PxSize(1600, 720)
        assertNull(VideoGeometry.videoToDisplay(0.05f, 0.5f, wide, phonePortrait, clamp = false))
        assertPt(540f, 1200f, VideoGeometry.videoToDisplay(0.5f, 0.5f, wide, phonePortrait, clamp = false))
    }

    @Test
    fun `the cutout area is part of the display and reachable`() {
        // The real size includes the cutout strip at the top; an app window (1080 x 2320 here) would not.
        val video = VideoGeometry.videoSize(phonePortrait, 1600)
        val top = VideoGeometry.videoToDisplay(0.5f, 0.02f, video, phonePortrait, clamp = false)
        assertPt(540f, 48f, top)
        val wrong = VideoGeometry.videoToDisplay(0.5f, 0.02f, video, PxSize(1080, 2320), clamp = false)
        assertTrue("an app window size would shift every point", wrong == null || Math.abs(wrong.y - 48f) > 1f)
    }

    @Test
    fun `out-of-range input is clamped or dropped`() {
        val video = PxSize(720, 1600)
        assertNull(VideoGeometry.videoToDisplay(-0.1f, 0.5f, video, phonePortrait, clamp = false))
        assertPt(0f, 1200f, VideoGeometry.videoToDisplay(-0.1f, 0.5f, video, phonePortrait, clamp = true))
        assertNull(VideoGeometry.videoToDisplay(Float.NaN, 0.5f, video, phonePortrait, clamp = true))
    }

    @Test
    fun `viewer normalises against the drawn picture and pulls bar points to the edge`() {
        val picture = Area(100f, 0f, 400f, 800f)
        assertPt(0.5f, 0.5f, VideoGeometry.viewToVideo(300f, 400f, picture), eps = 1e-4f)
        assertPt(0f, 0.5f, VideoGeometry.viewToVideo(50f, 400f, picture), eps = 1e-4f)
        assertPt(1f, 1f, VideoGeometry.viewToVideo(900f, 900f, picture), eps = 1e-4f)
        // Viewer and source agree: the centre of the picture is the centre of the display.
        val n = VideoGeometry.viewToVideo(300f, 400f, picture)
        assertPt(540f, 1200f, VideoGeometry.videoToDisplay(n.x, n.y, PxSize(720, 1600), phonePortrait, clamp = true))
    }

    @Test
    fun `whole display or one window`() {
        assertTrue(VideoGeometry.isWholeDisplay(PxSize(1080, 2400), phonePortrait))
        assertTrue(VideoGeometry.isWholeDisplay(PxSize(2400, 1080), phonePortrait))
        assertTrue(VideoGeometry.isWholeDisplay(PxSize(1081, 2400), phonePortrait))
        assertFalse(VideoGeometry.isWholeDisplay(PxSize(1080, 1200), phonePortrait))
    }
}
