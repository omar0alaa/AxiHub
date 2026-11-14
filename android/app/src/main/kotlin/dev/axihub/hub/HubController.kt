package dev.axihub.hub

import dev.axihub.core.CoreException
import dev.axihub.core.HubEvent
import dev.axihub.core.HubListener
import dev.axihub.core.LogEntry
import dev.axihub.core.LogLevel
import dev.axihub.core.PairingSession
import dev.axihub.core.PairingStage
import dev.axihub.core.SettingsPatch
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** Raises and clears the pairing notification (see [PairingNotifier]). */
interface PairingAlerts {
    /** A session needs this user's answer while the app is not on screen. */
    fun requestAttention(session: PairingSession)

    /** A session changed stage; update or remove any notification shown for it. */
    fun sessionChanged(session: PairingSession)

    /** The app came on screen: its own prompt takes over from the notifications. */
    fun clearRequests()
}

/** A short message for the snackbar. */
data class Notice(val text: String, val isError: Boolean = false)

/**
 * The one state holder between the UI and the hub. The foreground service owns the core and
 * attaches it here; the UI reads [state] and calls the actions below, never the core.
 *
 * Thread safety: [onEvents] arrives on the core's event thread, actions run on [io]; every
 * change goes through [MutableStateFlow.update], which is atomic.
 *
 * [logSink], when set, receives every new log line as well (debug builds mirror the log to
 * logcat with it, see [LogcatSink]).
 */
class HubController(
    private val scope: CoroutineScope,
    private val io: CoroutineDispatcher,
    private val alerts: PairingAlerts,
    private val prefs: LocalPrefs,
    private val clock: () -> Long = System::currentTimeMillis,
    private val logSink: ((LogEntry) -> Unit)? = null,
) : HubListener {

    private val _state = MutableStateFlow(HubState(lastFreeze = prefs.lastFreeze))
    val state: StateFlow<HubState> = _state.asStateFlow()

    private val _logs = MutableStateFlow<List<LogEntry>>(emptyList())

    /** The log, oldest first, at most [MAX_LOG] lines. Separate from [state] so log lines do not
     * recompose the whole UI. */
    val logs: StateFlow<List<LogEntry>> = _logs.asStateFlow()

    private val _notices = MutableSharedFlow<Notice>(extraBufferCapacity = 16)
    val notices: SharedFlow<Notice> = _notices.asSharedFlow()

    @Volatile
    private var gateway: CoreGateway? = null

    /**
     * Where phase 2 events go (the sync controller): the core delivers every event, phase 1's and
     * phase 2's, through this controller's [onEvents].
     */
    @Volatile
    var syncEvents: ((List<HubEvent>) -> Unit)? = null

    /** Set by the service: restarts the platform's own discovery (NsdManager) too. */
    @Volatile
    var onDiscoveryRestart: (() -> Unit)? = null

    // Pairing is open while the pairing screen is showing (contract: set_pairing_open). If the
    // user leaves the app with that screen open, it stays open for a grace period so a request
    // that arrives meanwhile reaches them as a notification, then closes.
    @Volatile private var pairingScreenVisible = false
    @Volatile private var appVisible = false
    @Volatile private var graceActive = false
    private var graceJob: Job? = null

    // ---- Lifecycle, called by HubService ----

    fun setPhase(phase: HubPhase) = _state.update { it.copy(phase = phase) }

    /** The core finished stopping; unless a new start began meanwhile, the hub is off. */
    fun finishStopping() = _state.update { if (it.phase == HubPhase.Stopping) it.copy(phase = HubPhase.Off) else it }

    /** The core started: load what the events do not carry, and apply the pairing flag. */
    fun attach(core: CoreGateway) {
        gateway = core
        _state.update { it.copy(phase = HubPhase.Running) }
        scope.launch(io) {
            runCatching {
                var settings = core.getSettings()
                if (settings.startAtLogin != prefs.startAtBoot) {
                    // The shell's switch is the one the boot receiver reads; keep the core's copy equal.
                    settings = core.updateSettings(SettingsPatch(deviceName = null, startAtLogin = prefs.startAtBoot, localNetworkOnly = null))
                }
                val sessions = core.listPairingSessions()
                val recent = core.recentLogs(MAX_LOG)
                _state.update { HubReducer.reloadSessions(it.copy(settings = settings), sessions, clock()) }
                val known = _logs.value
                // Lines logged while the core started arrive only here, not as events.
                logSink?.let { sink -> recent.filter { r -> known.none { it.time == r.time && it.message == r.message } }.forEach(sink) }
                _logs.update { old -> (recent + old.filter { o -> recent.none { it.time == o.time && it.message == o.message } }).takeLast(MAX_LOG) }
            }.onFailure { log("could not load the hub's state: ${it.message}") }
            applyPairingOpen(force = true)
        }
    }

    /** The service is stopping the core. */
    fun detach(phase: HubPhase = HubPhase.Off) {
        gateway = null
        _state.update {
            it.copy(
                phase = phase, nearby = emptyList(), offer = null, pairingOpen = false, busy = emptySet(),
                pings = emptyMap(),
                // Offline until the hub runs again; the list itself is still worth showing.
                paired = it.paired.map { d -> d.copy(state = dev.axihub.core.ConnectionState.OFFLINE, path = null, rttMs = null) },
            )
        }
    }

    /** The gateway, for the service's platform calls (network, status, NsdManager). */
    fun core(): CoreGateway? = gateway

    // ---- Events from the core ----

    override fun onEvents(events: List<HubEvent>) {
        val now = clock()
        val newLogs = events.filterIsInstance<HubEvent.Log>()
        if (newLogs.isNotEmpty()) appendLogs(newLogs.map { it.v1 })
        val before = _state.value
        _state.update { HubReducer.apply(it, events, now) }
        for (e in events) {
            if (e is HubEvent.PairingChanged) onPairingChanged(before, e.v1)
        }
        // After the reducer, so the paired list (names, online) is current when phase 2 looks it up.
        syncEvents?.let { sink -> runCatching { sink(events) }.onFailure { log("could not handle a phase 2 event: ${it.message}", LogLevel.ERROR) } }
    }

    private fun onPairingChanged(before: HubState, session: PairingSession) {
        val wasKnown = before.sessions.any { it.session.sessionId == session.sessionId }
        if (session.stage == PairingStage.AWAITING_CONFIRMATION && !appVisible) {
            alerts.requestAttention(session)
        } else {
            alerts.sessionChanged(session)
        }
        if (session.stage == PairingStage.PAIRED) {
            notice("Paired with ${session.peer.name}")
        } else if (!wasKnown && session.stage.isFinal) {
            // Ended before this app saw it running (for example while the UI was reloading).
            log("pairing with ${session.peer.name} ended: ${session.stage.name.lowercase()}")
        }
    }

    private fun appendLogs(entries: List<LogEntry>) {
        logSink?.let { sink -> entries.forEach(sink) }
        _logs.update { (it + entries).takeLast(MAX_LOG) }
    }

    /** A line from the Android shell itself, shown in the same log view. */
    fun log(message: String, level: LogLevel = LogLevel.INFO) {
        appendLogs(listOf(LogEntry(clock().toULong(), level, "[app] $message")))
    }

    /** A message for the snackbar (also used by the phase 2 controller). */
    fun notice(text: String, isError: Boolean = false) {
        _notices.tryEmit(Notice(text, isError))
    }

    // ---- Visibility and the pairing flag ----

    fun setAppVisible(visible: Boolean) {
        if (appVisible == visible) return
        appVisible = visible
        if (visible) {
            graceJob?.cancel()
            graceActive = false
            alerts.clearRequests()
        } else if (pairingScreenVisible) {
            graceActive = true
            graceJob?.cancel()
            graceJob = scope.launch {
                delay(PAIRING_GRACE_MS)
                graceActive = false
                withContext(io) {
                    applyPairingOpen()
                    closeOfferIfPairingClosed()
                }
            }
        }
        scope.launch(io) { applyPairingOpen() }
    }

    fun setPairingScreenVisible(visible: Boolean) {
        if (pairingScreenVisible == visible) return
        pairingScreenVisible = visible
        scope.launch(io) {
            applyPairingOpen()
            if (visible) {
                if (_state.value.offer.let { it == null || isExpired(it.expiresAt.toLong()) }) createOfferNow()
            } else {
                closeOfferIfPairingClosed()
            }
        }
    }

    private fun wantPairingOpen() = pairingScreenVisible && (appVisible || graceActive)

    private fun applyPairingOpen(force: Boolean = false) {
        val open = wantPairingOpen()
        val core = gateway
        if (!force && _state.value.pairingOpen == open) return
        _state.update { it.copy(pairingOpen = open && core != null) }
        if (core != null) {
            runCatching { core.setPairingOpen(open) }.onFailure { log("set_pairing_open failed: ${it.message}") }
        }
    }

    private fun closeOfferIfPairingClosed() {
        if (wantPairingOpen()) return
        if (_state.value.offer != null) {
            runCatching { gateway?.cancelPairingOffer() }
            _state.update { it.copy(offer = null, offerError = null) }
        }
    }

    private fun isExpired(expiresAt: Long) = expiresAt <= clock()

    // ---- Pairing ----

    fun pairWithNearby(deviceId: String) = act(Busy.pair(deviceId)) { core ->
        val session = core.pairWithNearby(deviceId)
        _state.update { HubReducer.upsertSession(it, session, clock()) }
    }

    fun acceptToken(raw: String) = act(Busy.TOKEN) { core ->
        val token = raw.filterNot { it.isWhitespace() }
        val session = core.acceptPairingToken(token)
        _state.update { HubReducer.upsertSession(it, session, clock()) }
    }

    fun createOffer() = scope.launch(io) { createOfferNow() }

    private fun createOfferNow() {
        val core = gateway ?: return
        _state.update { it.copy(busy = it.busy + Busy.OFFER, offerError = null) }
        try {
            val offer = core.createPairingOffer()
            _state.update { it.copy(offer = offer) }
        } catch (e: CoreException) {
            _state.update { it.copy(offerError = e.message ?: "Could not create a pairing code") }
        } finally {
            _state.update { it.copy(busy = it.busy - Busy.OFFER) }
        }
    }

    fun answer(sessionId: String, accept: Boolean) = act(Busy.answer(sessionId)) { core ->
        core.confirmPairing(sessionId, accept)
    }

    fun cancelPairing(sessionId: String) = act(Busy.answer(sessionId)) { core ->
        core.cancelPairing(sessionId)
    }

    /** The user closed a session's result (or gave up on a running one). */
    fun dismissSession(sessionId: String) {
        val entry = _state.value.sessions.firstOrNull { it.session.sessionId == sessionId } ?: return
        if (!entry.session.stage.isFinal) cancelPairing(sessionId)
        _state.update { HubReducer.dismissSession(it, sessionId) }
    }

    // ---- Devices ----

    fun ping(deviceId: String) {
        val core = gateway ?: return
        if (_state.value.pings[deviceId] == PingView.Running) return
        _state.update { it.copy(pings = it.pings + (deviceId to PingView.Running)) }
        scope.launch(io) {
            val view = try {
                PingView.Answered(core.ping(deviceId), clock())
            } catch (e: CoreException) {
                PingView.Failed(e.message ?: "No answer", clock())
            }
            _state.update { s -> if (s.pairedDevice(deviceId) == null) s else s.copy(pings = s.pings + (deviceId to view)) }
        }
    }

    fun clearPing(deviceId: String) = _state.update { it.copy(pings = it.pings - deviceId) }

    fun unpair(deviceId: String, name: String) = act(Busy.unpair(deviceId)) { core ->
        core.unpair(deviceId)
        notice("Unpaired $name")
    }

    fun setCapabilityEnabled(deviceId: String, capabilityId: String, enabled: Boolean) =
        act(Busy.capability(deviceId, capabilityId)) { core ->
            core.setCapabilityEnabled(deviceId, capabilityId, enabled)
        }

    // ---- Settings ----

    fun rename(name: String) = act(Busy.SETTINGS) { core ->
        val settings = core.updateSettings(SettingsPatch(deviceName = name.trim(), startAtLogin = null, localNetworkOnly = null))
        _state.update { it.copy(settings = settings) }
        notice("Name saved")
    }

    fun setLocalNetworkOnly(on: Boolean) = act(Busy.SETTINGS) { core ->
        val settings = core.updateSettings(SettingsPatch(deviceName = null, startAtLogin = null, localNetworkOnly = on))
        _state.update { it.copy(settings = settings) }
    }

    /** Stored by the core as `start_at_login`; acted on by [BootReceiver] through [LocalPrefs]. */
    fun setStartAtBoot(on: Boolean) {
        prefs.startAtBoot = on
        if (gateway == null) return
        act(Busy.SETTINGS) {
            val settings = it.updateSettings(SettingsPatch(deviceName = null, startAtLogin = on, localNetworkOnly = null))
            _state.update { s -> s.copy(settings = settings) }
        }
    }

    /**
     * Rebuilds local discovery in the core and restarts the platform's service discovery: the
     * remedy when other devices stop listing this one. The core also does this by itself when
     * it notices that its discovery stopped sending.
     */
    fun restartDiscovery() = act(Busy.DISCOVERY) { core ->
        log("restarting discovery (asked from the settings)")
        core.restartDiscovery()
        runCatching { onDiscoveryRestart?.invoke() }
        notice("Discovery restarted")
    }

    /** Writes the log file and returns its path, or null (the reason goes to the snackbar). */
    suspend fun exportLogs(): String? = withContext(io) {
        val core = gateway ?: run { notice("The hub is not running", isError = true); return@withContext null }
        _state.update { it.copy(busy = it.busy + Busy.EXPORT) }
        try {
            core.exportLogs()
        } catch (e: CoreException) {
            notice(e.message ?: "Could not export the log", isError = true)
            null
        } finally {
            _state.update { it.copy(busy = it.busy - Busy.EXPORT) }
        }
    }

    // ---- Health ----

    fun reportFreeze(report: FreezeReport) {
        prefs.lastFreeze = report
        _state.update { it.copy(lastFreeze = report) }
        log("the system paused AxiHub for ${report.durationMs / 1000} s while the device was awake", LogLevel.WARN)
    }

    fun clearFreeze() {
        prefs.lastFreeze = null
        _state.update { it.copy(lastFreeze = null) }
    }

    // ---- Helpers ----

    /** Runs a core command on [io], marks [key] busy meanwhile, and reports failures. */
    private fun act(key: String, block: (CoreGateway) -> Unit): Job {
        val core = gateway
        if (core == null) {
            notice("The hub is not running", isError = true)
            return Job().apply { complete() }
        }
        _state.update { it.copy(busy = it.busy + key) }
        return scope.launch(io) {
            try {
                block(core)
            } catch (e: CoreException) {
                notice(e.message ?: "That did not work", isError = true)
            } finally {
                _state.update { it.copy(busy = it.busy - key) }
            }
        }
    }

    companion object {
        const val MAX_LOG = 2000
        const val PAIRING_GRACE_MS = 3 * 60_000L
    }
}
