package dev.axihub.sync

import dev.axihub.core.ActivityEntry
import dev.axihub.core.CallAction
import dev.axihub.core.CallInfo
import dev.axihub.core.CallRecord
import dev.axihub.core.CallState
import dev.axihub.core.CoreException
import dev.axihub.core.HubEvent
import dev.axihub.core.MediaAction
import dev.axihub.core.PairedDevice
import dev.axihub.core.SmsChanged
import dev.axihub.core.SmsMessage
import dev.axihub.core.SmsSendRequest
import dev.axihub.core.SmsSendState
import dev.axihub.core.SmsSettingsPatch
import dev.axihub.core.SmsThread
import dev.axihub.core.StorageListing
import dev.axihub.core.StorageRoot
import dev.axihub.core.StorageSort
import dev.axihub.core.Transfer
import dev.axihub.screen.ScreenBridge
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/**
 * What phase 3 asks of the Android platform on a device that shows another's texts and calls:
 * the text notification with reply, and the incoming-call notification. [AndroidPhonePlatform]
 * implements it; tests record the calls. May be called from a background thread.
 */
interface PhonePlatform {
    /** A text arrived that should be announced (`sms_changed` with `present`). */
    fun presentText(message: SmsMessage, deviceName: String)

    /** A reply typed into the notification moved on (sending, sent, failed): update it. */
    fun replyChanged(source: String, thread: String, request: SmsSendRequest, deviceName: String)

    /** The conversation was read here: its notification goes. Null thread: every text of that phone; null source: all. */
    fun withdrawText(source: String?, thread: String?)

    /** A phone's calls changed: the incoming-call and in-call notifications follow. */
    fun callsChanged(source: String, deviceName: String, calls: List<CallInfo>, ringing: Ringing?, silenced: Set<String>)
}

/**
 * The phase 3 state holder for this device as a sink, beside [SyncController]: another device's
 * messages, calls, media, folders and screen, plus the gaps (activity, network health, the
 * clipboard per device). The UI reads [state] and calls the actions; core events come in through
 * [onCoreEvents]. Threading as in the other controllers: events on the core's thread, commands on
 * [io], every state change an atomic [MutableStateFlow.update].
 *
 * This device's own texts, calls, player, folders and screen (the source side) are
 * [dev.axihub.source.Sources]'s.
 */
class PhoneController(
    private val scope: CoroutineScope,
    private val io: CoroutineDispatcher,
    private val platform: PhonePlatform,
    private val notice: (text: String, isError: Boolean) -> Unit,
    private val log: (String) -> Unit,
    private val devices: () -> List<PairedDevice>,
    /** When the user last looked at each phone's calls (kept across restarts by the caller). */
    private val loadSeen: () -> Map<String, Long> = { emptyMap() },
    private val saveSeen: (Map<String, Long>) -> Unit = {},
    private val clock: () -> Long = System::currentTimeMillis,
    /** Where picked files are copied for an upload, and removed when it ends. */
    private val uploads: UploadCache? = null,
) {
    private val _state = MutableStateFlow(PhoneState(callsSeenAt = runCatching { loadSeen() }.getOrDefault(emptyMap())))
    val state: StateFlow<PhoneState> = _state.asStateFlow()

    @Volatile private var gateway: PhoneGateway? = null

    /** Replies typed into a text notification: request id to (phone, conversation). */
    private val replies = java.util.concurrent.ConcurrentHashMap<String, Pair<String, String>>()

    private val reloads = java.util.concurrent.ConcurrentHashMap<String, Job>()

    /** The demo's synthetic devices while it runs (debug builds), else null. */
    @Volatile private var demoDevices: List<PairedDevice>? = null

    /** The core's gateway, kept while the demo runs. */
    @Volatile private var real: PhoneGateway? = null

    /** The devices phase 3 talks about: the demo's while it runs, else the paired ones. */
    private fun known(): List<PairedDevice> = demoDevices ?: devices()

    // ---- Lifecycle ----

    /** The hub started (or stopped, with null in [detach]). While the demo runs it is kept for later. */
    fun attach(g: PhoneGateway) {
        real = g
        if (demoDevices == null) connect(g)
    }

    fun detach() {
        real = null
        if (demoDevices == null) disconnect()
    }

    /**
     * Debug builds: runs phase 3 against [demo] (a [FakePhoneGateway] with synthetic content) for
     * the demo's [devices], or, with null, goes back to the core. Nothing is presented or sent
     * while it runs, and the core's own phase 3 events are left aside.
     */
    fun setDemo(demo: PhoneGateway?, devices: List<PairedDevice> = emptyList()) {
        if (demo == null && demoDevices == null) return
        disconnect()
        _state.update { PhoneState(callsSeenAt = it.callsSeenAt) }
        if (demo != null) {
            demoDevices = devices
            connect(demo)
        } else {
            demoDevices = null
            real?.let { connect(it) }
        }
    }

    /** [setDemo] with a gateway [build] off the main thread (the demo draws its pictures). */
    fun startDemo(devices: List<PairedDevice>, build: () -> PhoneGateway) {
        scope.launch(io) { setDemo(build(), devices) }
    }

    private fun connect(g: PhoneGateway) {
        gateway = g
        _state.update { it.copy(available = g.phoneAvailable) }
        if (!g.phoneAvailable) return
        scope.launch(io) {
            runCatching { g.getNetworkHealth() }.onSuccess { h -> _state.update { it.copy(health = h) } }
            runCatching { g.getSmsSettings() }.onSuccess { s -> _state.update { it.copy(smsSettings = s) } }
            runCatching { g.listActivity(null, null, 100u) }.onSuccess { a -> _state.update { it.copy(activity = a) } }
            runCatching { g.listMedia() }.onSuccess { list -> _state.update { s -> s.copy(media = list.filter { it.sessions.isNotEmpty() || it.volume != null }.associateBy { it.source }) } }
            runCatching { g.listCalls(null) }.onSuccess { list ->
                // A calls_changed that arrived while this was read is newer: it wins.
                _state.update { s -> s.copy(calls = list.groupBy { it.source } + s.calls) }
            }
            for (d in known()) refreshDevice(g, d)
            for (m in _state.value.media.values) fetchArt(g, m.sessions.firstOrNull()?.art)
        }
    }

    private fun disconnect() {
        gateway = null
        reloads.values.forEach { it.cancel() }
        reloads.clear()
        _state.update { it.copy(available = false, busy = emptySet(), calls = emptyMap(), ringing = null, media = emptyMap(), viewing = emptyMap()) }
    }

    /** The paired list changed: drop what belonged to devices gone, and read what new ones hold. */
    fun pairedChanged(paired: List<PairedDevice>) {
        // The demo follows its own synthetic devices.
        if (demoDevices != null) return
        val ids = paired.map { it.id }.toSet()
        val gone = _state.value.threads.keys - ids
        for (g in gone) platform.withdrawText(g, null)
        _state.update { PhoneReducer.keepDevices(it, ids) }
        val g = gateway ?: return
        if (!g.phoneAvailable) return
        scope.launch(io) {
            for (d in paired) {
                val st = _state.value
                if ((isSource(d, Caps.SMS) && d.id !in st.threads) || (isSource(d, Caps.CALLS) && d.id !in st.callLog)) refreshDevice(g, d)
            }
        }
    }

    private fun isSource(d: PairedDevice, cap: String) =
        d.capabilities.any { it.id == cap && dev.axihub.core.CapabilityRole.SOURCE in it.roles } && cap !in d.disabledCapabilities

    private fun refreshDevice(g: PhoneGateway, d: PairedDevice) {
        if (isSource(d, Caps.SMS)) {
            reloadThreads(g, d.id)
            runCatching { g.listSmsSims(d.id) }.onSuccess { sims -> _state.update { it.copy(sims = it.sims + (d.id to sims)) } }
        }
        if (isSource(d, Caps.CALLS)) reloadCallLog(g, d.id)
        if (isSource(d, Caps.SMS) || isSource(d, Caps.CALLS)) reloadApps(g, d.id)
        runCatching { g.getLastClipboardFor(d.id) }.getOrNull()?.let { r -> _state.update { it.copy(lastClip = it.lastClip + (d.id to r)) } }
    }

    private fun reloadApps(g: PhoneGateway, source: String) {
        runCatching { g.getPhoneApps(source) }
            .onSuccess { apps -> _state.update { it.copy(apps = it.apps + (source to apps)) } }
            .onFailure { log("could not read the messaging and phone apps of ${name(source)}: ${it.message}") }
    }

    private fun reloadThreads(g: PhoneGateway, source: String) {
        runCatching { g.listSmsThreads(source, null, null, HEAD, null) }
            .onSuccess { list -> _state.update { it.copy(threads = it.threads + (source to list)) } }
            .onFailure { log("could not read the conversations of ${name(source)}: ${it.message}") }
    }

    private fun reloadCallLog(g: PhoneGateway, source: String) {
        runCatching { g.listCallHistory(source, null, null, HEAD, null) }
            .onSuccess { list -> _state.update { it.copy(callLog = it.callLog + (source to list)) } }
            .onFailure { log("could not read the call log of ${name(source)}: ${it.message}") }
    }

    /** Reloads a phone's heads shortly after a burst of changes (an import sends many). */
    private fun soon(key: String, block: (PhoneGateway) -> Unit) {
        val g = gateway ?: return
        reloads.remove(key)?.cancel()
        reloads[key] = scope.launch(io) {
            delay(RELOAD_DELAY_MS)
            block(g)
        }
    }

    private fun name(id: String): String = known().firstOrNull { it.id == id }?.name ?: "your phone"

    // ---- Events ----

    fun onCoreEvents(events: List<HubEvent>) {
        uploads?.let { cache ->
            val ended = events.mapNotNull { (it as? HubEvent.TransferChanged)?.v1 }
            if (ended.isNotEmpty()) scope.launch(io) { cache.transfersChanged(ended) }
        }
        // While the demo runs, the real core's phase 3 is left aside (as SyncController does).
        if (demoDevices != null) return
        val mine = events.filter { isPhoneEvent(it) }
        if (mine.isEmpty()) return
        val before = _state.value
        _state.update { PhoneReducer.apply(it, mine, clock()) }
        val after = _state.value
        for (e in mine) {
            when (e) {
                is HubEvent.SmsChanged -> {
                    soon("threads:${e.v1.item.source}") { reloadThreads(it, e.v1.item.source) }
                    present(e.v1)
                }
                is HubEvent.SmsRemoved -> soon("threads:${e.v1.source}") { reloadThreads(it, e.v1.source) }
                is HubEvent.SmsHistoryChanged -> soon("threads:${e.v1.source}") { reloadThreads(it, e.v1.source) }
                is HubEvent.SmsSendChanged -> replies[e.v1.requestId]?.let { (source, thread) ->
                    scope.launch(io) { platform.replyChanged(source, thread, e.v1, name(source)) }
                    if (e.v1.state == SmsSendState.SENT || e.v1.state == SmsSendState.FAILED) replies.remove(e.v1.requestId)
                }
                is HubEvent.CallsChanged -> {
                    val src = e.v1.source
                    if (before.calls[src] != after.calls[src] || e.v1.ring || before.ringing != after.ringing) {
                        scope.launch(io) { platform.callsChanged(src, name(src), after.callsOf(src), after.ringing?.takeIf { it.source == src }, after.silenced) }
                    }
                }
                is HubEvent.CallHistoryChanged -> soon("calls:${e.v1.source}") { reloadCallLog(it, e.v1.source) }
                is HubEvent.PhoneAppsChanged -> soon("apps:${e.v1.source}") { reloadApps(it, e.v1.source) }
                is HubEvent.MediaChanged -> gateway?.let { g -> scope.launch(io) { fetchArt(g, e.v1.sessions.firstOrNull()?.art) } }
                else -> Unit
            }
        }
    }

    private fun present(c: SmsChanged) {
        if (!c.present) return
        if (_state.value.smsSettings?.showFromOthers == false) return
        scope.launch(io) { platform.presentText(c.item, name(c.item.source)) }
    }

    private fun fetchArt(g: PhoneGateway, hash: String?) {
        if (hash == null || _state.value.art.containsKey(hash)) return
        runCatching { g.getMediaArt(hash) }.getOrNull()?.let { path -> _state.update { it.copy(art = it.art + (hash to path)) } }
    }

    // ---- Messages ----

    /** One page of a phone's conversations, newest first; empty on failure. */
    suspend fun loadThreads(source: String, before: SmsThread?, query: String?, limit: Int = PAGE): List<SmsThread> = withContext(io) {
        val g = gateway ?: return@withContext emptyList()
        try {
            g.listSmsThreads(source, before?.last?.time, before?.thread, limit.toUInt(), query?.trim()?.ifEmpty { null })
        } catch (e: CoreException) {
            log("could not list conversations: ${e.message}")
            emptyList()
        }
    }

    /** One page of a conversation, newest first; empty on failure. */
    suspend fun loadMessages(source: String, thread: String, before: SmsMessage?, limit: Int = PAGE): List<SmsMessage> = withContext(io) {
        val g = gateway ?: return@withContext emptyList()
        try {
            g.listSms(source, thread, before?.time, before?.id, limit.toUInt())
        } catch (e: CoreException) {
            log("could not read a conversation: ${e.message}")
            emptyList()
        }
    }

    /** Sends a text through the phone; the request's states arrive as `sms_send_changed`. Null when it could not even be asked. */
    suspend fun sendText(source: String, address: String, body: String, sim: UInt?, fromNotification: String? = null): SmsSendRequest? = withContext(io) {
        val g = gateway ?: run { notice("The hub is not running", true); return@withContext null }
        try {
            val r = g.sendSms(source, address, body, sim)
            _state.update { it.copy(sends = it.sends + (r.requestId to r)) }
            if (fromNotification != null) replies[r.requestId] = source to fromNotification
            r
        } catch (e: CoreException) {
            val why = if (e is CoreException.Unreachable) "${name(source)} is away. Sending needs it back." else Texts.failure(e.message, name(source))
            if (fromNotification == null) notice(why, true)
            log("send_sms failed: ${e.message}")
            null
        }
    }

    fun sendTextFromNotification(source: String, thread: String, address: String, body: String, sim: UInt?) {
        scope.launch {
            val r = sendText(source, address, body, sim, fromNotification = thread)
            if (r == null) {
                val failed = SmsSendRequest("local-${clock()}", source, address, body, sim, SmsSendState.FAILED, "${name(source)} is away", null, clock().toULong())
                withContext(io) { platform.replyChanged(source, thread, failed, name(source)) }
            }
        }
    }

    /** The conversation was opened here: it is read here, and on the phone where Android allows it. */
    fun markRead(source: String, thread: String) {
        val g = gateway ?: return
        platform.withdrawText(source, thread)
        scope.launch(io) { runCatching { g.smsMarkRead(source, thread) }.onFailure { log("sms_mark_read failed: ${it.message}") } }
    }

    fun updateSmsSettings(patch: SmsSettingsPatch) = act(PhoneBusy.SMS_SETTINGS) { g ->
        val s = g.updateSmsSettings(patch)
        _state.update { it.copy(smsSettings = s) }
        if (!s.showFromOthers) platform.withdrawText(null, null)
    }

    fun clearSmsHistory(source: String) = act(PhoneBusy.SMS_SETTINGS) { g ->
        g.clearSmsHistory(source)
        notice("Messages cleared on this device", false)
    }

    // ---- Calls ----

    /** One page of a phone's call log, newest first. */
    suspend fun loadCallLog(source: String, before: CallRecord?, query: String? = null, limit: Int = PAGE): List<CallRecord> = withContext(io) {
        val g = gateway ?: return@withContext emptyList()
        try {
            g.listCallHistory(source, before?.time, before?.id, limit.toUInt(), query?.trim()?.ifEmpty { null })
        } catch (e: CoreException) {
            log("could not read the call log: ${e.message}")
            emptyList()
        }
    }

    /** Answer, decline, hang up, mute: the phone confirms or says why not. */
    fun callAction(source: String, callId: String, action: CallAction) {
        if (action == CallAction.SILENCE) _state.update { it.copy(silenced = it.silenced + "$source|$callId") }
        act(PhoneBusy.call(source), quietFailure = true) { g ->
            try {
                g.callAction(source, callId, action)
                if (action == CallAction.SILENCE) {
                    val s = _state.value
                    platform.callsChanged(source, name(source), s.callsOf(source), s.ringing?.takeIf { it.source == source }, s.silenced)
                }
            } catch (e: CoreException) {
                if (action == CallAction.SILENCE) _state.update { it.copy(silenced = it.silenced - "$source|$callId") }
                notice(if (e is CoreException.Unreachable) "${name(source)} is away" else CallWords.refusal(e.message, name(source)), true)
            }
        }
    }

    fun dial(source: String, number: String, sim: UInt?) = act(PhoneBusy.dial(source), quietFailure = true) { g ->
        try {
            g.dial(source, number.trim(), sim)
            notice("${name(source)} is calling ${number.trim()}", false)
        } catch (e: CoreException) {
            notice(if (e is CoreException.Unreachable) "${name(source)} is away. Calling needs it awake." else CallWords.refusal(e.message, name(source)), true)
        }
    }

    /** The Calls paper was opened: its missed calls are seen. */
    fun callsSeen(source: String) {
        val now = clock()
        _state.update { it.copy(callsSeenAt = it.callsSeenAt + (source to now)) }
        runCatching { saveSeen(_state.value.callsSeenAt) }
    }

    /** The in-app incoming-call surface was put away without an answer (it stays a notification). */
    fun dismissRinging() = _state.update { it.copy(ringing = null) }

    // ---- Media ----

    fun mediaCommand(source: String, sessionId: String, action: MediaAction, positionMs: Long? = null) = act(PhoneBusy.media(source), quietFailure = true) { g ->
        try {
            g.mediaCommand(source, sessionId, action, positionMs?.toULong())
        } catch (e: CoreException) {
            notice(if (e is CoreException.Unreachable) "${name(source)} is away" else e.message ?: "That did not work", true)
        }
    }

    fun setVolume(source: String, level: Int) = act(PhoneBusy.media(source), quietFailure = true) { g ->
        runCatching { g.setMediaVolume(source, level.coerceAtLeast(0).toUInt()) }
    }

    // ---- Files on another device ----

    /** The other device's roots; throws [CoreException] (the page says why). */
    suspend fun roots(device: String): List<StorageRoot> = withContext(io) {
        (gateway ?: throw CoreException.Stopped("The hub is not running")).storageRoots(device)
    }

    suspend fun list(device: String, root: String, path: String, cursor: String?, sort: StorageSort, descending: Boolean): StorageListing = withContext(io) {
        (gateway ?: throw CoreException.Stopped("The hub is not running")).storageList(device, root, path, cursor, LIST_PAGE, sort, descending)
    }

    /** A cached thumbnail's local path, or null. Never throws. */
    suspend fun thumbnail(device: String, root: String, path: String, maxPx: Int): String? = withContext(io) {
        runCatching { gateway?.storageThumbnail(device, root, path, maxPx.coerceIn(16, 1024).toUInt()) }.getOrNull()
    }

    /** Copies files and folders here (Downloads/AxiHub); the transfer shows in Transfers. */
    fun copyHere(device: String, root: String, paths: List<String>, onStarted: (Transfer) -> Unit = {}) = act(PhoneBusy.fetch(device)) { g ->
        val t = g.storageFetch(device, root, paths, null)
        onStarted(t)
    }

    /** One file fetched for a quick look; its local path. Throws [CoreException]. */
    suspend fun openFile(device: String, root: String, path: String): String = withContext(io) {
        (gateway ?: throw CoreException.Stopped("The hub is not running")).storageOpen(device, root, path)
    }

    /** Puts local files (already copied to app storage) into a folder of the other device. */
    /** A new folder for an upload's copies, or null when this controller keeps none. */
    fun newUploadBatch(): java.io.File? = uploads?.newBatch()

    /** An upload that never started: its copies go now. */
    fun discardUpload(batch: java.io.File) { uploads?.discard(batch) }

    /**
     * Sends the copies in [batch] to [device]'s folder. The batch is deleted when the transfer
     * ends, or at once when it cannot start.
     */
    fun upload(device: String, root: String, dir: String, batch: java.io.File, localPaths: List<String>, onDone: (Transfer?) -> Unit) =
        act(PhoneBusy.upload(device), onFailed = { uploads?.discard(batch); onDone(null) }) { g ->
            val t = g.sendFilesTo(device, localPaths, root, dir)
            uploads?.track(t.id, batch)
            onDone(t)
        }

    // ---- Screen, as the viewer ----

    /**
     * Asks [device] to show its screen; packets go to [sink] (the engine's player). Returns the
     * session, or null with the reason as a notice.
     */
    suspend fun startScreen(device: String, sink: dev.axihub.screen.ScreenPacketSink): dev.axihub.core.ScreenSession? = withContext(io) {
        val g = gateway ?: run { notice("The hub is not running", true); return@withContext null }
        try {
            val request = ScreenBridge.toCore(dev.axihub.screen.ScreenRequest(audio = false, control = true))
            val s = g.screenStart(device, request, ScreenBridge.packetSink(sink))
            _state.update { it.copy(viewing = it.viewing + (device to s)) }
            s
        } catch (e: CoreException) {
            notice(if (e is CoreException.Unreachable) "${name(device)} is away" else e.message ?: "The screen could not start", true)
            null
        }
    }

    fun stopScreen(sessionId: String) {
        val g = gateway ?: return
        scope.launch(io) { runCatching { g.screenStop(sessionId) } }
    }

    fun screenInput(sessionId: String, events: List<dev.axihub.screen.ScreenInput>) {
        val g = gateway ?: return
        if (events.isEmpty()) return
        scope.launch(io) { runCatching { g.screenInput(sessionId, events.map(ScreenBridge::toCore)) } }
    }

    fun requestKeyframe(sessionId: String) {
        val g = gateway ?: return
        scope.launch(io) { runCatching { g.screenRequestKeyframe(sessionId) } }
    }

    /** Forgets an ended viewer session (the page was left). */
    fun forgetScreen(device: String) = _state.update { it.copy(viewing = it.viewing - device) }

    // ---- Activity ----

    suspend fun loadActivity(device: String?, before: ActivityEntry?, limit: Int = PAGE): List<ActivityEntry> = withContext(io) {
        runCatching { gateway?.listActivity(device, before?.id, limit.toUInt()) }.getOrNull().orEmpty()
    }

    fun clearActivity() = act(PhoneBusy.CLEAR_ACTIVITY) { g ->
        g.clearActivity(null)
        _state.update { it.copy(activity = emptyList()) }
        notice("Activity cleared on this device", false)
    }

    // ---- Helpers ----

    private fun done() = Job().apply { complete() }

    private fun act(key: String, quietFailure: Boolean = false, onFailed: () -> Unit = {}, block: (PhoneGateway) -> Unit): Job {
        val g = gateway
        if (g == null || !g.phoneAvailable) {
            notice(if (g == null) "The hub is not running" else "Not available yet on this device", true)
            onFailed()
            return done()
        }
        _state.update { it.copy(busy = it.busy + key) }
        return scope.launch(io) {
            try {
                block(g)
            } catch (e: CoreException) {
                onFailed()
                if (!quietFailure) notice(e.message ?: "That did not work", true)
                log("$key failed: ${e.message}")
            } finally {
                _state.update { it.copy(busy = it.busy - key) }
            }
        }
    }

    companion object {
        /** The head of each list kept in the state. */
        val HEAD = 50u
        const val PAGE = 50
        val LIST_PAGE = 200u
        const val RELOAD_DELAY_MS = 300L

        /** The phase 3 events this controller takes (the sink side). */
        fun isPhoneEvent(e: HubEvent): Boolean = when (e) {
            is HubEvent.SmsChanged, is HubEvent.SmsRemoved, is HubEvent.SmsHistoryChanged, is HubEvent.SmsSendChanged,
            is HubEvent.CallsChanged, is HubEvent.CallHistoryChanged, is HubEvent.MediaChanged, is HubEvent.ActivityAdded,
            is HubEvent.NetworkHealthChanged, is HubEvent.ClipboardExchanged, is HubEvent.ScreenChanged,
            is HubEvent.PhoneAppsChanged,
            -> true
            else -> false
        }

        /** A call that is ringing towards the user, the one an incoming-call surface shows. */
        fun ringingCall(s: PhoneState): Pair<String, CallInfo>? {
            val r = s.ringing ?: return null
            val call = s.callsOf(r.source).firstOrNull { it.id == r.callId && it.state == CallState.RINGING } ?: return null
            return r.source to call
        }

        /** A call in progress (not ringing) on any phone, for the in-call surface. */
        fun activeCall(s: PhoneState): Pair<String, CallInfo>? {
            for ((source, calls) in s.calls) {
                calls.firstOrNull { it.state == CallState.ACTIVE || it.state == CallState.DIALING || it.state == CallState.HELD }?.let { return source to it }
            }
            return null
        }
    }
}
