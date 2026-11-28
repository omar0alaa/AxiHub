package dev.axihub.sync

import dev.axihub.core.ClipboardContent
import dev.axihub.core.ClipboardKind
import dev.axihub.core.ClipboardReceived
import dev.axihub.core.ClipboardSettingsPatch
import dev.axihub.core.FileSettingsPatch
import dev.axihub.core.HistoryApp
import dev.axihub.core.HubEvent
import dev.axihub.core.NotificationAppMode
import dev.axihub.core.NotificationChanged
import dev.axihub.core.NotificationItem
import dev.axihub.core.NotificationListState
import dev.axihub.core.NotificationSettingsPatch
import dev.axihub.core.NotificationState
import dev.axihub.core.PostedNotification
import dev.axihub.core.Transfer
import dev.axihub.core.CoreException
import dev.axihub.core.PairedDevice
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/**
 * What the controller asks of the Android platform. [AndroidSyncPlatform] implements it; tests
 * record the calls. Every method may be called from a background thread.
 */
interface SyncPlatform {
    /** Puts received content on the local clipboard. False when it could not. */
    fun writeClipboard(content: ClipboardContent): Boolean

    /** Shows another device's notification here ([alert]: with sound and heads-up). */
    fun present(item: NotificationItem, deviceName: String, iconPath: String?, alert: Boolean)

    /** Removes the presentation of one notification. */
    fun withdraw(source: String, key: String)

    /** Removes every presentation, or those of one device. */
    fun withdrawAll(source: String?)

    /** After a reply from a presentation: show it was sent, or why not. */
    fun replyResult(source: String, key: String, text: String, error: String?)

    /** Performs an action on one of this device's real notifications. Null when done, else why not. */
    fun performLocal(key: String, actionId: String, text: String?): String?

    /** Cancels one of this device's real notifications. */
    fun cancelLocal(key: String): Boolean

    fun ringStart(from: String, fromName: String)
    fun ringStop()
    /** A link or text arrived; [openNow] is the core's open_links setting (open it at once when on screen). */
    fun linkReceived(from: String, fromName: String, text: String, openNow: Boolean)
    fun transferChanged(transfer: Transfer, peerName: String)
}

/**
 * The phase 2 state holder, beside [dev.axihub.hub.HubController]: the UI reads [state] and calls
 * the actions; the platform side (the notification listener, the clipboard worker client, the
 * tile and the share sheet) hands local happenings in; events from the core come in through
 * [onSyncEvents] and are both reduced into [state] and turned into platform effects.
 *
 * Rules the shell enforces here, before the core sees anything:
 * - Content marked sensitive is never handed to the gateway.
 * - Backfilled notifications are never presented; presentations follow `show_from_others`.
 * - Nothing fails loudly when the hub has no phase 2 (or is not running): actions report "not available".
 *
 * Threading as in HubController: events arrive on the core's thread, commands run on [io], and
 * every state change is an atomic [MutableStateFlow.update].
 */
class SyncController(
    private val scope: CoroutineScope,
    private val io: CoroutineDispatcher,
    private val platform: SyncPlatform,
    private val notice: (text: String, isError: Boolean) -> Unit,
    private val log: (String) -> Unit,
    /** The paired devices as the hub knows them (names, online state). */
    private val devices: () -> List<PairedDevice>,
    private val clock: () -> Long = System::currentTimeMillis,
    /** Keeps shared items open while the transfer that sends them runs. */
    private val content: ContentLease = ContentLease.None,
) : SyncListener {

    private val _state = MutableStateFlow(SyncState())
    val state: StateFlow<SyncState> = _state.asStateFlow()

    @Volatile private var core: SyncGateway? = null
    @Volatile private var fake: FakeSyncGateway? = null

    /** The demo's synthetic devices while it runs (debug builds), else null. */
    @Volatile private var demoDevices: List<PairedDevice>? = null

    /** The devices phase 2 talks about: the demo's while it runs, else the paired ones. */
    private fun known(): List<PairedDevice> = demoDevices ?: devices()

    /** The gateway phase 2 talks to: the demo's fake while it runs, else the core's. */
    private val gateway: SyncGateway? get() = fake ?: core

    /** Notifications handed in while no core could take them (the listener can start first). */
    private val pending = LinkedHashMap<String, PostedNotification?>()

    /** Presentations shown here, as "source|key". */
    private val presented = java.util.concurrent.ConcurrentHashMap.newKeySet<String>()

    private val iconCache = java.util.concurrent.ConcurrentHashMap<String, String>()
    @Volatile private var unavailableLogged = false

    // ---- Lifecycle ----

    /** The hub started: phase 2 runs on [gateway] when it implements it. */
    fun attach(gateway: SyncGateway) {
        core = gateway
        if (fake == null) connect(gateway)
    }

    /** The hub stopped. */
    fun detach() {
        core?.setSyncListener(null)
        core = null
        if (fake == null) _state.update { it.copy(available = false, busy = emptySet()) }
    }

    /**
     * Debug builds: runs phase 2 against [FakeSyncGateway] filled with demo data for the paired
     * devices, or goes back to the core. Nothing is presented, rung or written while it runs.
     */
    fun setDemo(on: Boolean, selfId: String = "self", synthetic: List<PairedDevice>? = null, selfAndroid: Boolean = true) {
        if (on == (fake != null)) return
        if (on) {
            demoDevices = synthetic
            val f = FakeSyncGateway(clock, scope = CoroutineScope(scope.coroutineContext + io), selfId = selfId)
            // This device's own history is readable too (list_notifications with source = self).
            f.seed(known().map { FakeSyncGateway.DemoDevice(it.id, it.name, Features.isAndroid(it)) } + listOfNotNull(FakeSyncGateway.DemoDevice(selfId, "This device", true).takeIf { selfAndroid && synthetic != null }))
            f.unreachable = { id -> id != selfId && known().firstOrNull { it.id == id }?.state != dev.axihub.core.ConnectionState.ONLINE }
            core?.setSyncListener(null)
            fake = f
            _state.update { SyncState(demo = true, worker = it.worker, listener = it.listener) }
            log("demo data on: everyday sync runs against a simulated core")
            connect(f)
        } else {
            fake?.setSyncListener(null)
            fake = null
            demoDevices = null
            _state.update { SyncState(worker = it.worker, listener = it.listener) }
            log("demo data off")
            core?.let { connect(it) }
        }
    }

    private fun connect(g: SyncGateway) {
        g.setSyncListener(this)
        _state.update { it.copy(available = g.syncAvailable) }
        if (!g.syncAvailable) {
            if (!unavailableLogged) log("everyday sync is not available in this hub; its features show as not available")
            unavailableLogged = true
            return
        }
        scope.launch(io) {
            runCatching {
                val clip = g.getClipboardSettings()
                val notif = g.getNotificationSettings()
                val files = g.getFileSettings()
                val last = g.getLastClipboard()
                val transfers = g.listTransfers()
                _state.update { s ->
                    var n = s.copy(clipboardSettings = clip, notificationSettings = notif, fileSettings = files, lastClipboard = last)
                    for (t in transfers) n = SyncReducer.upsertTransfer(n, t)
                    n
                }
                log("everyday sync is ready: settings, ${transfers.size} transfers and the last clipboard read from the hub")
            }.onFailure { log("could not load the sync settings: ${it.message}") }
            for (d in known()) reloadActive(g, d.id)
            refreshAppsNow(g)
            flushPending(g)
        }
    }

    /** The paired list changed: forget and withdraw what belonged to devices no longer paired. */
    fun pairedChanged(ids: Set<String>) {
        // The demo follows its own synthetic devices, not the paired list.
        if (fake != null) return
        val gone = _state.value.active.keys - ids
        for (source in gone) platform.withdrawAll(source)
        presented.removeIf { p -> p.substringBefore('|') !in ids }
        _state.update { SyncReducer.keepDevices(it, ids) }
        // Devices the attach did not see yet (the paired list can arrive after it): read their active notifications now.
        val g = gateway
        if (g != null && g.syncAvailable) {
            val fresh = ids - _state.value.active.keys
            if (fresh.isNotEmpty()) scope.launch(io) { fresh.forEach { reloadActive(g, it) } }
        }
    }

    fun setWorkerStatus(status: WorkerStatus) = _state.update { it.copy(worker = status) }

    fun setListenerStatus(status: ListenerStatus) = _state.update { if (it.listener == status) it else it.copy(listener = status) }

    // ---- Events from the core ----

    /**
     * Events from the real core, as [dev.axihub.hub.HubController] receives them. While the demo
     * runs, phase 2 follows the fake, so the core's own events are left alone.
     */
    fun onCoreEvents(events: List<HubEvent>) {
        if (fake != null) return
        val mine = events.filter { isSyncEvent(it) }
        if (mine.isNotEmpty()) onSyncEvents(mine)
    }

    override fun onSyncEvents(events: List<HubEvent>) {
        _state.update { SyncReducer.apply(it, events, clock()) }
        val demo = fake != null
        for (e in events) {
            when (e) {
                is HubEvent.ClipboardReceived -> clipboardReceived(e.v1, demo)
                is HubEvent.NotificationChanged -> if (!demo) notificationChanged(e.v1)
                is HubEvent.NotificationHistoryChanged -> gateway?.let { g -> scope.launch(io) { reloadActive(g, e.v1.source) } }
                is HubEvent.NotificationActionRequested -> scope.launch(io) {
                    val error = platform.performLocal(e.v1.key, e.v1.actionId, e.v1.text)
                    log(
                        "notification action asked by ${name(e.v1.from)}" + (if (e.v1.text != null) " (a reply)" else "") +
                            (if (error == null) ": done" else ": not done, $error"),
                    )
                }
                is HubEvent.NotificationDismissRequested -> scope.launch(io) {
                    val done = platform.cancelLocal(e.v1.key)
                    if (!done) log("${name(e.v1.from)} dismissed a notification that is no longer showing here")
                }
                is HubEvent.TransferChanged -> {
                    if (e.v1.state.isFinal) content.release(e.v1.id)
                    if (!demo) scope.launch(io) { platform.transferChanged(e.v1, name(e.v1.peer)) }
                }
                is HubEvent.LinkReceived -> if (!demo) {
                    val open = _state.value.fileSettings?.openLinks == true
                    scope.launch(io) { platform.linkReceived(e.v1.from, name(e.v1.from), e.v1.text, open) }
                }
                is HubEvent.RingRequested -> if (!demo) {
                    log("${name(e.v1.from)} asked this device to ring")
                    scope.launch(io) { platform.ringStart(e.v1.from, name(e.v1.from)) }
                }
                is HubEvent.RingStopped -> if (!demo) scope.launch(io) { platform.ringStop() }
                // Pairing, nearby, self and log events are the hub controller's; ring_state_changed is state only.
                else -> Unit
            }
        }
    }

    private fun clipboardReceived(r: ClipboardReceived, demo: Boolean) {
        val what = describe(r.content)
        if (!r.apply || demo) {
            log("clipboard: $what from ${name(r.from)}, not applied${if (demo) " (demo)" else ""}")
            return
        }
        scope.launch(io) {
            val ok = platform.writeClipboard(r.content)
            log("clipboard: $what from ${name(r.from)}, ${if (ok) "applied" else "could not be applied"}")
        }
    }

    /**
     * The core decides whether to present (`present`: new or changed, not backfill, shown from
     * others, source not silenced); this shell presents when it says so, and withdraws a
     * presentation when the item becomes dismissed.
     */
    private fun notificationChanged(c: NotificationChanged) {
        val item = c.item
        val id = "${item.source}|${item.key}"
        if (item.state == NotificationState.DISMISSED) {
            if (presented.remove(id)) scope.launch(io) { platform.withdraw(item.source, item.key) }
            return
        }
        if (!c.present) return
        presented += id
        val g = gateway
        scope.launch(io) {
            val icon = item.icon?.let { hash -> iconFor(g, hash) }
            platform.present(item, name(item.source), icon, alert = c.isNew)
        }
    }

    private fun iconFor(g: SyncGateway?, hash: String): String? {
        iconCache[hash]?.let { return it }
        val path = runCatching { g?.getNotificationIcon(hash) }.getOrNull() ?: return null
        iconCache[hash] = path
        return path
    }

    private fun reloadActive(g: SyncGateway, source: String) {
        if (!g.syncAvailable) return
        runCatching { g.listNotifications(source, NotificationListState.ACTIVE, null, ACTIVE_LIMIT, null, null) }
            .onSuccess { items -> _state.update { SyncReducer.bump(SyncReducer.setActive(it, source, items), source) } }
            .onFailure { log("could not load the notifications of ${name(source)}: ${it.message}") }
    }

    private fun name(id: String): String = known().firstOrNull { it.id == id }?.name ?: "Another device"

    // ---- Clipboard ----

    /**
     * Local clipboard content, from the worker, the tile, the share sheet or the app itself.
     * Sensitive content stops here. Returns false when it was not handed on.
     */
    fun clipboardLocalChanged(content: ClipboardContent, sensitive: Boolean, via: String): Boolean {
        if (sensitive) {
            log("clipboard ($via): ${describe(content)} marked sensitive, not sent")
            return false
        }
        val g = gateway
        if (g == null || !g.syncAvailable) return false
        scope.launch(io) {
            runCatching { g.clipboardLocalChanged(content, false) }
                .onSuccess { _state.update { s -> if (s.clipboardSettings?.autoSend == false) s else s.copy(lastClipboard = content) } }
                .onFailure { log("clipboard ($via): ${it.message}") }
        }
        return true
    }

    /**
     * The manual path (tile, share sheet, the device page): hands [content] in as the local
     * clipboard, then sends it to [deviceId] or to every device. Sensitive content is refused.
     */
    fun sendClipboard(deviceId: String?, content: ClipboardContent?, sensitive: Boolean, via: String): Job {
        if (sensitive) {
            notice("Not sent: the clipboard is marked sensitive", true)
            content?.let { log("clipboard ($via): ${describe(it)} marked sensitive, not sent") }
            return done()
        }
        return act(SyncBusy.sendClipboard(deviceId)) { g ->
            if (content != null) g.clipboardLocalChanged(content, false)
            g.sendClipboard(deviceId)
            if (content != null) _state.update { it.copy(lastClipboard = content) }
            log("clipboard ($via): ${content?.let(::describe) ?: "current content"} sent to ${deviceId?.let(::name) ?: "every device"}")
            notice(if (deviceId == null) "Clipboard sent" else "Clipboard sent to ${name(deviceId)}", false)
        }
    }

    fun updateClipboardSettings(patch: ClipboardSettingsPatch) = act(SyncBusy.CLIPBOARD_SETTINGS) { g ->
        val s = g.updateClipboardSettings(patch)
        _state.update { it.copy(clipboardSettings = s) }
    }

    // ---- Notifications: this device as a source ----

    /** From the notification listener. Queued while no core can take it. */
    fun notificationPosted(n: PostedNotification) {
        val g = gateway
        if (g == null || !g.syncAvailable) {
            synchronized(pending) {
                pending.remove(n.key)
                pending[n.key] = n
                while (pending.size > MAX_PENDING) pending.remove(pending.keys.first())
            }
            return
        }
        scope.launch(io) { runCatching { g.notificationPosted(n) }.onFailure { log("notification_posted failed: ${it.message}") } }
    }

    fun notificationRemoved(key: String) {
        val g = gateway
        if (g == null || !g.syncAvailable) {
            synchronized(pending) {
                // Posted and removed while waiting: nothing to tell. Otherwise remember the removal.
                if (pending.containsKey(key) && pending[key] != null) pending.remove(key) else pending[key] = null
            }
            return
        }
        scope.launch(io) { runCatching { g.notificationRemoved(key) }.onFailure { log("notification_removed failed: ${it.message}") } }
    }

    private fun flushPending(g: SyncGateway) {
        val items = synchronized(pending) { pending.entries.map { it.key to it.value }.also { pending.clear() } }
        if (items.isNotEmpty()) log("handing ${items.size} queued notification changes to the hub")
        for ((key, n) in items) runCatching { if (n != null) g.notificationPosted(n) else g.notificationRemoved(key) }
    }

    fun refreshApps() {
        val g = gateway ?: return
        if (!g.syncAvailable) return
        scope.launch(io) { refreshAppsNow(g) }
    }

    private fun refreshAppsNow(g: SyncGateway) {
        runCatching { g.listNotificationApps() }.onSuccess { apps -> _state.update { it.copy(apps = apps) } }
    }

    fun setAppMode(appId: String, mode: NotificationAppMode) = act(SyncBusy.appMode(appId)) { g ->
        g.setNotificationAppMode(appId, mode)
        _state.update { s -> s.copy(apps = s.apps.map { if (it.appId == appId) it.copy(mode = mode) else it }) }
    }

    // ---- Notifications: sink ----

    /** One page of a device's notifications (history when [all]), newest first. Empty on failure. */
    suspend fun loadNotifications(source: String, all: Boolean, filter: History.Filter, beforeSeq: ULong?, limit: Int): List<NotificationItem> =
        withContext(io) {
            val g = gateway ?: return@withContext emptyList()
            if (!g.syncAvailable) return@withContext emptyList()
            try {
                g.listNotifications(
                    source, if (all) NotificationListState.ALL else NotificationListState.ACTIVE, beforeSeq, limit.toUInt(),
                    filter.query.trim().ifEmpty { null }, filter.appId,
                )
            } catch (e: CoreException) {
                log("could not load notifications: ${e.message}")
                emptyList()
            }
        }

    /** The apps in the stored copy of a device's notifications, with counts: the history's app filter. */
    suspend fun loadHistoryApps(source: String): List<HistoryApp> = withContext(io) {
        val g = gateway ?: return@withContext emptyList()
        if (!g.syncAvailable) return@withContext emptyList()
        try {
            g.listNotificationHistoryApps(source)
        } catch (e: CoreException) {
            log("could not load the apps of ${name(source)}'s history: ${e.message}")
            emptyList()
        }
    }

    suspend fun iconPath(hash: String): String? = withContext(io) { iconFor(gateway, hash) }

    /** Received and kept, but not presented here (the per-device "silent" switch). */
    fun setDeviceSilent(deviceId: String, silent: Boolean) = act(SyncBusy.NOTIFICATION_SETTINGS) { g ->
        val current = g.getNotificationSettings().silentDevices
        val next = if (silent) (current + deviceId).distinct() else current - deviceId
        val s = g.updateNotificationSettings(Patches.notifications(silentDevices = next))
        _state.update { it.copy(notificationSettings = s) }
        if (silent) {
            presented.removeIf { it.substringBefore('|') == deviceId }
            platform.withdrawAll(deviceId)
        }
    }

    /** An action or reply, from the app or from a presentation ([fromPresentation] updates it afterwards). */
    fun notificationAction(source: String, key: String, actionId: String, text: String?, fromPresentation: Boolean = false): Job =
        act(
            SyncBusy.action(source, key), quiet = fromPresentation,
            onFailed = { if (fromPresentation && text != null) platform.replyResult(source, key, text, "AxiHub is not connected right now.") },
        ) { g ->
            try {
                g.notificationAction(source, key, actionId, text)
                if (fromPresentation && text != null) platform.replyResult(source, key, text, null)
                else if (text != null) notice("Reply sent", false)
            } catch (e: CoreException) {
                val why = if (e is CoreException.Unreachable) "${name(source)} is offline. Try again when it is back." else e.message ?: "That did not work"
                if (fromPresentation && text != null) platform.replyResult(source, key, text, why) else notice(why, true)
            }
        }

    fun notificationDismiss(source: String, key: String) = act(SyncBusy.dismiss(source, key)) { g ->
        g.notificationDismiss(source, key)
    }

    fun clearHistory(source: String?) = act(SyncBusy.CLEAR_HISTORY) { g ->
        g.clearNotificationHistory(source)
        notice("History cleared on this device", false)
    }

    fun updateNotificationSettings(patch: NotificationSettingsPatch) = act(SyncBusy.NOTIFICATION_SETTINGS) { g ->
        val s = g.updateNotificationSettings(patch)
        _state.update { it.copy(notificationSettings = s) }
        if (!s.showFromOthers) {
            presented.clear()
            platform.withdrawAll(null)
        }
    }

    // ---- Files and links ----

    fun sendContent(deviceId: String, items: List<ContentItem>, onFailed: () -> Unit = {}): Job =
        act(SyncBusy.sendFiles(deviceId), onFailed = onFailed) { g ->
            val t = g.sendContent(deviceId, items)
            // Held open until the transfer ends (its final event releases them).
            content.bind(t.id, items.map { it.id })
            // A fast transfer may have reported already; never replace a newer value with the first one.
            _state.update { if (it.transfers.containsKey(t.id)) it else SyncReducer.upsertTransfer(it, t) }
            if (_state.value.transfers[t.id]?.state?.isFinal == true) content.release(t.id)
            log("sending ${items.size} ${if (items.size == 1) "file" else "files"} to ${name(deviceId)}")
        }

    fun acceptTransfer(id: String) = act(SyncBusy.transfer(id)) { it.acceptTransfer(id) }
    fun declineTransfer(id: String) = act(SyncBusy.transfer(id)) { it.declineTransfer(id) }
    fun cancelTransfer(id: String) = act(SyncBusy.transfer(id)) { it.cancelTransfer(id) }

    /** Forgets the finished transfers, here and in the core. */
    fun clearFinishedTransfers() = act(SyncBusy.CLEAR_TRANSFERS) { g ->
        g.clearFinishedTransfers()
        _state.update { SyncReducer.clearFinished(it) }
    }

    fun updateFileSettings(patch: FileSettingsPatch) = act(SyncBusy.FILE_SETTINGS) { g ->
        val s = g.updateFileSettings(patch)
        _state.update { it.copy(fileSettings = s) }
    }

    fun sendLink(deviceId: String, text: String) = act(SyncBusy.link(deviceId)) { g ->
        g.sendLink(deviceId, text.trim())
        notice("Sent to ${name(deviceId)}", false)
    }

    // ---- Ring ----

    fun ring(deviceId: String) = act(SyncBusy.ring(deviceId)) { g ->
        g.ring(deviceId)
        _state.update { it.copy(ringingOut = it.ringingOut + (deviceId to clock())) }
    }

    fun stopRing(deviceId: String) = act(SyncBusy.ring(deviceId)) { g ->
        try {
            g.stopRing(deviceId)
        } finally {
            _state.update { it.copy(ringingOut = it.ringingOut - deviceId) }
        }
    }

    /** Forgets a ring this device started (it is surely over, or the device dropped). */
    fun forgetRing(deviceId: String) = _state.update { it.copy(ringingOut = it.ringingOut - deviceId) }

    /** The user stopped the ringing here (or it ran out): tells the devices that asked. */
    fun stopLocalRing() {
        val wasRinging = _state.value.ringIn != null
        _state.update { it.copy(ringIn = null) }
        scope.launch(io) {
            platform.ringStop()
            if (wasRinging) endedRing()
        }
    }

    private fun endedRing() {
        val g = gateway ?: return
        if (!g.syncAvailable) return
        runCatching { g.ringEnded(null) }.onFailure { log("ring_ended failed: ${it.message}") }
    }

    // ---- Helpers ----

    private fun done() = Job().apply { complete() }

    /** Runs a command on [io], marks [key] busy meanwhile, and reports failures. */
    private fun act(key: String, quiet: Boolean = false, onFailed: () -> Unit = {}, block: (SyncGateway) -> Unit): Job {
        val g = gateway
        if (g == null) {
            if (!quiet) notice("The hub is not running", true)
            onFailed()
            return done()
        }
        if (!g.syncAvailable) {
            if (!quiet) notice("Not available yet on this device", true)
            onFailed()
            return done()
        }
        _state.update { it.copy(busy = it.busy + key) }
        return scope.launch(io) {
            try {
                block(g)
            } catch (e: CoreException) {
                onFailed()
                if (!quiet) notice(e.message ?: "That did not work", true)
                log("$key failed: ${e.message}")
            } finally {
                _state.update { it.copy(busy = it.busy - key) }
            }
        }
    }

    companion object {
        const val ACTIVE_LIMIT = 200u
        const val MAX_PENDING = 100

        /** The events [onCoreEvents] takes from the hub's own stream. */
        fun isSyncEvent(e: HubEvent): Boolean = when (e) {
            is HubEvent.ClipboardReceived, is HubEvent.NotificationChanged, is HubEvent.NotificationHistoryChanged,
            is HubEvent.NotificationActionRequested, is HubEvent.NotificationDismissRequested, is HubEvent.TransferChanged,
            is HubEvent.TransfersCleared, is HubEvent.LinkReceived, is HubEvent.RingRequested, is HubEvent.RingStopped, is HubEvent.RingStateChanged,
            -> true
            else -> false
        }

        /** Type and size only: clipboard contents never go to the log. */
        fun describe(c: ClipboardContent): String = when (c.kind) {
            ClipboardKind.TEXT -> "text, ${c.text?.length ?: 0} chars"
            ClipboardKind.IMAGE -> "image (${c.mime}), ${c.size} bytes"
        }
    }
}
