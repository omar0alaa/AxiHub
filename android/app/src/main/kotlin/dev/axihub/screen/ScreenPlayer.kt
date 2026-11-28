package dev.axihub.screen

import android.os.SystemClock
import android.view.Surface
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/** What a viewer measures, once a second. */
data class ScreenStats(
    /** Frames drawn per second. */
    val fps: Float = 0f,
    /** Video received, kilobits per second. */
    val kbps: Int = 0,
    /**
     * Average capture-to-display time in ms over the last second, when the two clocks are
     * comparable (the loopback harness, on one device); null otherwise.
     */
    val latencyMs: Int? = null,
    val size: PxSize? = null,
    val keyFrames: Int = 0,
    val keyframeRequests: Int = 0,
    val audioPackets: Int = 0,
    val packets: Long = 0,
)

/**
 * A viewer's player for one session: the [ScreenPacketSink] the core (or the loopback) feeds,
 * with the H.264 decoder and, when audio packets arrive, Opus playback. The view attaches its
 * Surface with [attach]. [requestKeyframe] is called on start and after decoder trouble; the
 * viewer wires it to `screen_request_keyframe`.
 *
 * [sessionId] null accepts packets of any session (the loopback harness).
 */
class ScreenPlayer(
    private val sessionId: String?,
    private val requestKeyframe: () -> Unit,
    private val log: (String) -> Unit = {},
) : ScreenPacketSink {
    private val _videoSize = MutableStateFlow<PxSize?>(null)
    /** The decoded picture's size (the view letterboxes to it). */
    val videoSize: StateFlow<PxSize?> = _videoSize.asStateFlow()

    private val _stats = MutableStateFlow(ScreenStats())
    val stats: StateFlow<ScreenStats> = _stats.asStateFlow()

    private val _ended = MutableStateFlow(false)
    val ended: StateFlow<Boolean> = _ended.asStateFlow()

    private val lock = Any()
    private var windowStart = SystemClock.elapsedRealtime()
    private var frames = 0
    private var bytes = 0L
    private var latencySum = 0L
    private var latencyCount = 0
    private var keyFrames = 0
    private var keyframeRequests = 0
    private var audioPackets = 0
    private var packets = 0L

    private val decoder = VideoDecoder(
        requestKeyframe = {
            synchronized(lock) { keyframeRequests++ }
            requestKeyframe()
        },
        onVideoSize = { _videoSize.value = it },
        onRendered = ::rendered,
        log = log,
    )
    private val sound = OpusPlayer(log)

    @Volatile private var started = false
    @Volatile private var released = false

    fun start() {
        if (started || released) return
        started = true
        decoder.start()
    }

    /** The size the session reported, so the view has the right shape before the first frame. */
    fun expect(size: PxSize?) {
        decoder.hint = size
        if (size != null && _videoSize.value == null) _videoSize.value = size
    }

    /** The view's surface, or null when it goes (blocks until the decoder let go of it). */
    fun attach(surface: Surface?) {
        if (surface != null) start()
        decoder.setSurface(surface)
    }

    /** Stops decoding and playing for good; later packets are ignored. */
    fun release() {
        released = true
        started = false
        decoder.stop()
        sound.stop()
    }

    override fun video(sessionId: String, config: Boolean, key: Boolean, ptsUs: Long, data: ByteArray) {
        if (!accepts(sessionId)) return
        if (!started) start()
        synchronized(lock) {
            bytes += data.size
            packets++
            if (key) keyFrames++
        }
        decoder.offer(VideoPacket(config, key, ptsUs, data))
        roll()
    }

    override fun audio(sessionId: String, ptsUs: Long, data: ByteArray) {
        if (!accepts(sessionId)) return
        synchronized(lock) { audioPackets++ }
        sound.offer(ptsUs, data)
    }

    override fun ended(sessionId: String) {
        if (!accepts(sessionId)) return
        _ended.value = true
    }

    private fun accepts(id: String) = !released && (sessionId == null || sessionId == id)

    private fun rendered(ptsUs: Long, renderedUs: Long) {
        synchronized(lock) {
            frames++
            val latency = renderedUs - ptsUs
            // Only meaningful when both ends share the clock (one device); otherwise left out.
            if (latency in 0..MAX_PLAUSIBLE_LATENCY_US) {
                latencySum += latency
                latencyCount++
            }
        }
        roll()
    }

    private fun roll() {
        val now = SystemClock.elapsedRealtime()
        val next = synchronized(lock) {
            val span = now - windowStart
            if (span < 1000) return
            val s = ScreenStats(
                fps = frames * 1000f / span,
                kbps = (bytes * 8 / span).toInt(),
                latencyMs = if (latencyCount > 0) (latencySum / latencyCount / 1000).toInt() else null,
                size = _videoSize.value,
                keyFrames = keyFrames,
                keyframeRequests = keyframeRequests,
                audioPackets = audioPackets,
                packets = packets,
            )
            windowStart = now
            frames = 0
            bytes = 0
            latencySum = 0
            latencyCount = 0
            s
        }
        _stats.value = next
    }

    companion object {
        private const val MAX_PLAUSIBLE_LATENCY_US = 5_000_000L
    }
}
