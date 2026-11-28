package dev.axihub.screen

import android.content.Context
import dev.axihub.sync.PhoneGateway
import dev.axihub.core.ScreenControl as CoreControl
import dev.axihub.core.ScreenInput as CoreInput
import dev.axihub.core.ScreenKey as CoreKey
import dev.axihub.core.ScreenPacketSink as CoreSink
import dev.axihub.core.ScreenRequest as CoreRequest
import dev.axihub.core.ScreenRole as CoreRole
import dev.axihub.core.ScreenSession as CoreSession
import dev.axihub.core.ScreenSourceHandler as CoreHandler
import dev.axihub.core.ScreenState as CoreState
import dev.axihub.core.TouchAction as CoreTouch

/**
 * The thin adapter between the engine (this package's own types, [ScreenContract]) and the
 * generated core bindings (docs/screen-engine.md, "Wiring"). The only file of the engine's package
 * that imports `dev.axihub.core`: it converts same-named types field for field, wraps the
 * callback interfaces, and hands the core's screen events to [ScreenSource].
 */
object ScreenBridge {
    // ---- Types ----

    fun toCore(r: ScreenRequest) = CoreRequest(r.maxSize, r.maxFps, r.bitrate, r.audio, r.control)
    fun toEngine(r: CoreRequest) = ScreenRequest(r.maxSize, r.maxFps, r.bitrate, r.audio, r.control)

    fun toCore(c: ScreenControl) = when (c) {
        ScreenControl.NONE -> CoreControl.NONE
        ScreenControl.TOUCH -> CoreControl.TOUCH
    }

    fun toEngine(c: CoreControl) = when (c) {
        CoreControl.NONE -> ScreenControl.NONE
        CoreControl.TOUCH -> ScreenControl.TOUCH
    }

    fun toEngine(s: CoreSession) = ScreenSession(
        id = s.id,
        peer = s.peer,
        role = if (s.role == CoreRole.VIEWER) ScreenRole.VIEWER else ScreenRole.SOURCE,
        state = when (s.state) {
            CoreState.REQUESTING -> ScreenState.REQUESTING
            CoreState.AWAITING_CONSENT -> ScreenState.AWAITING_CONSENT
            CoreState.STARTING -> ScreenState.STARTING
            CoreState.LIVE -> ScreenState.LIVE
            CoreState.ENDED -> ScreenState.ENDED
        },
        width = s.width, height = s.height, rotation = s.rotation, codec = s.codec, audio = s.audio,
        control = toEngine(s.control), error = s.error,
        // The one numeric difference: the core's milliseconds are unsigned.
        startedAt = s.startedAt.toLong(),
    )

    fun toCore(k: ScreenKey) = when (k) {
        ScreenKey.BACK -> CoreKey.BACK
        ScreenKey.HOME -> CoreKey.HOME
        ScreenKey.RECENTS -> CoreKey.RECENTS
        ScreenKey.NOTIFICATIONS -> CoreKey.NOTIFICATIONS
        ScreenKey.LOCK -> CoreKey.LOCK
        ScreenKey.VOLUME_UP -> CoreKey.VOLUME_UP
        ScreenKey.VOLUME_DOWN -> CoreKey.VOLUME_DOWN
    }

    fun toEngine(k: CoreKey) = when (k) {
        CoreKey.BACK -> ScreenKey.BACK
        CoreKey.HOME -> ScreenKey.HOME
        CoreKey.RECENTS -> ScreenKey.RECENTS
        CoreKey.NOTIFICATIONS -> ScreenKey.NOTIFICATIONS
        CoreKey.LOCK -> ScreenKey.LOCK
        CoreKey.VOLUME_UP -> ScreenKey.VOLUME_UP
        CoreKey.VOLUME_DOWN -> ScreenKey.VOLUME_DOWN
    }

    private fun toCore(a: TouchAction) = when (a) {
        TouchAction.DOWN -> CoreTouch.DOWN
        TouchAction.MOVE -> CoreTouch.MOVE
        TouchAction.UP -> CoreTouch.UP
        TouchAction.CANCEL -> CoreTouch.CANCEL
    }

    private fun toEngine(a: CoreTouch) = when (a) {
        CoreTouch.DOWN -> TouchAction.DOWN
        CoreTouch.MOVE -> TouchAction.MOVE
        CoreTouch.UP -> TouchAction.UP
        CoreTouch.CANCEL -> TouchAction.CANCEL
    }

    fun toCore(i: ScreenInput): CoreInput = when (i) {
        is ScreenInput.Touch -> CoreInput.Touch(toCore(i.action), i.pointer, i.x, i.y, i.tMs)
        is ScreenInput.Scroll -> CoreInput.Scroll(i.x, i.y, i.dx, i.dy)
        is ScreenInput.Key -> CoreInput.Key(toCore(i.key))
        is ScreenInput.Text -> CoreInput.Text(i.text)
    }

    fun toEngine(i: CoreInput): ScreenInput = when (i) {
        is CoreInput.Touch -> ScreenInput.Touch(toEngine(i.action), i.pointer, i.x, i.y, i.tMs)
        is CoreInput.Scroll -> ScreenInput.Scroll(i.x, i.y, i.dx, i.dy)
        is CoreInput.Key -> ScreenInput.Key(toEngine(i.key))
        is CoreInput.Text -> ScreenInput.Text(i.text)
    }

    // ---- Callbacks ----

    /** The viewer's player as the core's `ScreenPacketSink` (called on one core thread per session). */
    fun packetSink(engine: ScreenPacketSink): CoreSink = object : CoreSink {
        override fun video(sessionId: String, config: Boolean, key: Boolean, ptsUs: Long, data: ByteArray) = engine.video(sessionId, config, key, ptsUs, data)
        override fun audio(sessionId: String, ptsUs: Long, data: ByteArray) = engine.audio(sessionId, ptsUs, data)
        override fun ended(sessionId: String) = engine.ended(sessionId)
    }

    /** [ScreenSource.handler] as the core's `ScreenSourceHandler`. */
    fun sourceHandler(engine: ScreenSourceHandler): CoreHandler = object : CoreHandler {
        override fun input(sessionId: String, events: List<CoreInput>) = engine.input(sessionId, events.map(::toEngine))
        override fun keyframeRequested(sessionId: String) = engine.keyframeRequested(sessionId)
        override fun setBitrate(sessionId: String, bitrate: Int) = engine.setBitrate(sessionId, bitrate)
    }

    /**
     * The engine's source commands on the core (docs/screen-engine.md, the table under "Source"):
     * each the hub command of the same name. `pushVideo` and `pushAudio` take a short lock and
     * never wait for the network, so the encoder and sound threads may call them for every packet.
     */
    class SourceCommands(private val core: PhoneGateway) : ScreenSourceCommands {
        override fun accept(sessionId: String, width: Int, height: Int, rotation: Int, audio: Boolean, control: ScreenControl, handler: ScreenSourceHandler) =
            core.screenAccept(sessionId, width, height, rotation, audio, toCore(control), sourceHandler(handler))
        override fun decline(sessionId: String, reason: String) = core.screenDecline(sessionId, reason)
        override fun pushVideo(sessionId: String, config: Boolean, key: Boolean, ptsUs: Long, data: ByteArray) = core.screenPushVideo(sessionId, config, key, ptsUs, data)
        override fun pushAudio(sessionId: String, ptsUs: Long, data: ByteArray) = core.screenPushAudio(sessionId, ptsUs, data)
        override fun sourceChanged(sessionId: String, width: Int, height: Int, rotation: Int, control: ScreenControl) =
            core.screenSourceChanged(sessionId, width, height, rotation, toCore(control))
        override fun end(sessionId: String, reason: String) = core.screenEnd(sessionId, reason)
    }

    /** `screen_start_requested`: the engine asks the user (may be called on the core's event thread). */
    fun requested(context: Context, core: PhoneGateway, sessionId: String, from: String, fromName: String, request: CoreRequest) =
        ScreenSource.requested(context, sessionId, peer = from, peerName = fromName, request = toEngine(request), commands = SourceCommands(core))

    /** `screen_stopped`: the viewer stopped, the connection was lost, or the core gave up. */
    fun stopped(sessionId: String, reason: String) = ScreenSource.stoppedByCore(sessionId, reason)
}
