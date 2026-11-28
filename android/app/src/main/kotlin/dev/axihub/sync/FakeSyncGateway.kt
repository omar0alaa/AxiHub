package dev.axihub.sync

import dev.axihub.core.ClipboardContent
import dev.axihub.core.ClipboardKind
import dev.axihub.core.ClipboardReceived
import dev.axihub.core.ClipboardSettings
import dev.axihub.core.ClipboardSettingsPatch
import dev.axihub.core.FileSettings
import dev.axihub.core.FileSettingsPatch
import dev.axihub.core.HistoryApp
import dev.axihub.core.HubEvent
import dev.axihub.core.RingState
import dev.axihub.core.NotificationAction
import dev.axihub.core.NotificationApp
import dev.axihub.core.NotificationAppMode
import dev.axihub.core.NotificationChanged
import dev.axihub.core.NotificationItem
import dev.axihub.core.NotificationListState
import dev.axihub.core.NotificationSettings
import dev.axihub.core.NotificationSettingsPatch
import dev.axihub.core.NotificationState
import dev.axihub.core.PostedNotification
import dev.axihub.core.SourceRef
import dev.axihub.core.Transfer
import dev.axihub.core.TransferDirection
import dev.axihub.core.TransferItem
import dev.axihub.core.TransferOrigin
import dev.axihub.core.TransferState
import dev.axihub.core.TransfersCleared
import dev.axihub.core.CoreException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/**
 * A phase 2 core in memory, following the contract's rules: deduplication by key and seq,
 * paging newest first, offline sources, dismissals both ways, transfers with progress. Unit
 * tests drive it directly; debug builds can run the UI against it (the demo, marked in lilac
 * on every page), so the screens can be developed before the core has phase 2.
 *
 * When [scope] is set, transfers progress by themselves; otherwise tests move them with
 * [progress] and [finish].
 */
class FakeSyncGateway(
    private val clock: () -> Long = System::currentTimeMillis,
    private val scope: CoroutineScope? = null,
    private val selfId: String = "self",
) : SyncGateway {
    override val syncAvailable = true

    @Volatile private var listener: SyncListener? = null
    private val lock = Any()

    val calls: MutableList<String> = java.util.Collections.synchronizedList(mutableListOf())
    var clipSettings = ClipboardSettings(autoSend = true, autoApply = true, maxImageBytes = 10uL * 1024u * 1024u)
    var notifSettings = NotificationSettings(showFromOthers = true, historyDays = 30u, silentDevices = emptyList())
    var fileConfig = FileSettings(receiveDir = "Downloads/AxiHub", autoAccept = true, openLinks = false)
    var lastClip: ClipboardContent? = null

    /** Devices that do not answer: commands that need them fail as `unreachable`. */
    var unreachable: (String) -> Boolean = { false }

    /** What this device handed in as a notification source. */
    val posted: MutableList<PostedNotification> = java.util.Collections.synchronizedList(mutableListOf())
    val removed: MutableList<String> = java.util.Collections.synchronizedList(mutableListOf())

    private val stored = HashMap<String, MutableList<NotificationItem>>()
    private val seqs = HashMap<String, ULong>()
    private val apps = LinkedHashMap<String, NotificationApp>()
    private val transfers = LinkedHashMap<String, Transfer>()
    private var nextTransfer = 1

    override fun setSyncListener(listener: SyncListener?) {
        this.listener = listener
    }

    fun emit(vararg events: HubEvent) {
        listener?.onSyncEvents(events.toList())
    }

    private fun now() = clock().toULong()

    private fun nextSeq(source: String): ULong = ((seqs[source] ?: 0uL) + 1uL).also { seqs[source] = it }

    private fun reachable(deviceId: String, what: String) {
        if (unreachable(deviceId)) throw CoreException.Unreachable("The device is offline, so $what could not be sent. Try again when it is back.")
    }

    // ---- Clipboard ----

    override fun clipboardLocalChanged(content: ClipboardContent?, sensitive: Boolean) {
        calls += "clipboardLocalChanged(${content?.kind},sensitive=$sensitive)"
        if (content == null || sensitive || !clipSettings.autoSend) return
        lastClip = content.copy(origin = selfId, size = (content.text?.toByteArray()?.size ?: content.size.toInt()).toULong())
    }

    override fun sendClipboard(deviceId: String?) {
        calls += "sendClipboard($deviceId)"
        if (deviceId != null) reachable(deviceId, "the clipboard")
        if (lastClip == null) throw CoreException.InvalidArgument("There is nothing on the clipboard to send.")
    }

    override fun getClipboardSettings() = clipSettings
    override fun updateClipboardSettings(patch: ClipboardSettingsPatch): ClipboardSettings {
        calls += "updateClipboardSettings"
        clipSettings = ClipboardSettings(
            patch.autoSend ?: clipSettings.autoSend,
            patch.autoApply ?: clipSettings.autoApply,
            patch.maxImageBytes ?: clipSettings.maxImageBytes,
        )
        return clipSettings
    }

    override fun getLastClipboard() = lastClip

    /** Another device copied something. */
    fun receiveClipboard(from: String, text: String) {
        val content = ClipboardContent(ClipboardKind.TEXT, "text/plain", text, null, text.toByteArray().size.toULong(), from, now())
        lastClip = content
        emit(HubEvent.ClipboardReceived(ClipboardReceived(from, content, apply = clipSettings.autoApply)))
    }

    // ---- Notifications: this device as a source ----

    override fun notificationPosted(notification: PostedNotification) {
        calls += "notificationPosted(${notification.key})"
        posted += notification
        synchronized(lock) {
            val app = apps[notification.appId]
            apps[notification.appId] = NotificationApp(
                notification.appId, notification.appName, app?.mode ?: NotificationAppMode.SYNC,
                (if (notification.time == 0uL) now() else notification.time),
            )
        }
    }

    override fun notificationRemoved(key: String) {
        calls += "notificationRemoved($key)"
        removed += key
    }

    override fun listNotificationApps(): List<NotificationApp> = synchronized(lock) {
        apps.values.sortedByDescending { it.lastSeen ?: 0uL }
    }

    override fun setNotificationAppMode(appId: String, mode: NotificationAppMode) {
        calls += "setNotificationAppMode($appId,$mode)"
        synchronized(lock) {
            val app = apps[appId] ?: NotificationApp(appId, appId, mode, null)
            apps[appId] = app.copy(mode = mode)
        }
    }

    // ---- Notifications: sink ----

    override fun listNotifications(
        source: String,
        state: NotificationListState,
        beforeSeq: ULong?,
        limit: UInt,
        query: String?,
        appId: String?,
    ): List<NotificationItem> = synchronized(lock) {
        val filter = History.Filter(query.orEmpty(), appId)
        stored[source].orEmpty()
            .filter { state == NotificationListState.ALL || it.state == NotificationState.ACTIVE }
            .filter { beforeSeq == null || it.seq < beforeSeq }
            .filter { History.matches(it, filter) }
            .sortedWith(History.newestFirst)
            .take(limit.toInt())
    }

    /** What the core reports for a change: `present` as it decides it. */
    private fun changed(item: NotificationItem, isNew: Boolean, backfill: Boolean) = NotificationChanged(
        item, isNew, backfill,
        stored = true,
        present = isNew && !backfill && notifSettings.showFromOthers && item.source !in notifSettings.silentDevices && item.state == NotificationState.ACTIVE,
    )

    /** A notification arrives from another device (as the core would report it). */
    fun receive(
        source: String,
        key: String,
        appId: String,
        appName: String,
        title: String,
        text: String,
        actions: List<NotificationAction> = emptyList(),
        time: Long = clock(),
        backfill: Boolean = false,
        active: Boolean = true,
    ): NotificationItem {
        val item = synchronized(lock) {
            val list = stored.getOrPut(source) { mutableListOf() }
            val existing = list.indexOfFirst { it.key == key }
            val item = NotificationItem(
                source, key, nextSeq(source), appId, appName, title, text, time.toULong(), null, actions,
                if (active) NotificationState.ACTIVE else NotificationState.DISMISSED,
                if (active) null else (time + 4 * 60_000).toULong(),
            )
            if (existing >= 0) list[existing] = item else list += item
            item
        }
        emit(HubEvent.NotificationChanged(changed(item, isNew = true, backfill = backfill)))
        return item
    }

    /** The source dismissed it (the user cleared it on the phone, or replied there). */
    fun dismissOnSource(source: String, key: String) {
        val item = synchronized(lock) { markDismissed(source, key) } ?: return
        emit(HubEvent.NotificationChanged(changed(item, isNew = false, backfill = false)))
    }

    private fun markDismissed(source: String, key: String): NotificationItem? {
        val list = stored[source] ?: return null
        val i = list.indexOfFirst { it.key == key }
        if (i < 0 || list[i].state == NotificationState.DISMISSED) return null
        val item = list[i].copy(seq = nextSeq(source), state = NotificationState.DISMISSED, dismissedAt = now())
        list[i] = item
        return item
    }

    override fun notificationAction(source: String, key: String, actionId: String, text: String?) {
        calls += "notificationAction($key,$actionId,${text != null})"
        reachable(source, "the action")
        val action = synchronized(lock) { stored[source]?.firstOrNull { it.key == key }?.actions?.firstOrNull { it.id == actionId } }
            ?: throw CoreException.NotFound("That notification is no longer showing on the device.")
        // Replying or marking as read clears a chat notification on its source.
        if (action.input || action.label.contains("read", ignoreCase = true)) dismissOnSource(source, key)
    }

    override fun notificationDismiss(source: String, key: String) {
        calls += "notificationDismiss($key)"
        // Offline: the core remembers the dismissal and delivers it on reconnect.
        dismissOnSource(source, key)
    }

    override fun listNotificationHistoryApps(source: String): List<HistoryApp> = synchronized(lock) {
        stored[source].orEmpty().groupBy { it.appId }
            .map { (id, list) -> HistoryApp(id, list.first().appName, list.size.toUInt()) }
            .sortedBy { it.appName.lowercase() }
    }

    override fun getNotificationIcon(hash: String): String? = null

    override fun clearNotificationHistory(source: String?) {
        calls += "clearNotificationHistory($source)"
        val sources = synchronized(lock) {
            val keys = if (source == null) stored.keys.toList() else listOf(source)
            for (s in keys) stored[s]?.removeAll { it.state == NotificationState.DISMISSED }
            keys
        }
        for (s in sources) emit(HubEvent.NotificationHistoryChanged(SourceRef(s)))
    }

    override fun getNotificationSettings() = notifSettings
    override fun updateNotificationSettings(patch: NotificationSettingsPatch): NotificationSettings {
        calls += "updateNotificationSettings"
        notifSettings = NotificationSettings(
            patch.showFromOthers ?: notifSettings.showFromOthers,
            patch.historyDays ?: notifSettings.historyDays,
            patch.silentDevices ?: notifSettings.silentDevices,
        )
        return notifSettings
    }

    // ---- Files and links ----

    override fun sendFiles(deviceId: String, paths: List<String>): Transfer =
        start(deviceId, paths.map { TransferItem(it.substringAfterLast('/'), 1_000_000uL, null) })

    override fun sendContent(deviceId: String, items: List<ContentItem>): Transfer {
        calls += "sendContent($deviceId,${items.size})"
        return start(deviceId, items.map { TransferItem(it.name, it.size, it.mime) })
    }

    private fun start(deviceId: String, items: List<TransferItem>): Transfer {
        reachable(deviceId, "the files")
        val t = Transfer(
            "t${nextTransfer++}", deviceId, TransferDirection.OUTGOING, items,
            items.fold(0uL) { a, i -> a + i.size }, 0uL, TransferState.TRANSFERRING, null, emptyList(), now(), TransferOrigin.SEND,
        )
        synchronized(lock) { transfers[t.id] = t }
        emit(HubEvent.TransferChanged(t))
        scope?.launch {
            for (step in 1..8) {
                delay(450)
                val cur = synchronized(lock) { transfers[t.id] } ?: return@launch
                if (cur.state != TransferState.TRANSFERRING) return@launch
                if (step == 8) finish(t.id) else progress(t.id, cur.bytesTotal * step.toULong() / 8uL)
            }
        }
        return t
    }

    fun progress(id: String, bytesDone: ULong) = update(id) { it.copy(bytesDone = bytesDone) }

    fun finish(id: String, savedPaths: List<String> = emptyList()) =
        update(id) { it.copy(bytesDone = it.bytesTotal, state = TransferState.DONE, savedPaths = savedPaths) }

    /** Another device offers files (shown as offered when auto-accept is off). */
    fun incoming(from: String, items: List<TransferItem>): Transfer {
        val t = Transfer(
            "t${nextTransfer++}", from, TransferDirection.INCOMING, items, items.fold(0uL) { a, i -> a + i.size }, 0uL,
            if (fileConfig.autoAccept) TransferState.TRANSFERRING else TransferState.OFFERED, null, emptyList(), now(), TransferOrigin.SEND,
        )
        synchronized(lock) { transfers[t.id] = t }
        emit(HubEvent.TransferChanged(t))
        return t
    }

    private fun update(id: String, change: (Transfer) -> Transfer): Transfer? {
        val t = synchronized(lock) {
            val cur = transfers[id] ?: return null
            change(cur).also { transfers[id] = it }
        }
        emit(HubEvent.TransferChanged(t))
        return t
    }

    override fun acceptTransfer(id: String) {
        calls += "acceptTransfer($id)"
        update(id) { it.copy(state = TransferState.TRANSFERRING) }
    }

    override fun declineTransfer(id: String) {
        calls += "declineTransfer($id)"
        update(id) { it.copy(state = TransferState.DECLINED) }
    }

    override fun cancelTransfer(id: String) {
        calls += "cancelTransfer($id)"
        update(id) { if (it.state.isFinal) it else it.copy(state = TransferState.CANCELLED) }
    }

    override fun listTransfers(): List<Transfer> = synchronized(lock) { transfers.values.toList() }

    override fun clearFinishedTransfers(): UInt {
        calls += "clearFinishedTransfers"
        val done = synchronized(lock) {
            val ids = transfers.values.filter { it.state.isFinal }.map { it.id }
            ids.forEach { transfers.remove(it) }
            ids
        }
        // Like the core: one event with the removed ids, none when nothing was removed.
        if (done.isNotEmpty()) emit(HubEvent.TransfersCleared(TransfersCleared(done)))
        return done.size.toUInt()
    }

    override fun getFileSettings() = fileConfig
    override fun updateFileSettings(patch: FileSettingsPatch): FileSettings {
        calls += "updateFileSettings"
        fileConfig = FileSettings(patch.receiveDir ?: fileConfig.receiveDir, patch.autoAccept ?: fileConfig.autoAccept, patch.openLinks ?: fileConfig.openLinks)
        return fileConfig
    }

    override fun sendLink(deviceId: String, text: String) {
        calls += "sendLink($deviceId)"
        reachable(deviceId, "the link")
    }

    // ---- Ring ----

    override fun ring(deviceId: String) {
        calls += "ring($deviceId)"
        reachable(deviceId, "the ring")
        emit(HubEvent.RingStateChanged(RingState(deviceId, true)))
    }

    override fun stopRing(deviceId: String) {
        calls += "stopRing($deviceId)"
        emit(HubEvent.RingStateChanged(RingState(deviceId, false)))
    }

    override fun ringEnded(deviceId: String?) {
        calls += "ringEnded($deviceId)"
    }

    // ---- Demo data ----

    /** A paired device, as the demo needs it. */
    data class DemoDevice(val id: String, val name: String, val android: Boolean)

    /**
     * Fills the fake with a believable few days: notifications from each Android device (chats,
     * texts, mail, a calendar reminder), a few transfers, the last clipboard, and this device's
     * own notifying apps.
     */
    fun seed(devices: List<DemoDevice>) {
        val now = clock()
        val min = 60_000L
        val hour = 60 * min
        val day = 24 * hour
        val reply = NotificationAction("0", "Reply", input = true)
        val read = NotificationAction("1", "Mark as read", input = false)
        for (d in devices.filter { it.android }) {
            data class N(val ago: Long, val app: String, val name: String, val title: String, val text: String, val active: Boolean, val chat: Boolean = false)
            val list = listOf(
                N(6 * day + 3 * hour, "com.google.android.gm", "Gmail", "Your boarding pass", "Flight SV 1021 to Jeddah, seat 14C. Boarding closes 20 minutes before departure.", false),
                N(5 * day + 7 * hour, "com.android.mms", "Messages", "+1 555 0123", "Your parcel is out for delivery and will arrive between 2 and 5 pm.", false),
                N(4 * day + 2 * hour, "com.whatsapp", "WhatsApp", "Family", "Mum: Dinner at ours on Friday, everyone welcome", false, chat = true),
                N(3 * day + 5 * hour, "com.google.android.calendar", "Calendar", "Dentist", "Tomorrow at 10:30 · Al Olaya clinic", false),
                N(2 * day + 9 * hour, "org.telegram.messenger", "Telegram", "Khalid", "Sent the photos from the weekend, have a look when you can", false, chat = true),
                N(1 * day + 4 * hour, "com.android.mms", "Messages", "STC", "Your monthly bill of 230 SAR is ready. Pay before 20 Nov to avoid a late fee.", false),
                N(1 * day + 1 * hour, "com.whatsapp", "WhatsApp", "Sara", "The keys are with the neighbour, flat 4", false, chat = true),
                N(5 * hour, "com.google.android.gm", "Gmail", "Ahmed Al-Harbi", "Re: Project timeline. Thanks, the dates work for us. I'll send the contract on Sunday.", false),
                N(2 * hour + 10 * min, "com.google.android.calendar", "Calendar", "Team standup", "In 15 minutes · Meeting room 2", false),
                N(52 * min, "com.android.mms", "Messages", "Bank", "A purchase of 84.50 SAR was made on your card ending 2291 at Jarir Bookstore.", true),
                N(18 * min, "org.telegram.messenger", "Telegram", "Khalid", "Are you coming to the match tonight?", true, chat = true),
                N(4 * min, "com.whatsapp", "WhatsApp", "Sara", "Are we still on for 7? I can pick you up on the way", true, chat = true),
            )
            for ((i, n) in list.withIndex()) {
                val actions = if (n.chat) listOf(reply, read) else emptyList()
                receiveQuietly(d.id, "${n.app}|$i", n.app, n.name, n.title, n.text, actions, now - n.ago, n.active)
            }
        }
        val pc = devices.firstOrNull { !it.android } ?: devices.firstOrNull()
        val other = devices.firstOrNull { it.android } ?: pc
        if (pc != null) {
            putTransfer(Transfer("demo-1", pc.id, TransferDirection.INCOMING, listOf(TransferItem("Invoice-November.pdf", 245_760uL, "application/pdf")), 245_760uL, 245_760uL, TransferState.DONE, null, emptyList(), (now - 2 * hour).toULong(), TransferOrigin.SEND))
            putTransfer(Transfer("demo-2", pc.id, TransferDirection.OUTGOING, listOf(TransferItem("Holiday.mp4", 182_000_000uL, "video/mp4")), 182_000_000uL, 61_000_000uL, TransferState.FAILED, "${pc.name} went offline during the transfer.", emptyList(), (now - 26 * hour).toULong(), TransferOrigin.SEND))
            lastClip = ClipboardContent(ClipboardKind.TEXT, "text/plain", "Meeting notes: bring the signed form and two copies of the ID", null, 61uL, pc.id, (now - 12 * min).toULong())
        }
        if (other != null) {
            putTransfer(Transfer("demo-3", other.id, TransferDirection.OUTGOING, listOf(TransferItem("IMG_2041.jpg", 3_250_000uL, "image/jpeg"), TransferItem("IMG_2042.jpg", 2_980_000uL, "image/jpeg")), 6_230_000uL, 6_230_000uL, TransferState.DONE, null, emptyList(), (now - 30 * hour).toULong(), TransferOrigin.SEND))
        }
        synchronized(lock) {
            for ((id, name, mode, ago) in listOf(
                Quad("com.whatsapp", "WhatsApp", NotificationAppMode.SYNC, 3 * min),
                Quad("com.android.mms", "Messages", NotificationAppMode.SYNC, 40 * min),
                Quad("com.google.android.gm", "Gmail", NotificationAppMode.SYNC, 2 * hour),
                Quad("com.instagram.android", "Instagram", NotificationAppMode.NO_HISTORY, 3 * hour),
                Quad("com.google.android.calendar", "Calendar", NotificationAppMode.SYNC, 5 * hour),
                Quad("com.example.bank", "Bank", NotificationAppMode.OFF, 26 * hour),
                Quad("com.google.android.youtube", "YouTube", NotificationAppMode.OFF, 3 * day),
            )) apps[id] = NotificationApp(id, name, mode, (now - ago).toULong())
        }
    }

    private data class Quad(val a: String, val b: String, val c: NotificationAppMode, val d: Long)

    private fun receiveQuietly(source: String, key: String, appId: String, appName: String, title: String, text: String, actions: List<NotificationAction>, time: Long, active: Boolean) {
        synchronized(lock) {
            stored.getOrPut(source) { mutableListOf() } += NotificationItem(
                source, key, nextSeq(source), appId, appName, title, text, time.toULong(), null, actions,
                if (active) NotificationState.ACTIVE else NotificationState.DISMISSED,
                if (active) null else (time + 4 * 60_000).toULong(),
            )
        }
    }

    private fun putTransfer(t: Transfer) = synchronized(lock) { transfers[t.id] = t }
}
