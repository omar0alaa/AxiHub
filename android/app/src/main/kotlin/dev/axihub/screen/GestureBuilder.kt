package dev.axihub.screen

import kotlin.math.abs
import kotlin.math.max

/** One pointer's path in a [GestureSegment], in display pixels. */
data class StrokePlan(
    val pointer: Int,
    /** At least one point. A continued stroke starts exactly where the pointer's last stroke ended. */
    val path: List<Pt>,
    /** Continues the pointer's stroke from the previous segment (`StrokeDescription.continueStroke`). */
    val continues: Boolean,
    /** The pointer stays down after this segment (`willContinue`). */
    val willContinue: Boolean,
)

/** One `dispatchGesture` call: a stroke for every pointer that is down, all with one duration. */
data class GestureSegment(val id: Long, val strokes: List<StrokePlan>, val durationMs: Long)

/**
 * Turns the viewer's touch events into accessibility gestures (pure; the service converts the
 * plans into `GestureDescription`s).
 *
 * How Android injects them (AOSP `MotionEventInjector`, `GestureDescription`): a gesture is up to
 * 20 strokes and 60 s; a stroke marked `willContinue` keeps its pointer down when the gesture
 * ends, and the next gesture may continue it, but only from the exact point where it ended. A new
 * gesture that arrives while the previous one is still being played cancels it, and a
 * continuation then no longer matches. So this builder keeps one segment in flight at a time:
 * moves that arrive meanwhile are collected and sent as the next segment's path once the system
 * reports the previous one completed. Every pointer that is down gets a stroke in every segment
 * (a gesture that leaves out a pointer lifts it). A pointer stays down as long as no new event
 * arrives (a long press), up to [Config.pointerTimeoutMs], after which it is lifted: a lost `up`
 * never leaves a finger on the screen.
 *
 * Timing: when the viewer stamps its touches (`t_ms`), a segment lasts as long as the time the
 * viewer took between the last event already sent and the newest one in the segment (between
 * [Config.minSegmentMs] and [Config.maxTimedSegmentMs]), so a drag is replayed at the pace it was
 * made, whatever the network did; a whole swipe that arrives at once is one stroke as long as the
 * swipe took (so its fling speed survives). Without stamps, or when they go backwards, a segment
 * lasts as long as the time since the previous one was sent (between [Config.minSegmentMs] and
 * [Config.maxSegmentMs]), and down and up of a tap that arrive together become one stroke of
 * [Config.tapMs].
 *
 * Not thread-safe: the service drives it from one thread.
 */
class GestureBuilder(val config: Config = Config()) {
    data class Config(
        val minSegmentMs: Long = 8,
        val maxSegmentMs: Long = 50,
        /** A tap whose down and up arrive together, unstamped. Apps see shorter ones as taps too, but 50 ms is safe. */
        val tapMs: Long = 50,
        /** A stamped segment lasts at most this long (the viewer paused, or its clock jumped). */
        val maxTimedSegmentMs: Long = 250,
        /** A stamped stroke that starts and ends in one segment (a tap or a whole swipe) lasts between these. */
        val minTapMs: Long = 20,
        val maxTapMs: Long = 5_000,
        /** A pointer with no event for this long is lifted. */
        val pointerTimeoutMs: Long = 10_000,
        /** A segment whose completion is not reported this long after it should have ended counts as cancelled. */
        val callbackTimeoutMs: Long = 1_000,
        /** `GestureDescription.getMaxStrokeCount()` is 20; ten fingers is plenty. */
        val maxPointers: Int = 10,
        /** Points kept per stroke per segment; more are thinned out evenly. */
        val maxPathPoints: Int = 24,
        /** Finger travel per wheel notch, in display pixels (the service sets it from the density). */
        val scrollStepPx: Float = 160f,
        val scrollMoveMs: Long = 120,
        /** Holding still after the scroll's move, longer than the velocity tracker's window, so it does not fling. */
        val scrollHoldMs: Long = 110,
        /** One scroll moves the finger at most this share of the display's side. */
        val scrollMaxShare: Float = 0.6f,
        /** Distance kept from the display's edges, so a scroll does not start a system edge gesture. */
        val edgeMarginPx: Float = 48f,
    )

    private class Pointer(val id: Int, var lastEventAt: Long) {
        /** Where the last dispatched stroke ended; null until the down has been dispatched. */
        var last: Pt? = null
        val pending = ArrayList<Pt>()
        var upPending = false
        /** The system cancelled its gesture: it is no longer down; its moves are ignored until it goes up. */
        var lost = false
        /** The same pointer id going down again before this one's up was sent (a quick double tap). */
        var successor: Pointer? = null
    }

    private val pointers = LinkedHashMap<Int, Pointer>()
    private var inFlight: GestureSegment? = null
    private var inFlightDeadline = 0L
    private var lastDispatchAt = 0L
    private var nextId = 1L
    private var bounds = PxSize(0, 0)

    // The viewer's stamps (t_ms) of the events waiting to be sent, and of the last one sent.
    private var pendingFirstT: Long? = null
    private var pendingLastT: Long? = null
    private var pendingUnstamped = false
    private var lastSentT: Long? = null

    /** A scroll's segments, sent one after the other (pointer [SCROLL_POINTER]). */
    private val script = ArrayDeque<GestureSegment>()
    private var scrollAt: Pt? = null
    private var scrollDx = 0f
    private var scrollDy = 0f

    /** True while a finger is down, a segment is in flight, or a scroll is queued: the caller keeps ticking. */
    val busy get() = pointers.isNotEmpty() || inFlight != null || script.isNotEmpty() || scrollAt != null

    /** The display size in its current rotation, for keeping scrolls on the screen. */
    fun setBounds(size: PxSize) {
        bounds = size
    }

    /**
     * A touch event, already mapped to display pixels ([at] null: it fell outside the picture).
     * [tMs] is the viewer's stamp (`t_ms`), when it sent one.
     */
    fun touch(action: TouchAction, pointer: Int, at: Pt?, now: Long, tMs: Long? = null) {
        val head = pointers[pointer]
        val p = head?.successor ?: head
        when (action) {
            TouchAction.DOWN -> {
                if (at == null) return
                if (p != null && !p.lost && !p.upPending) {
                    // A second down for a pointer that is down: treat it as a move.
                    addPoint(p, at, now)
                    stamp(tMs)
                    return
                }
                if (p != null && !p.lost) {
                    // Down again before the last up was sent: it follows once the up is out.
                    if (p === head) {
                        head.successor = Pointer(pointer, now).also { it.pending += at }
                        stamp(tMs)
                    }
                    return
                }
                if (head == null && pointers.size >= config.maxPointers) return
                // A finger going down cancels a scroll in progress.
                script.clear()
                scrollAt = null
                pointers[pointer] = Pointer(pointer, now).also { it.pending += at }
                stamp(tMs)
            }
            TouchAction.MOVE -> {
                if (p == null || p.lost || p.upPending || at == null) return
                addPoint(p, at, now)
                stamp(tMs)
            }
            TouchAction.UP, TouchAction.CANCEL -> {
                if (p == null) return
                if (p.lost || (p.last == null && action == TouchAction.CANCEL)) {
                    // Lost: it is not down any more. Cancelled before it reached the screen: nothing to undo.
                    if (p === head) pointers.remove(pointer) else head?.successor = null
                    return
                }
                // Accessibility gestures cannot send ACTION_CANCEL: a cancel lifts where the finger is.
                if (action == TouchAction.UP && at != null) addPoint(p, at, now)
                p.upPending = true
                p.lastEventAt = now
                stamp(tMs)
            }
        }
    }

    private fun stamp(t: Long?) {
        if (t == null) {
            pendingUnstamped = true
            return
        }
        val last = pendingLastT
        // Going backwards within one segment: the stamps cannot be trusted for it.
        if (last != null && t < last) pendingUnstamped = true
        if (pendingFirstT == null) pendingFirstT = t
        pendingLastT = if (last == null) t else maxOf(last, t)
    }

    /**
     * The viewer's time the pending events span: from the last event sent (when a stroke
     * continues) or from the first pending one (a stroke that starts here). Null when any event
     * was unstamped or the stamps go backwards: the caller falls back to arrival times.
     */
    private fun stampedSpan(continuing: Boolean): Long? {
        if (pendingUnstamped) return null
        val last = pendingLastT ?: return null
        val start = (if (continuing) lastSentT else pendingFirstT) ?: return null
        return (last - start).takeIf { it >= 0 }
    }

    private fun consumeStamps() {
        lastSentT = when {
            pendingUnstamped -> null
            pendingLastT != null -> pendingLastT
            else -> lastSentT
        }
        pendingFirstT = null
        pendingLastT = null
        pendingUnstamped = false
    }

    private fun addPoint(p: Pointer, at: Pt, now: Long) {
        p.lastEventAt = now
        val prev = p.pending.lastOrNull() ?: p.last
        if (prev != null && prev.x == at.x && prev.y == at.y) return
        p.pending += at
        if (p.pending.size > config.maxPathPoints) thin(p.pending, config.maxPathPoints)
    }

    /** A wheel or touchpad scroll at [at] (display pixels), [dx] and [dy] in notches. Ignored while a finger is down. */
    fun scroll(at: Pt, dx: Float, dy: Float) {
        if (pointers.isNotEmpty() || (dx == 0f && dy == 0f) || dx.isNaN() || dy.isNaN()) return
        scrollAt = at
        scrollDx += dx
        scrollDy += dy
    }

    /** The next segment to dispatch, or null when nothing is to be sent or one is still in flight. */
    fun next(now: Long): GestureSegment? {
        if (inFlight != null) return null
        // Fingers that went quiet for too long are lifted where they are.
        for (p in pointers.values) {
            if (!p.lost && !p.upPending && p.last != null && now - p.lastEventAt >= config.pointerTimeoutMs) p.upPending = true
        }
        pointers.values.removeAll { it.lost && it.upPending }
        val live = pointers.values.filter { !it.lost }
        if (live.isEmpty()) {
            if (script.isEmpty()) planScroll()
            return script.removeFirstOrNull()?.also { dispatched(it, now) }
        }
        if (live.none { it.last == null || it.pending.isNotEmpty() || it.upPending }) return null

        val strokes = live.map { p ->
            val last = p.last
            if (last == null) {
                StrokePlan(p.id, p.pending.toList(), continues = false, willContinue = !p.upPending)
            } else {
                StrokePlan(p.id, listOf(last) + p.pending, continues = true, willContinue = !p.upPending)
            }
        }
        val moves = strokes.any { s -> s.path.any { it != s.path.first() } }
        val quickTap = strokes.any { !it.continues && !it.willContinue }
        val stamped = stampedSpan(continuing = strokes.any { it.continues })
        val paced = stamped?.coerceIn(config.minSegmentMs, config.maxTimedSegmentMs)
            ?: (now - lastDispatchAt).coerceIn(config.minSegmentMs, config.maxSegmentMs)
        val duration = when {
            quickTap && stamped != null -> stamped.coerceIn(config.minTapMs, config.maxTapMs)
            quickTap -> max(config.tapMs, if (moves) paced else 0L)
            !moves -> 1L
            else -> paced
        }
        consumeStamps()
        val segment = GestureSegment(nextId++, strokes, duration)
        for (p in live) {
            p.last = (p.pending.lastOrNull() ?: p.last)
            p.pending.clear()
            // Lifted in this segment: gone, or replaced by its next down.
            if (p.upPending) p.successor?.let { pointers[p.id] = it } ?: pointers.remove(p.id)
        }
        dispatched(segment, now)
        return segment
    }

    private fun dispatched(segment: GestureSegment, now: Long) {
        inFlight = segment
        lastDispatchAt = now
        inFlightDeadline = now + segment.durationMs + config.callbackTimeoutMs
    }

    /** The system reported the segment completed. */
    fun completed(id: Long) {
        if (inFlight?.id == id) inFlight = null
    }

    /**
     * The system cancelled the segment (someone touched the screen, or another gesture won).
     * Its pointers are no longer down: their remaining moves are dropped until their next down.
     */
    fun cancelled(id: Long) {
        val seg = inFlight ?: return
        if (seg.id != id) return
        inFlight = null
        script.clear()
        // The lost fingers' pending moves are dropped: so are their stamps.
        pendingFirstT = null
        pendingLastT = null
        pendingUnstamped = false
        lastSentT = null
        for (s in seg.strokes) {
            if (!s.willContinue) continue
            pointers[s.pointer]?.let { it.lost = true; it.pending.clear() }
        }
    }

    /** Housekeeping: a lost completion callback. Returns true when the caller should try [next]. */
    fun tick(now: Long): Boolean {
        val seg = inFlight
        if (seg != null && now >= inFlightDeadline) cancelled(seg.id)
        return inFlight == null && busy
    }

    /**
     * The session ended: a segment that lifts every finger still down, or null. The builder is
     * empty afterwards. Sent even while another segment is in flight (the system then cancels
     * both, which lifts the fingers too).
     */
    fun release(): GestureSegment? {
        val down = pointers.values.filter { !it.lost && it.last != null }
        val strokes = down.map { p -> StrokePlan(p.id, listOf(p.last!!), continues = true, willContinue = false) }
        pointers.clear()
        script.clear()
        pendingFirstT = null
        pendingLastT = null
        pendingUnstamped = false
        lastSentT = null
        scrollAt = null
        scrollDx = 0f
        scrollDy = 0f
        inFlight = null
        return if (strokes.isEmpty()) null else GestureSegment(nextId++, strokes, 1L)
    }

    /** Builds the two segments of a queued scroll: move, then hold still and lift. */
    private fun planScroll() {
        val at = scrollAt ?: return
        val dx = scrollDx
        val dy = scrollDy
        scrollAt = null
        scrollDx = 0f
        scrollDy = 0f
        val w = bounds.width.toFloat()
        val h = bounds.height.toFloat()
        if (w <= 0f || h <= 0f) return
        // Showing what is further down means moving the finger up.
        val travelX = (-dx * config.scrollStepPx).coerceIn(-w * config.scrollMaxShare, w * config.scrollMaxShare)
        val travelY = (-dy * config.scrollStepPx).coerceIn(-h * config.scrollMaxShare, h * config.scrollMaxShare)
        if (abs(travelX) < 1f && abs(travelY) < 1f) return
        val m = config.edgeMarginPx
        val (sx, ex) = fitTravel(at.x, travelX, m, w - m)
        val (sy, ey) = fitTravel(at.y, travelY, m, h - m)
        val start = Pt(sx, sy)
        val end = Pt(ex, ey)
        script += GestureSegment(nextId++, listOf(StrokePlan(SCROLL_POINTER, listOf(start, end), continues = false, willContinue = true)), config.scrollMoveMs)
        script += GestureSegment(nextId++, listOf(StrokePlan(SCROLL_POINTER, listOf(end), continues = true, willContinue = false)), config.scrollHoldMs)
    }

    companion object {
        /** The pointer a scroll's strokes use; the viewer's pointers are 0 and up. */
        const val SCROLL_POINTER = -1

        /** Start and end on one axis for a travel from [from], moved so both stay in [lo]..[hi]. */
        internal fun fitTravel(from: Float, travel: Float, lo: Float, hi: Float): Pair<Float, Float> {
            if (hi <= lo) return from to from
            val t = travel.coerceIn(-(hi - lo), hi - lo)
            var s = from.coerceIn(lo, hi)
            var e = s + t
            if (e < lo) { s += lo - e; e = lo }
            if (e > hi) { s -= e - hi; e = hi }
            return s.coerceIn(lo, hi) to e
        }

        /** Keeps [max] points of [points]: the first, the last, and evenly spaced ones between. */
        internal fun thin(points: MutableList<Pt>, max: Int) {
            if (points.size <= max || max < 2) return
            val n = points.size
            val kept = (0 until max).map { i -> points[(i.toLong() * (n - 1) / (max - 1)).toInt()] }
            points.clear()
            points.addAll(kept)
        }

        /** The gesture's longest allowed duration, so a caller can sanity-check a plan. */
        fun withinLimits(segment: GestureSegment, maxStrokes: Int = 20, maxDurationMs: Long = 60_000): Boolean =
            segment.strokes.size in 1..maxStrokes && segment.durationMs in 1..maxDurationMs &&
                segment.strokes.all { s -> s.path.isNotEmpty() && s.path.all { it.x >= 0f && it.y >= 0f } } &&
                segment.strokes.map { it.pointer }.toSet().size == segment.strokes.size
    }
}
