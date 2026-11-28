package dev.axihub.screen

/*
 * "Screen without debugging" (docs/10-phase3-contract.md, section of that name) as plain Kotlin.
 *
 * These are the engine's own types, one-to-one with the contract, so the engine builds and is
 * tested without the generated core bindings. A thin adapter maps them to the generated types
 * (dev.axihub.core) when the core carries the packets; nothing in this package imports them.
 * Names follow the contract (snake_case there, camelCase here).
 */

/** `ScreenRequest`: what a viewer asks of a source. */
data class ScreenRequest(
    /** Longest side of the video in pixels. */
    val maxSize: Int = DEFAULT_MAX_SIZE,
    val maxFps: Int = DEFAULT_MAX_FPS,
    /** Bits per second. */
    val bitrate: Int = DEFAULT_BITRATE,
    /** Ask for the device's sound too. */
    val audio: Boolean = false,
    /** Ask to send input. */
    val control: Boolean = true,
) {
    /** The same request with every value inside what this engine can do (0 or less means the default). */
    fun sanitized(): ScreenRequest = copy(
        maxSize = if (maxSize <= 0) DEFAULT_MAX_SIZE else maxSize.coerceIn(MIN_SIZE, MAX_SIZE),
        maxFps = if (maxFps <= 0) DEFAULT_MAX_FPS else maxFps.coerceIn(1, MAX_FPS),
        bitrate = if (bitrate <= 0) DEFAULT_BITRATE else bitrate.coerceIn(MIN_BITRATE, MAX_BITRATE),
    )

    companion object {
        const val DEFAULT_MAX_SIZE = 1600
        const val DEFAULT_MAX_FPS = 30
        const val DEFAULT_BITRATE = 6_000_000
        const val MIN_SIZE = 320
        const val MAX_SIZE = 4096
        const val MAX_FPS = 60
        const val MIN_BITRATE = 250_000
        const val MAX_BITRATE = 40_000_000
    }
}

enum class ScreenRole { VIEWER, SOURCE }

/** `ScreenSession.state`. */
enum class ScreenState { REQUESTING, AWAITING_CONSENT, STARTING, LIVE, ENDED }

/** `ScreenSession.control`: what the source will accept. */
enum class ScreenControl { NONE, TOUCH }

/** `ScreenSession`. */
data class ScreenSession(
    val id: String,
    /** The other device's id (`DeviceId`). */
    val peer: String,
    val role: ScreenRole,
    val state: ScreenState,
    /** Of the video, 0 until live. */
    val width: Int = 0,
    val height: Int = 0,
    /** 0, 90, 180 or 270: the source display's rotation. The video is already upright. */
    val rotation: Int = 0,
    val codec: String = CODEC_H264,
    /** Sound is part of the stream. */
    val audio: Boolean = false,
    val control: ScreenControl = ScreenControl.NONE,
    /** Why it ended, when not by the viewer. */
    val error: String? = null,
    /** Milliseconds since the epoch. */
    val startedAt: Long = 0,
) {
    companion object {
        const val CODEC_H264 = "h264"
    }
}

enum class TouchAction { DOWN, MOVE, UP, CANCEL }

/** `ScreenInput.key`. */
enum class ScreenKey { BACK, HOME, RECENTS, NOTIFICATIONS, LOCK, VOLUME_UP, VOLUME_DOWN }

/** `ScreenInput`. Coordinates are 0..1 of the video (x to the right, y down). */
sealed interface ScreenInput {
    /**
     * [tMs]: the time of the touch on the viewer's monotonic clock (`t_ms`). Only differences
     * within a session mean anything; the source replays drags at that pace, and falls back to
     * arrival times when it is null.
     */
    data class Touch(val action: TouchAction, val pointer: Int, val x: Float, val y: Float, val tMs: Long? = null) : ScreenInput

    /**
     * A mouse wheel or touchpad scroll at x, y. dx and dy are wheel notches (fractions allowed);
     * positive dy moves towards the end of the content (the wheel turned down), positive dx to the right.
     */
    data class Scroll(val x: Float, val y: Float, val dx: Float, val dy: Float) : ScreenInput

    data class Key(val key: ScreenKey) : ScreenInput

    /** Typed into the focused field at its cursor. "\n" alone presses Enter, "\b" deletes backwards. */
    data class Text(val text: String) : ScreenInput
}

/**
 * `ScreenPacketSink`, held by a viewer: a callback object, because events are too slow for video.
 * Called on the core's (or the loopback's) thread; implementations must not block.
 */
interface ScreenPacketSink {
    /**
     * H.264 in Annex B. A [config] packet carries SPS and PPS only; a [key] packet is an IDR frame.
     * [ptsUs] is the capture time in microseconds on the source's monotonic clock: only
     * differences are meaningful on another device.
     */
    fun video(sessionId: String, config: Boolean, key: Boolean, ptsUs: Long, data: ByteArray)

    /** One Opus packet, 48 kHz stereo, [ptsUs] on the same clock as the video. */
    fun audio(sessionId: String, ptsUs: Long, data: ByteArray)

    fun ended(sessionId: String)
}

/** `ScreenSourceHandler`, handed to the core with `screen_accept`: what the viewer sends back. */
interface ScreenSourceHandler {
    fun input(sessionId: String, events: List<ScreenInput>)
    fun keyframeRequested(sessionId: String)
    fun setBitrate(sessionId: String, bitrate: Int)
}

/** The source's commands (`screen_accept` ... `screen_end`): what this engine calls on the core. */
interface ScreenSourceCommands {
    fun accept(sessionId: String, width: Int, height: Int, rotation: Int, audio: Boolean, control: ScreenControl, handler: ScreenSourceHandler)
    fun decline(sessionId: String, reason: String)
    fun pushVideo(sessionId: String, config: Boolean, key: Boolean, ptsUs: Long, data: ByteArray)
    fun pushAudio(sessionId: String, ptsUs: Long, data: ByteArray)
    /**
     * The device turned or changed size (followed by a config packet and a key frame), or what
     * it accepts as input changed ([control]): a full snapshot each time.
     */
    fun sourceChanged(sessionId: String, width: Int, height: Int, rotation: Int, control: ScreenControl)
    /** The user stopped sharing on this device. */
    fun end(sessionId: String, reason: String)
}

/** The viewer's commands (`screen_start` ... `list_screen_sessions`), for the viewer UI. */
interface ScreenViewerCommands {
    /** Returns at once in [ScreenState.REQUESTING]. */
    fun start(deviceId: String, request: ScreenRequest, sink: ScreenPacketSink): ScreenSession
    fun stop(sessionId: String)
    /** Dropped unless the session is live with control "touch". */
    fun input(sessionId: String, events: List<ScreenInput>)
    fun requestKeyframe(sessionId: String)
    fun list(): List<ScreenSession>
}
