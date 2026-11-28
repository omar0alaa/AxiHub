package dev.axihub.screen

/**
 * Decides, for each packet a viewer receives, whether the decoder takes it (pure).
 *
 * A decoder can only start from parameter sets followed by a key frame. So after a start, an
 * error, a dropped backlog or new parameter sets, delta frames are skipped until the next key
 * frame, and the viewer asks the source for one (at most every [retryMs]: the source sends the
 * config again before every key frame, so one request is enough when it gets through).
 */
class DecodeGate(private val clock: () -> Long, private val retryMs: Long = KEYFRAME_RETRY_MS) {
    enum class Action {
        /** New parameter sets: (re)configure the decoder with them. */
        CONFIGURE,
        DECODE,
        SKIP,
    }

    data class Decision(val action: Action, val requestKeyframe: Boolean)

    /** The parameter sets the decoder runs with, or null. */
    var config: ByteArray? = null
        private set
    var waitingForKey = true
        private set
    private var lastRequest = Long.MIN_VALUE / 2
    private var startRequested = false

    fun onPacket(isConfig: Boolean, key: Boolean, data: ByteArray): Decision {
        if (isConfig) {
            if (config?.contentEquals(data) == true) return Decision(Action.SKIP, false)
            config = data
            waitingForKey = true
            return Decision(Action.CONFIGURE, false)
        }
        if (config == null) return Decision(Action.SKIP, askOnce())
        if (key) {
            waitingForKey = false
            return Decision(Action.DECODE, false)
        }
        return if (waitingForKey) Decision(Action.SKIP, askOnce()) else Decision(Action.DECODE, false)
    }

    /** The viewer starts: ask for a key frame at once. */
    fun onStart(): Boolean {
        if (startRequested) return false
        startRequested = true
        return askOnce()
    }

    /** The decoder failed and was released: it needs parameter sets and a key frame again. */
    fun onDecoderError(): Boolean {
        config = null
        waitingForKey = true
        return askOnce()
    }

    /** The decoder needs a new start on the same parameter sets (a new surface, a dropped backlog). */
    fun onRestart(): Boolean {
        waitingForKey = true
        return askOnce()
    }

    /** Forget the parameter sets too (the decoder was released with its surface). */
    fun onReleased() {
        config = null
        waitingForKey = true
    }

    private fun askOnce(): Boolean {
        val now = clock()
        if (now - lastRequest < retryMs) return false
        lastRequest = now
        return true
    }

    companion object {
        const val KEYFRAME_RETRY_MS = 500L
        /** Packets waiting for the decoder beyond which the viewer drops to the next key frame (about a second). */
        const val MAX_BACKLOG = 30
    }
}

/**
 * The loopback harness's artificial losses, behaving like the core's rule (docs/10): once a
 * video packet is dropped, everything up to the next key frame is dropped too and a key frame is
 * requested. Config packets always pass (they are tiny and the core keeps them). Pure.
 */
class LoopbackPolicy(private val dropPercent: () -> Int, private val random: () -> Double) {
    data class Admit(val pass: Boolean, val requestKeyframe: Boolean)

    private var dropping = false
    var dropped = 0
        private set

    fun video(config: Boolean, key: Boolean): Admit {
        if (config) return Admit(true, false)
        if (dropping && !key) {
            dropped++
            return Admit(false, false)
        }
        dropping = false
        val p = dropPercent().coerceIn(0, 100)
        if (p > 0 && random() * 100 < p) {
            dropping = true
            dropped++
            return Admit(false, true)
        }
        return Admit(true, false)
    }

    fun reset() {
        dropping = false
        dropped = 0
    }
}
