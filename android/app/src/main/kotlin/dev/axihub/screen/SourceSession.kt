package dev.axihub.screen

/** What happens to this device's screen session as a source. */
sealed interface SourceEvent {
    /** `screen_start_requested`. [peerName] is for the user ("Screen is being viewed by <name>"). */
    data class Requested(val sessionId: String, val peer: String, val peerName: String, val request: ScreenRequest) : SourceEvent
    data class ConsentAccepted(val sessionId: String) : SourceEvent
    data class ConsentDeclined(val sessionId: String, val reason: String) : SourceEvent
    /** The capture runs: the first config packet and key frame follow. */
    data class CaptureStarted(val sessionId: String, val width: Int, val height: Int, val rotation: Int, val audio: Boolean, val control: ScreenControl) : SourceEvent
    data class CaptureFailed(val sessionId: String, val reason: String) : SourceEvent
    /** A snapshot after a turn, a size change, or a change of what input is accepted. */
    data class SourceChanged(val sessionId: String, val width: Int, val height: Int, val rotation: Int, val control: ScreenControl) : SourceEvent
    /** `screen_stopped` from the core: the viewer stopped, or the connection was lost. */
    data class StoppedByCore(val sessionId: String, val reason: String) : SourceEvent
    /** Stopped on this device: the Stop action, the system ending the projection, the screen locking. */
    data class EndedHere(val sessionId: String, val reason: String) : SourceEvent
    /** Time passes (the consent deadline). */
    data object Tick : SourceEvent
}

/** What the shell does about it. Effects are carried out in order. */
sealed interface SourceEffect {
    data class ShowConsent(val sessionId: String, val peerName: String, val request: ScreenRequest) : SourceEffect
    data class DismissConsent(val sessionId: String) : SourceEffect
    data class StartCapture(val sessionId: String, val peerName: String, val request: ScreenRequest) : SourceEffect
    data class StopCapture(val sessionId: String, val reason: String) : SourceEffect
    /** `screen_accept`. */
    data class Accept(val sessionId: String, val width: Int, val height: Int, val rotation: Int, val audio: Boolean, val control: ScreenControl) : SourceEffect
    /** `screen_decline`. */
    data class Decline(val sessionId: String, val reason: String) : SourceEffect
    /** `screen_source_changed`. */
    data class Changed(val sessionId: String, val width: Int, val height: Int, val rotation: Int, val control: ScreenControl) : SourceEffect
    /** `screen_end`. */
    data class End(val sessionId: String, val reason: String) : SourceEffect
    /** The session as this device sees it, for the UI and `screen_changed`. */
    data class Publish(val session: ScreenSession) : SourceEffect
}

/**
 * The source side of a screen session (pure). One session at a time: a second request while one
 * runs is declined as busy (contract rule). A request nobody answers is declined after
 * [consentTimeoutMs] with "no answer", like the core does.
 *
 * awaiting_consent → starting (the user accepted) → live (the capture runs) → ended. The core's
 * `screen_stopped` ends it without a `screen_end`; anything that stops it on this device ends it
 * with one. Not thread-safe: [ScreenSource] serialises the calls.
 */
class SourceSessionMachine(
    private val clock: () -> Long,
    private val consentTimeoutMs: Long = CONSENT_TIMEOUT_MS,
) {
    var session: ScreenSession? = null
        private set
    private var request: ScreenRequest? = null
    private var peerName: String = ""
    private var deadline = 0L

    /** The request of the session that is not over yet. */
    val activeRequest: ScreenRequest? get() = request.takeIf { session?.state?.let { it != ScreenState.ENDED } == true }
    val activePeerName: String get() = peerName

    val active: Boolean get() = session.let { it != null && it.state != ScreenState.ENDED }

    fun handle(event: SourceEvent): List<SourceEffect> {
        val s = session
        return when (event) {
            is SourceEvent.Requested -> {
                if (s != null && s.state != ScreenState.ENDED) return listOf(SourceEffect.Decline(event.sessionId, REASON_BUSY))
                val req = event.request.sanitized()
                request = req
                peerName = event.peerName
                deadline = clock() + consentTimeoutMs
                val created = ScreenSession(
                    id = event.sessionId, peer = event.peer, role = ScreenRole.SOURCE, state = ScreenState.AWAITING_CONSENT,
                    startedAt = clock(),
                )
                session = created
                listOf(SourceEffect.ShowConsent(event.sessionId, event.peerName, req), SourceEffect.Publish(created))
            }
            is SourceEvent.ConsentAccepted -> {
                if (s == null || s.id != event.sessionId || s.state != ScreenState.AWAITING_CONSENT) return emptyList()
                val next = s.copy(state = ScreenState.STARTING)
                session = next
                listOf(SourceEffect.StartCapture(s.id, peerName, request ?: ScreenRequest()), SourceEffect.Publish(next))
            }
            is SourceEvent.ConsentDeclined -> {
                if (s == null || s.id != event.sessionId || s.state != ScreenState.AWAITING_CONSENT) return emptyList()
                end(s, event.reason, listOf(SourceEffect.DismissConsent(s.id), SourceEffect.Decline(s.id, event.reason)))
            }
            is SourceEvent.CaptureStarted -> {
                if (s == null || s.id != event.sessionId || s.state != ScreenState.STARTING) return emptyList()
                val next = s.copy(
                    state = ScreenState.LIVE, width = event.width, height = event.height, rotation = event.rotation,
                    audio = event.audio, control = event.control,
                )
                session = next
                listOf(
                    SourceEffect.Accept(s.id, event.width, event.height, event.rotation, event.audio, event.control),
                    SourceEffect.Publish(next),
                )
            }
            is SourceEvent.CaptureFailed -> {
                if (s == null || s.id != event.sessionId) return emptyList()
                when (s.state) {
                    ScreenState.STARTING -> end(s, event.reason, listOf(SourceEffect.StopCapture(s.id, event.reason), SourceEffect.Decline(s.id, event.reason)))
                    ScreenState.LIVE -> end(s, event.reason, listOf(SourceEffect.StopCapture(s.id, event.reason), SourceEffect.End(s.id, event.reason)))
                    else -> emptyList()
                }
            }
            is SourceEvent.SourceChanged -> {
                if (s == null || s.id != event.sessionId || s.state != ScreenState.LIVE) return emptyList()
                if (s.width == event.width && s.height == event.height && s.rotation == event.rotation && s.control == event.control) return emptyList()
                val next = s.copy(width = event.width, height = event.height, rotation = event.rotation, control = event.control)
                session = next
                listOf(SourceEffect.Changed(s.id, event.width, event.height, event.rotation, event.control), SourceEffect.Publish(next))
            }
            is SourceEvent.StoppedByCore -> {
                if (s == null || s.id != event.sessionId) return emptyList()
                when (s.state) {
                    ScreenState.AWAITING_CONSENT -> end(s, null, listOf(SourceEffect.DismissConsent(s.id)))
                    ScreenState.STARTING, ScreenState.LIVE -> end(s, null, listOf(SourceEffect.StopCapture(s.id, event.reason)))
                    else -> emptyList()
                }
            }
            is SourceEvent.EndedHere -> {
                if (s == null || s.id != event.sessionId) return emptyList()
                when (s.state) {
                    // Before the capture runs, ending here is declining.
                    ScreenState.AWAITING_CONSENT -> end(s, event.reason, listOf(SourceEffect.DismissConsent(s.id), SourceEffect.Decline(s.id, event.reason)))
                    ScreenState.STARTING -> end(s, event.reason, listOf(SourceEffect.StopCapture(s.id, event.reason), SourceEffect.Decline(s.id, event.reason)))
                    ScreenState.LIVE -> end(s, event.reason, listOf(SourceEffect.StopCapture(s.id, event.reason), SourceEffect.End(s.id, event.reason)))
                    else -> emptyList()
                }
            }
            SourceEvent.Tick -> {
                if (s == null || s.state != ScreenState.AWAITING_CONSENT || clock() < deadline) return emptyList()
                end(s, REASON_NO_ANSWER, listOf(SourceEffect.DismissConsent(s.id), SourceEffect.Decline(s.id, REASON_NO_ANSWER)))
            }
        }
    }

    private fun end(s: ScreenSession, error: String?, effects: List<SourceEffect>): List<SourceEffect> {
        val ended = s.copy(state = ScreenState.ENDED, error = error)
        session = ended
        request = null
        return effects + SourceEffect.Publish(ended)
    }

    companion object {
        const val CONSENT_TIMEOUT_MS = 60_000L
        const val REASON_BUSY = "busy"
        const val REASON_NO_ANSWER = "no answer"
        const val REASON_DECLINED = "declined"
        const val REASON_STOPPED_HERE = "stopped on the device"
        const val REASON_LOCKED = "the screen was locked"
        const val REASON_PROJECTION_STOPPED = "the system stopped the screen capture"
    }
}
