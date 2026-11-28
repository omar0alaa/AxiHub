package dev.axihub.screen

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class GestureBuilderTest {
    private val g = GestureBuilder().apply { setBounds(PxSize(1080, 2400)) }
    private val produced = mutableListOf<GestureSegment>()

    private fun next(now: Long): GestureSegment? = g.next(now)?.also { produced += it; assertTrue("$it", GestureBuilder.withinLimits(it)) }

    private fun pt(x: Int, y: Int) = Pt(x.toFloat(), y.toFloat())

    @Test
    fun `a tap is a down that stays and then an up, as they arrive`() {
        g.touch(TouchAction.DOWN, 0, pt(100, 200), 0)
        val down = next(0)!!
        assertEquals(listOf(StrokePlan(0, listOf(pt(100, 200)), continues = false, willContinue = true)), down.strokes)
        assertEquals(1L, down.durationMs)
        g.completed(down.id)
        assertNull("nothing new to send", next(5))
        g.touch(TouchAction.UP, 0, pt(100, 200), 80)
        val up = next(80)!!
        assertEquals(listOf(StrokePlan(0, listOf(pt(100, 200)), continues = true, willContinue = false)), up.strokes)
        g.completed(up.id)
        assertFalse(g.busy)
    }

    @Test
    fun `down and up arriving together become one tap of tapMs`() {
        g.touch(TouchAction.DOWN, 0, pt(10, 10), 0)
        g.touch(TouchAction.UP, 0, pt(10, 10), 0)
        val tap = next(0)!!
        assertEquals(listOf(StrokePlan(0, listOf(pt(10, 10)), continues = false, willContinue = false)), tap.strokes)
        assertEquals(g.config.tapMs, tap.durationMs)
    }

    @Test
    fun `moves that arrive while a segment is in flight go out together as the next path`() {
        g.touch(TouchAction.DOWN, 0, pt(100, 100), 0)
        val down = next(0)!!
        g.touch(TouchAction.MOVE, 0, pt(100, 120), 5)
        g.touch(TouchAction.MOVE, 0, pt(100, 140), 10)
        g.touch(TouchAction.MOVE, 0, pt(100, 160), 15)
        assertNull("one segment in flight at a time", next(16))
        g.completed(down.id)
        val drag = next(20)!!
        val s = drag.strokes.single()
        assertTrue(s.continues && s.willContinue)
        // Starts exactly where the previous stroke ended, as continueStroke requires.
        assertEquals(listOf(pt(100, 100), pt(100, 120), pt(100, 140), pt(100, 160)), s.path)
        assertEquals(20L, drag.durationMs)
        g.completed(drag.id)
        g.touch(TouchAction.MOVE, 0, pt(100, 180), 22)
        val second = next(22)!!
        assertEquals(pt(100, 160), second.strokes.single().path.first())
        // Paced by the time since the last dispatch, but never shorter than minSegmentMs.
        assertEquals(g.config.minSegmentMs, second.durationMs)
        g.completed(second.id)
        g.touch(TouchAction.MOVE, 0, pt(100, 200), 1_000)
        assertEquals(g.config.maxSegmentMs, next(1_000)!!.durationMs)
    }

    @Test
    fun `a long press keeps the finger down until the up, and a lost up is lifted after the timeout`() {
        g.touch(TouchAction.DOWN, 0, pt(500, 500), 0)
        g.completed(next(0)!!.id)
        assertNull(next(5_000))
        assertTrue(g.busy)
        assertNull(next(g.config.pointerTimeoutMs - 1))
        val lift = next(g.config.pointerTimeoutMs)!!
        assertEquals(listOf(StrokePlan(0, listOf(pt(500, 500)), continues = true, willContinue = false)), lift.strokes)
        g.completed(lift.id)
        assertFalse(g.busy)
    }

    @Test
    fun `a cancelled segment loses its fingers until they go up, then a new down starts afresh`() {
        g.touch(TouchAction.DOWN, 0, pt(100, 100), 0)
        val down = next(0)!!
        g.cancelled(down.id)
        g.touch(TouchAction.MOVE, 0, pt(100, 300), 10)
        assertNull("moves of a lost finger are dropped", next(10))
        g.touch(TouchAction.UP, 0, pt(100, 300), 20)
        assertNull(next(20))
        assertFalse(g.busy)
        g.touch(TouchAction.DOWN, 0, pt(50, 50), 30)
        val again = next(30)!!
        assertFalse(again.strokes.single().continues)
    }

    @Test
    fun `a lost completion callback counts as a cancel after the deadline`() {
        g.touch(TouchAction.DOWN, 0, pt(100, 100), 0)
        next(0)!!
        g.touch(TouchAction.MOVE, 0, pt(100, 200), 10)
        assertFalse(g.tick(500))
        assertTrue(g.tick(1 + g.config.callbackTimeoutMs))
        // The finger is lost now: its move is not sent as a continuation that would fail.
        assertNull(next(1_100))
    }

    @Test
    fun `every finger that is down has a stroke in every segment`() {
        g.touch(TouchAction.DOWN, 0, pt(100, 100), 0)
        g.touch(TouchAction.DOWN, 1, pt(300, 100), 0)
        val down = next(0)!!
        assertEquals(listOf(0, 1), down.strokes.map { it.pointer })
        g.completed(down.id)
        g.touch(TouchAction.MOVE, 1, pt(300, 200), 16)
        val pinch = next(16)!!
        val still = pinch.strokes.first { it.pointer == 0 }
        assertEquals(listOf(pt(100, 100)), still.path)
        assertTrue(still.continues && still.willContinue)
        assertEquals(listOf(pt(300, 100), pt(300, 200)), pinch.strokes.first { it.pointer == 1 }.path)
        g.completed(pinch.id)
        g.touch(TouchAction.UP, 0, pt(100, 100), 30)
        val oneUp = next(30)!!
        assertFalse(oneUp.strokes.first { it.pointer == 0 }.willContinue)
        assertTrue(oneUp.strokes.first { it.pointer == 1 }.willContinue)
        g.completed(oneUp.id)
        g.touch(TouchAction.MOVE, 1, pt(300, 250), 40)
        assertEquals(listOf(1), next(40)!!.strokes.map { it.pointer })
    }

    @Test
    fun `a second finger going down joins the running gesture`() {
        g.touch(TouchAction.DOWN, 0, pt(100, 100), 0)
        g.completed(next(0)!!.id)
        g.touch(TouchAction.DOWN, 1, pt(400, 400), 50)
        val seg = next(50)!!
        assertEquals(StrokePlan(1, listOf(pt(400, 400)), continues = false, willContinue = true), seg.strokes.first { it.pointer == 1 })
        assertTrue(seg.strokes.first { it.pointer == 0 }.continues)
    }

    @Test
    fun `a quick second tap waits for the first one's up`() {
        g.touch(TouchAction.DOWN, 0, pt(10, 10), 0)
        val down = next(0)!!
        g.touch(TouchAction.UP, 0, pt(10, 10), 40)
        g.touch(TouchAction.DOWN, 0, pt(12, 12), 60)
        g.touch(TouchAction.UP, 0, pt(12, 12), 90)
        g.completed(down.id)
        val up = next(95)!!
        assertEquals(listOf(StrokePlan(0, listOf(pt(10, 10)), continues = true, willContinue = false)), up.strokes)
        g.completed(up.id)
        val second = next(100)!!
        assertEquals(listOf(StrokePlan(0, listOf(pt(12, 12)), continues = false, willContinue = false)), second.strokes)
        g.completed(second.id)
        assertFalse(g.busy)
    }

    @Test
    fun `downs outside the picture, a cancel before anything was sent, and an eleventh finger are ignored`() {
        g.touch(TouchAction.DOWN, 0, null, 0)
        assertFalse(g.busy)
        g.touch(TouchAction.DOWN, 0, pt(1, 1), 0)
        g.touch(TouchAction.CANCEL, 0, null, 1)
        assertNull(next(1))
        assertFalse(g.busy)
        for (i in 0..10) g.touch(TouchAction.DOWN, i, pt(10 * i + 1, 10), 0)
        assertEquals(10, next(0)!!.strokes.size)
    }

    @Test
    fun `release lifts every finger still down`() {
        g.touch(TouchAction.DOWN, 0, pt(100, 100), 0)
        g.touch(TouchAction.DOWN, 1, pt(200, 100), 0)
        next(0)!!
        val lift = g.release()!!
        assertEquals(2, lift.strokes.size)
        assertTrue(lift.strokes.all { it.continues && !it.willContinue })
        assertFalse(g.busy)
        assertNull(g.release())
    }

    @Test
    fun `long paths are thinned, keeping both ends`() {
        val points = (0 until 100).map { pt(it, it) }.toMutableList()
        GestureBuilder.thin(points, 24)
        assertEquals(24, points.size)
        assertEquals(pt(0, 0), points.first())
        assertEquals(pt(99, 99), points.last())
        g.touch(TouchAction.DOWN, 0, pt(0, 0), 0)
        val down = next(0)!!
        for (i in 1..200) g.touch(TouchAction.MOVE, 0, pt(i, i), i.toLong())
        g.completed(down.id)
        val seg = next(201)!!
        assertTrue(seg.strokes.single().path.size <= g.config.maxPathPoints + 1)
        assertEquals(pt(200, 200), seg.strokes.single().path.last())
    }

    @Test
    fun `a wheel notch down moves the finger up, then holds still before lifting so nothing flings`() {
        g.scroll(pt(540, 1200), 0f, 1f)
        val move = next(0)!!
        val s = move.strokes.single()
        assertEquals(GestureBuilder.SCROLL_POINTER, s.pointer)
        assertTrue(!s.continues && s.willContinue)
        assertEquals(pt(540, 1200), s.path.first())
        assertEquals(1200f - g.config.scrollStepPx, s.path.last().y, 0.01f)
        assertEquals(g.config.scrollMoveMs, move.durationMs)
        assertNull(next(10))
        g.completed(move.id)
        val hold = next(130)!!
        assertEquals(StrokePlan(GestureBuilder.SCROLL_POINTER, listOf(s.path.last()), continues = true, willContinue = false), hold.strokes.single())
        assertEquals(g.config.scrollHoldMs, hold.durationMs)
        g.completed(hold.id)
        assertFalse(g.busy)
    }

    @Test
    fun `a scroll near the edge is moved so its whole travel fits, and is ignored while a finger is down`() {
        // Showing more below near the top edge: the finger has to travel up from lower down.
        g.scroll(pt(540, 10), 0f, 2f)
        val s = next(0)!!.strokes.single()
        assertEquals(g.config.edgeMarginPx, s.path.last().y, 0.01f)
        assertEquals(2 * g.config.scrollStepPx, s.path.first().y - s.path.last().y, 0.01f)
        val g2 = GestureBuilder().apply { setBounds(PxSize(1080, 2400)) }
        g2.touch(TouchAction.DOWN, 0, pt(5, 5), 0)
        g2.scroll(pt(540, 1200), 0f, 1f)
        val only = g2.next(0)!!
        assertEquals(listOf(0), only.strokes.map { it.pointer })
    }

    @Test
    fun `fitting a travel keeps both ends inside`() {
        assertEquals(400f to 100f, GestureBuilder.fitTravel(150f, -300f, 100f, 1000f))
        assertEquals(700f to 1000f, GestureBuilder.fitTravel(950f, 300f, 100f, 1000f))
        assertEquals(500f to 200f, GestureBuilder.fitTravel(500f, -300f, 100f, 1000f))
    }

    @Test
    fun `stamped moves are replayed at the viewer's pace, not the arrival's`() {
        g.touch(TouchAction.DOWN, 0, pt(100, 100), now = 0, tMs = 5_000)
        val down = next(0)!!
        // Three moves made 30 ms apart arrive together.
        g.touch(TouchAction.MOVE, 0, pt(100, 130), now = 3, tMs = 5_030)
        g.touch(TouchAction.MOVE, 0, pt(100, 160), now = 3, tMs = 5_060)
        g.touch(TouchAction.MOVE, 0, pt(100, 190), now = 3, tMs = 5_090)
        g.completed(down.id)
        // Arrival time would say 8 ms (the minimum); the viewer took 90 ms.
        assertEquals(90L, next(4)!!.durationMs)
    }

    @Test
    fun `a whole stamped swipe that arrives at once keeps its duration, so its fling survives`() {
        g.touch(TouchAction.DOWN, 0, pt(500, 1500), now = 0, tMs = 100)
        g.touch(TouchAction.MOVE, 0, pt(500, 1200), now = 0, tMs = 160)
        g.touch(TouchAction.MOVE, 0, pt(500, 900), now = 0, tMs = 220)
        g.touch(TouchAction.UP, 0, pt(500, 800), now = 0, tMs = 280)
        val swipe = next(0)!!
        val s = swipe.strokes.single()
        assertTrue(!s.continues && !s.willContinue)
        assertEquals(4, s.path.size)
        assertEquals(180L, swipe.durationMs)
        // A stamped tap: its real length, at least minTapMs.
        val g2 = GestureBuilder()
        g2.touch(TouchAction.DOWN, 0, pt(1, 1), now = 0, tMs = 1_000)
        g2.touch(TouchAction.UP, 0, pt(1, 1), now = 0, tMs = 1_120)
        assertEquals(120L, g2.next(0)!!.durationMs)
        val g3 = GestureBuilder()
        g3.touch(TouchAction.DOWN, 0, pt(1, 1), now = 0, tMs = 1_000)
        g3.touch(TouchAction.UP, 0, pt(1, 1), now = 0, tMs = 1_000)
        assertEquals(g3.config.minTapMs, g3.next(0)!!.durationMs)
    }

    @Test
    fun `stamps that jump are clamped, stamps that go backwards or are missing fall back to arrival times`() {
        g.touch(TouchAction.DOWN, 0, pt(100, 100), now = 0, tMs = 1_000)
        g.completed(next(0)!!.id)
        // The viewer paused (or its clock jumped): at most maxTimedSegmentMs.
        g.touch(TouchAction.MOVE, 0, pt(100, 200), now = 10, tMs = 60_000)
        val jumped = next(10)!!
        assertEquals(g.config.maxTimedSegmentMs, jumped.durationMs)
        g.completed(jumped.id)
        // Backwards: arrival pacing (30 ms since the last dispatch).
        g.touch(TouchAction.MOVE, 0, pt(100, 300), now = 40, tMs = 59_000)
        val back = next(40)!!
        assertEquals(30L, back.durationMs)
        g.completed(back.id)
        // The backwards stamp is the new reference: the next one is paced from it.
        g.touch(TouchAction.MOVE, 0, pt(100, 400), now = 41, tMs = 59_040)
        val resumed = next(41)!!
        assertEquals(40L, resumed.durationMs)
        g.completed(resumed.id)
        // An unstamped event in the segment: arrival pacing again.
        g.touch(TouchAction.MOVE, 0, pt(100, 500), now = 61, tMs = null)
        assertEquals(20L, next(61)!!.durationMs)
    }

    @Test
    fun `plans outside Android's limits are recognised`() {
        // next() checks every plan it returns against these limits (see the helper above).
        val ok = GestureSegment(1, listOf(StrokePlan(0, listOf(pt(1, 1)), continues = false, willContinue = true)), 1)
        assertTrue(GestureBuilder.withinLimits(ok))
        assertFalse(GestureBuilder.withinLimits(ok.copy(durationMs = 0)))
        assertFalse(GestureBuilder.withinLimits(ok.copy(durationMs = 60_001)))
        assertFalse(GestureBuilder.withinLimits(ok.copy(strokes = List(21) { i -> StrokePlan(i, listOf(pt(1, 1)), false, true) })))
        assertFalse(GestureBuilder.withinLimits(ok.copy(strokes = listOf(StrokePlan(0, listOf(Pt(-1f, 0f)), false, true)))))
        assertFalse(GestureBuilder.withinLimits(ok.copy(strokes = listOf(ok.strokes[0], ok.strokes[0]))))
        assertTrue(produced.isEmpty())
    }
}
