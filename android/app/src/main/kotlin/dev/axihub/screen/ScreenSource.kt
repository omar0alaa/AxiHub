package dev.axihub.screen

import android.content.Context
import android.content.Intent
import android.os.Handler
import android.os.Looper
import dev.axihub.AxiHubApp
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import java.util.concurrent.Executors

/**
 * This device as a screen source: the one place the core (through a thin adapter) and the UI
 * talk to. Process-wide, like the hub's controllers.
 *
 * The core's side, in the contract's words:
 * - `screen_start_requested` → [requested] with the core's source commands for that session;
 * - `screen_stopped` → [stoppedByCore];
 * - the engine answers through [ScreenSourceCommands] (`screen_accept` with [handler],
 *   `screen_decline`, `screen_push_video`, `screen_push_audio`, `screen_source_changed`,
 *   `screen_end`), and publishes the session in [session] for `screen_changed` and the UI.
 *
 * The flow: the request notification (and, when Android allows starting an activity from here,
 * the consent screen at once) → [ScreenConsentActivity] (the system prompt, whole screen) →
 * [ScreenCaptureService] (foreground, type mediaProjection, the "being viewed" notice) →
 * [CapturePipeline] → packets to the core. Touches go to [ScreenInputService] while the session
 * is live with control. [SourceSessionMachine] decides; this object carries out its effects.
 *
 * Threads: [requested] and [stoppedByCore] may be called on the core's event thread; the engine
 * never calls the core back on it. `screen_decline` and `screen_end` go out on a thread of their
 * own; `screen_accept` and `screen_source_changed` on the capture thread, before the packets
 * they announce, which the encoder thread pushes directly.
 */
object ScreenSource {
    private val lock = Any()
    private val machine = SourceSessionMachine(clock = System::currentTimeMillis)
    private val main = Handler(Looper.getMainLooper())
    private val coreCalls by lazy { Executors.newSingleThreadExecutor { r -> Thread(r, "axihub-screen-core") } }

    private val _session = MutableStateFlow<ScreenSession?>(null)
    /** This device's source session (the last one, ended, until a new one starts). */
    val session: StateFlow<ScreenSession?> = _session.asStateFlow()

    @Volatile private var commands: ScreenSourceCommands? = null
    @Volatile private var appContext: Context? = null
    /** The consent result, held between the prompt and the capture service. */
    @Volatile private var consent: Pair<Int, Intent>? = null
    @Volatile private var consentAudio = false
    @Volatile internal var pipeline: CapturePipeline? = null

    /** The live session's id when it accepts touches, else null. */
    val controlSession: String?
        get() = _session.value?.takeIf { it.state == ScreenState.LIVE && it.control == ScreenControl.TOUCH && pipeline?.wholeDisplay != false }?.id

    /** The video size touches refer to. */
    val videoSize: PxSize get() = pipeline?.videoSize ?: PxSize(0, 0)

    /** The viewer's side, handed to the core with `screen_accept`. */
    val handler: ScreenSourceHandler = object : ScreenSourceHandler {
        override fun input(sessionId: String, events: List<ScreenInput>) {
            if (controlSession != sessionId || events.isEmpty()) return
            ScreenInputService.current?.handle(events, videoSize)
        }

        override fun keyframeRequested(sessionId: String) {
            if (_session.value?.id == sessionId) pipeline?.requestKeyframe()
        }

        override fun setBitrate(sessionId: String, bitrate: Int) {
            if (_session.value?.id != sessionId) return
            val max = synchronized(lock) { machine.activeRequest?.bitrate } ?: ScreenRequest.DEFAULT_BITRATE
            pipeline?.setBitrate(bitrate.coerceIn(ScreenRequest.MIN_BITRATE, maxOf(max, ScreenRequest.MIN_BITRATE)))
        }
    }

    // ---- The core's events ----

    /**
     * `screen_start_requested`: another device asks for this screen. [peerName] is what the user
     * sees ("Screen is being viewed by <name>"). Declined at once as busy when a session runs.
     */
    fun requested(context: Context, sessionId: String, peer: String, peerName: String, request: ScreenRequest, commands: ScreenSourceCommands) {
        appContext = context.applicationContext
        val effects = synchronized(lock) {
            val e = machine.handle(SourceEvent.Requested(sessionId, peer, peerName, request))
            // Only the new session's commands replace the current ones (a busy decline uses the caller's).
            if (e.any { it is SourceEffect.ShowConsent }) this.commands = commands
            e
        }
        run(effects, commands)
        if (effects.any { it is SourceEffect.ShowConsent }) {
            main.postDelayed({ tick() }, SourceSessionMachine.CONSENT_TIMEOUT_MS + 200)
        }
    }

    /** `screen_stopped`: the viewer stopped, the connection was lost, or the core gave up. */
    fun stoppedByCore(sessionId: String, reason: String) {
        handle(SourceEvent.StoppedByCore(sessionId, reason))
    }

    // ---- This device ----

    /** The user stops sharing from the app's own UI. */
    fun stopHere(context: Context) {
        val id = _session.value?.takeIf { it.state != ScreenState.ENDED }?.id ?: return
        endedHere(context, id, SourceSessionMachine.REASON_STOPPED_HERE)
    }

    internal fun endedHere(context: Context, sessionId: String, reason: String) {
        appContext = appContext ?: context.applicationContext
        handle(SourceEvent.EndedHere(sessionId, reason))
    }

    internal fun consentDeclined(context: Context, sessionId: String, reason: String) {
        appContext = appContext ?: context.applicationContext
        handle(SourceEvent.ConsentDeclined(sessionId, reason))
    }

    /** The system prompt was accepted; [context] is the consent activity, still in the foreground. */
    internal fun consentAccepted(context: Context, sessionId: String, resultCode: Int, data: Intent, audioGranted: Boolean) {
        consent = resultCode to data
        consentAudio = audioGranted
        val effects = synchronized(lock) { machine.handle(SourceEvent.ConsentAccepted(sessionId)) }
        // StartCapture must start the service from the activity: Android 14 lets a mediaProjection
        // service start only right after the consent, while the app is in the foreground.
        run(effects, commands, context)
    }

    /** The request the consent screen is for, or null when it is no longer waiting. */
    internal fun pendingRequest(sessionId: String): ScreenRequest? = synchronized(lock) {
        machine.activeRequest?.takeIf { _session.value?.let { it.id == sessionId && it.state == ScreenState.AWAITING_CONSENT } == true }
    }

    /** The request of the session that has not ended, for the capture service. */
    internal fun pendingOrActiveRequest(): ScreenRequest? = synchronized(lock) { machine.activeRequest }

    /** Takes the consent result once (the token is single use). */
    internal fun takeConsent(): Pair<Int, Intent>? = consent.also { consent = null }

    internal fun consentWantsAudio(): Boolean = consentAudio

    // ---- The capture ----

    internal val pipelineListener: (String) -> CapturePipeline.Listener = { sessionId ->
        object : CapturePipeline.Listener {
            override fun started(size: PxSize, rotation: Int, audio: Boolean, wholeDisplay: Boolean) {
                val accepted = control(wholeDisplay)
                if (accepted == ScreenControl.NONE && synchronized(lock) { machine.activeRequest?.control == true }) {
                    log(if (ScreenInputService.current == null) "touch control is off: AxiHub screen control is not switched on in Accessibility" else "touch control is off: only part of the screen is shared")
                }
                handle(SourceEvent.CaptureStarted(sessionId, size.width, size.height, rotation, audio, accepted))
            }

            override fun video(packet: VideoPacket) {
                if (!isLive(sessionId)) return
                runCatching { commands?.pushVideo(sessionId, packet.config, packet.key, packet.ptsUs, packet.data) }
            }

            override fun audio(ptsUs: Long, data: ByteArray) {
                if (!isLive(sessionId)) return
                runCatching { commands?.pushAudio(sessionId, ptsUs, data) }
            }

            override fun changed(size: PxSize, rotation: Int, wholeDisplay: Boolean) {
                handle(SourceEvent.SourceChanged(sessionId, size.width, size.height, rotation, control(wholeDisplay)))
            }

            override fun failed(reason: String) {
                log("capture failed: $reason")
                handle(SourceEvent.CaptureFailed(sessionId, reason))
            }

            override fun projectionStopped() {
                handle(SourceEvent.EndedHere(sessionId, SourceSessionMachine.REASON_PROJECTION_STOPPED))
            }

            override fun log(message: String) = this@ScreenSource.log(message)
        }
    }

    /** What the source accepts now: touch when the viewer asked, the service is bound and the whole display is captured. */
    private fun control(wholeDisplay: Boolean): ScreenControl {
        val wanted = synchronized(lock) { machine.activeRequest?.control == true }
        return if (wanted && wholeDisplay && ScreenInputService.current != null) ScreenControl.TOUCH else ScreenControl.NONE
    }

    /**
     * The control service was bound or unbound (the user switched it on or off, or the system
     * stopped it). During a live session the new `control` goes out with `screen_source_changed`,
     * from the capture thread so it stays in order with size changes.
     */
    internal fun controlServiceChanged() {
        val s = _session.value?.takeIf { it.state == ScreenState.LIVE } ?: return
        pipeline?.onCaptureThread { size, rotation, whole ->
            val accepted = control(whole)
            if (accepted != _session.value?.control) log("touch control is now ${if (accepted == ScreenControl.TOUCH) "on" else "off"}")
            handle(SourceEvent.SourceChanged(s.id, size.width, size.height, rotation, accepted))
        }
    }

    internal fun captureFailed(sessionId: String, reason: String) {
        log("capture could not start: $reason")
        handle(SourceEvent.CaptureFailed(sessionId, reason))
    }

    // ---- Effects ----

    private fun tick() = handle(SourceEvent.Tick)

    private fun handle(event: SourceEvent) {
        val effects = synchronized(lock) { machine.handle(event) }
        run(effects, commands)
    }

    private fun run(effects: List<SourceEffect>, cmds: ScreenSourceCommands?, starter: Context? = null) {
        val ctx = appContext
        for (e in effects) {
            when (e) {
                is SourceEffect.ShowConsent -> main.post { if (ctx != null) ScreenConsentActivity.offer(ctx, e.sessionId, e.peerName, e.request) }
                is SourceEffect.DismissConsent -> ctx?.let { ScreenNotices.cancelRequest(it) }
                is SourceEffect.StartCapture -> {
                    val c = starter ?: ctx
                    if (c != null) ScreenCaptureService.start(c, e.sessionId, e.peerName)
                }
                is SourceEffect.StopCapture -> {
                    ScreenInputService.current?.sessionEnded()
                    ctx?.let { ScreenCaptureService.stop(it) }
                    consent = null
                }
                is SourceEffect.Accept -> call("accept") { cmds?.accept(e.sessionId, e.width, e.height, e.rotation, e.audio, e.control, handler) }
                is SourceEffect.Decline -> later("decline") { cmds?.decline(e.sessionId, e.reason) }
                is SourceEffect.Changed -> {
                    // Touch switched off: no finger may stay down on this screen.
                    if (e.control == ScreenControl.NONE) ScreenInputService.current?.sessionEnded()
                    call("source changed") { cmds?.sourceChanged(e.sessionId, e.width, e.height, e.rotation, e.control) }
                }
                is SourceEffect.End -> later("end") { cmds?.end(e.sessionId, e.reason) }
                is SourceEffect.Publish -> {
                    _session.value = e.session
                    if (e.session.state == ScreenState.ENDED) {
                        log("session ended${e.session.error?.let { ": $it" } ?: ""}")
                    } else {
                        log("session ${e.session.state.name.lowercase()}")
                    }
                }
            }
        }
        if (effects.any { it is SourceEffect.Publish && it.session.state == ScreenState.ENDED }) commands = null
    }

    private fun isLive(sessionId: String) = _session.value.let { it != null && it.id == sessionId && it.state == ScreenState.LIVE }

    /** A core call that announces nothing the packets depend on: off the caller's thread. */
    private fun later(what: String, block: () -> Unit) {
        coreCalls.execute { call(what, block) }
    }

    private inline fun call(what: String, block: () -> Unit) {
        try {
            block()
        } catch (e: Exception) {
            log("the core refused $what: ${e.message}")
        }
    }

    private fun log(message: String) {
        val ctx = appContext
        if (ctx != null) screenLog(ctx, message)
    }

    /** True when Android lets this process start the consent screen without a tap on the notification. */
    internal fun canStartActivity(context: Context): Boolean =
        (context.applicationContext as? AxiHubApp)?.onScreen == true || ScreenInputService.current != null
}
