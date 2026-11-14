package dev.axihub.hub

import dev.axihub.core.HubEvent
import dev.axihub.core.NearbyDevice
import dev.axihub.core.PairedDevice
import dev.axihub.core.PairingDirection
import dev.axihub.core.PairingOffer
import dev.axihub.core.PairingSession
import dev.axihub.core.PairingStage
import dev.axihub.core.PingResult
import dev.axihub.core.SelfInfo
import dev.axihub.core.Settings

/** Whether the hub (the core inside the foreground service) is running. */
sealed interface HubPhase {
    /** Switched off by the user, or not started yet. */
    data object Off : HubPhase
    data object Starting : HubPhase
    data object Running : HubPhase
    data object Stopping : HubPhase
    data class Failed(val message: String) : HubPhase
}

/** A pairing session as the UI holds it: the latest value, and when this app first saw it. */
data class SessionEntry(
    val session: PairingSession,
    val firstSeen: Long,
    /** The user closed its result; kept only so a late event does not bring it back. */
    val dismissed: Boolean = false,
)

/** The last ping to a device, shown on its page for a short while. */
sealed interface PingView {
    data object Running : PingView
    data class Answered(val result: PingResult, val at: Long) : PingView
    data class Failed(val message: String, val at: Long) : PingView
}

/** The system paused this app's process while the device was awake (see [Heartbeat]). */
data class FreezeReport(val at: Long, val durationMs: Long)

/**
 * Everything the UI shows, in one immutable value. Owned by [HubController]; composables only
 * read it and call the controller's actions.
 */
data class HubState(
    val phase: HubPhase = HubPhase.Off,
    val self: SelfInfo? = null,
    val paired: List<PairedDevice> = emptyList(),
    val nearby: List<NearbyDevice> = emptyList(),
    val sessions: List<SessionEntry> = emptyList(),
    val offer: PairingOffer? = null,
    val offerError: String? = null,
    val pairingOpen: Boolean = false,
    val settings: Settings? = null,
    val pings: Map<String, PingView> = emptyMap(),
    /** Keys of actions in progress, see [Busy]. */
    val busy: Set<String> = emptySet(),
    val lastFreeze: FreezeReport? = null,
) {
    val running: Boolean get() = phase == HubPhase.Running

    fun pairedDevice(id: String): PairedDevice? = paired.firstOrNull { it.id == id }

    /** Devices on this network that are not paired yet, for the pairing screen. */
    val nearbyUnpaired: List<NearbyDevice> get() = nearby.filter { !it.paired }

    /**
     * The oldest session that needs this user's answer: an incoming request, or an outgoing
     * code session at the compare step.
     */
    val awaitingAnswer: List<SessionEntry>
        get() = sessions.filter { !it.dismissed && it.session.stage == PairingStage.AWAITING_CONFIRMATION }

    /** Incoming requests waiting for an answer; shown as a dialog over any screen. */
    val incomingPrompts: List<SessionEntry>
        get() = awaitingAnswer.filter { it.session.direction == PairingDirection.INCOMING }

    /** The outgoing session the pairing screen follows: the newest one not closed by the user. */
    val currentOutgoing: SessionEntry?
        get() = sessions.lastOrNull { !it.dismissed && it.session.direction == PairingDirection.OUTGOING }

    fun isBusy(key: String) = key in busy
}

/** Keys for [HubState.busy]. */
object Busy {
    const val OFFER = "offer"
    const val TOKEN = "token"
    const val SETTINGS = "settings"
    const val EXPORT = "export"
    const val DISCOVERY = "discovery"
    fun pair(deviceId: String) = "pair:$deviceId"
    fun unpair(deviceId: String) = "unpair:$deviceId"
    fun answer(sessionId: String) = "answer:$sessionId"
    fun capability(deviceId: String, capabilityId: String) = "cap:$deviceId:$capabilityId"
}

val PairingStage.isFinal: Boolean
    get() = when (this) {
        PairingStage.PAIRED, PairingStage.DECLINED, PairingStage.FAILED, PairingStage.EXPIRED, PairingStage.CANCELLED -> true
        PairingStage.CONNECTING, PairingStage.AWAITING_CONFIRMATION, PairingStage.WAITING_FOR_PEER -> false
    }

/** Pure state transitions, kept apart from the controller so they can be tested directly. */
object HubReducer {
    /** How many ended sessions are kept for the UI. */
    const val MAX_ENDED_SESSIONS = 10

    /** Applies one batch from `HubListener.onEvents`. Log events are handled elsewhere. */
    fun apply(state: HubState, events: List<HubEvent>, now: Long): HubState {
        var s = state
        for (e in events) {
            s = when (e) {
                is HubEvent.SelfChanged -> s.copy(self = e.v1)
                is HubEvent.PairedChanged -> pairedChanged(s, e.v1)
                is HubEvent.NearbyChanged -> s.copy(nearby = e.v1)
                is HubEvent.PairingChanged -> upsertSession(s, e.v1, now)
                is HubEvent.Log -> s
                // Phase 2 events are the sync controller's (see HubController.onEvents).
                else -> s
            }
        }
        return s
    }

    fun pairedChanged(state: HubState, paired: List<PairedDevice>): HubState {
        val ids = paired.mapTo(HashSet()) { it.id }
        return state.copy(paired = paired, pings = state.pings.filterKeys { it in ids })
    }

    fun upsertSession(state: HubState, session: PairingSession, now: Long): HubState {
        val existing = state.sessions.indexOfFirst { it.session.sessionId == session.sessionId }
        val sessions = if (existing >= 0) {
            state.sessions.toMutableList().also { it[existing] = it[existing].copy(session = session) }
        } else {
            state.sessions + SessionEntry(session, firstSeen = now)
        }
        return state.copy(sessions = prune(sessions))
    }

    /** Replaces the session list with what the core reports after a reload, keeping ended ones. */
    fun reloadSessions(state: HubState, running: List<PairingSession>, now: Long): HubState {
        var s = state
        for (session in running) s = upsertSession(s, session, now)
        return s
    }

    fun dismissSession(state: HubState, sessionId: String): HubState =
        state.copy(
            sessions = state.sessions.map { if (it.session.sessionId == sessionId) it.copy(dismissed = true) else it },
        )

    /** Drops the oldest ended sessions beyond [MAX_ENDED_SESSIONS]; running ones always stay. */
    private fun prune(sessions: List<SessionEntry>): List<SessionEntry> {
        val ended = sessions.filter { it.session.stage.isFinal }
        if (ended.size <= MAX_ENDED_SESSIONS) return sessions
        val drop = ended.take(ended.size - MAX_ENDED_SESSIONS).mapTo(HashSet()) { it.session.sessionId }
        return sessions.filter { it.session.sessionId !in drop }
    }
}
