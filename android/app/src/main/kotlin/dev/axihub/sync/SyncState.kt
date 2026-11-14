package dev.axihub.sync

import dev.axihub.core.ClipboardContent
import dev.axihub.core.ClipboardSettings
import dev.axihub.core.FileSettings
import dev.axihub.core.HubEvent
import dev.axihub.core.NotificationAction
import dev.axihub.core.NotificationApp
import dev.axihub.core.NotificationItem
import dev.axihub.core.NotificationSettings
import dev.axihub.core.NotificationState
import dev.axihub.core.Transfer

/** The shell worker that reads the clipboard in the background (see [WorkerClient]). */
sealed interface WorkerStatus {
    /** Not looking: the hub is not running. */
    data object Off : WorkerStatus

    /** Looking for it; none is running (the usual state until a computer starts one). */
    data object Absent : WorkerStatus

    /** Connected: copies on this device are read as they happen. */
    data class Connected(
        val since: Long,
        val pid: Int,
        /** "listener" (the system tells it about each change) or "poll". */
        val mode: String,
        /** Started from an older or newer build of this app; restarting it is advised. */
        val otherVersion: Boolean,
    ) : WorkerStatus

    /** Something answers on the port but did not accept this app. */
    data class Rejected(val reason: String) : WorkerStatus
}

/** Whether this device can hand its notifications to the hub. */
data class ListenerStatus(
    /** The user switched on notification access for AxiHub. */
    val granted: Boolean = false,
    /** The system has bound the listener service (it can be granted and not yet connected). */
    val connected: Boolean = false,
)

/** Another device asked this one to ring. */
data class RingIn(val from: String, val since: Long)

/**
 * Everything phase 2 shows, in one immutable value owned by [SyncController]. The history of a
 * device is not held here (it can be long); views page through it with
 * [SyncController.loadNotifications] and reload when [historyVersion] of that device changes.
 */
data class SyncState(
    /** The hub implements phase 2. */
    val available: Boolean = false,
    /** Debug builds: phase 2 runs against [FakeSyncGateway] (marked on every page). */
    val demo: Boolean = false,
    val clipboardSettings: ClipboardSettings? = null,
    val notificationSettings: NotificationSettings? = null,
    val fileSettings: FileSettings? = null,
    /** The most recent clipboard content synced in either direction. */
    val lastClipboard: ClipboardContent? = null,
    /** Active notifications per source device, newest first. */
    val active: Map<String, List<NotificationItem>> = emptyMap(),
    /** Bumped for a device whenever its stored notifications change. */
    val historyVersion: Map<String, Int> = emptyMap(),
    /** Transfers by id, oldest first. */
    val transfers: Map<String, Transfer> = emptyMap(),
    /** Devices this one asked to ring, with when. */
    val ringingOut: Map<String, Long> = emptyMap(),
    val ringIn: RingIn? = null,
    /** Apps that posted notifications on this device, with their mode. */
    val apps: List<NotificationApp> = emptyList(),
    val worker: WorkerStatus = WorkerStatus.Off,
    val listener: ListenerStatus = ListenerStatus(),
    /** Keys of actions in progress (see [SyncBusy]). */
    val busy: Set<String> = emptySet(),
) {
    fun isBusy(key: String) = key in busy

    fun activeFor(source: String): List<NotificationItem> = active[source].orEmpty()

    fun transfersWith(peer: String): List<Transfer> = transfers.values.filter { it.peer == peer }

    val automaticClipboard: Boolean get() = worker is WorkerStatus.Connected
}

object SyncBusy {
    const val CLIPBOARD_SETTINGS = "clip-settings"
    const val NOTIFICATION_SETTINGS = "notif-settings"
    const val FILE_SETTINGS = "file-settings"
    const val CLEAR_HISTORY = "clear-history"
    const val CLEAR_TRANSFERS = "clear-transfers"
    fun sendClipboard(deviceId: String?) = "send-clip:${deviceId ?: "all"}"
    fun ring(deviceId: String) = "ring:$deviceId"
    fun action(source: String, key: String) = "action:$source:$key"
    fun dismiss(source: String, key: String) = "dismiss:$source:$key"
    fun transfer(id: String) = "transfer:$id"
    fun sendFiles(deviceId: String) = "send-files:$deviceId"
    fun link(deviceId: String) = "link:$deviceId"
    fun appMode(appId: String) = "app-mode:$appId"
}

/** Pure state transitions, tested directly. */
object SyncReducer {
    /** Finished transfers kept for the lists. */
    const val MAX_FINISHED_TRANSFERS = 50

    fun apply(state: SyncState, events: List<HubEvent>, now: Long): SyncState {
        var s = state
        for (e in events) {
            s = when (e) {
                is HubEvent.ClipboardReceived -> s.copy(lastClipboard = e.v1.content)
                is HubEvent.NotificationChanged -> notificationChanged(s, e.v1.item)
                is HubEvent.NotificationHistoryChanged -> bump(s, e.v1.source)
                is HubEvent.TransferChanged -> upsertTransfer(s, e.v1)
                is HubEvent.TransfersCleared -> dropTransfers(s, e.v1.ids)
                is HubEvent.RingRequested -> s.copy(ringIn = RingIn(e.v1.from, now))
                is HubEvent.RingStopped -> if (s.ringIn?.from == e.v1.from) s.copy(ringIn = null) else s
                is HubEvent.RingStateChanged ->
                    if (e.v1.ringing) s.copy(ringingOut = s.ringingOut + (e.v1.deviceId to now)) else s.copy(ringingOut = s.ringingOut - e.v1.deviceId)
                // Link, action and dismiss requests are effects, not state; the other events are phase 1's.
                else -> s
            }
        }
        return s
    }

    fun bump(state: SyncState, source: String): SyncState =
        state.copy(historyVersion = state.historyVersion + (source to ((state.historyVersion[source] ?: 0) + 1)))

    /** A notification arrived, changed or was dismissed: the active list follows, history views reload. */
    fun notificationChanged(state: SyncState, item: NotificationItem): SyncState {
        val list = state.active[item.source].orEmpty()
        val existing = list.firstOrNull { it.key == item.key }
        // An older change arriving late must not undo a newer one.
        if (existing != null && existing.seq > item.seq) return bump(state, item.source)
        val without = list.filter { it.key != item.key }
        val next = if (item.state == NotificationState.ACTIVE) (without + item).sortedWith(History.newestFirst) else without
        return bump(state.copy(active = state.active + (item.source to next)), item.source)
    }

    fun setActive(state: SyncState, source: String, items: List<NotificationItem>): SyncState =
        state.copy(active = state.active + (source to items.filter { it.state == NotificationState.ACTIVE }.sortedWith(History.newestFirst)))

    fun upsertTransfer(state: SyncState, t: Transfer): SyncState {
        val map = LinkedHashMap(state.transfers)
        map[t.id] = t
        // Oldest arrivals go first; the one that just changed always stays.
        val finished = map.values.filter { it.state.isFinal }
        if (finished.size > MAX_FINISHED_TRANSFERS) {
            finished.filter { it.id != t.id }.take(finished.size - MAX_FINISHED_TRANSFERS).forEach { map.remove(it.id) }
        }
        return state.copy(transfers = map)
    }

    /** The core removed these transfers from its list (`transfers_cleared`): drop them here too. */
    fun dropTransfers(state: SyncState, ids: List<String>): SyncState =
        if (ids.none { it in state.transfers }) state else state.copy(transfers = state.transfers - ids.toSet())

    /** Forgets the finished transfers (the core did the same for its list). */
    fun clearFinished(state: SyncState): SyncState = state.copy(transfers = state.transfers.filterValues { !it.state.isFinal })

    /** Forgets what belonged to devices that are no longer paired. */
    fun keepDevices(state: SyncState, paired: Set<String>): SyncState = state.copy(
        active = state.active.filterKeys { it in paired },
        ringingOut = state.ringingOut.filterKeys { it in paired },
    )
}

/** View logic for a device's notification history: paging, live changes, filters, days. */
object History {
    /** Newest first, as the core lists them: by seq, then by time. */
    val newestFirst: Comparator<NotificationItem> =
        compareByDescending<NotificationItem> { it.seq }.thenByDescending { it.time }

    data class Filter(val query: String = "", val appId: String? = null) {
        val isEmpty: Boolean get() = query.isBlank() && appId == null
    }

    fun matches(item: NotificationItem, f: Filter): Boolean {
        if (f.appId != null && item.appId != f.appId) return false
        val q = f.query.trim()
        if (q.isEmpty()) return true
        return listOf(item.title, item.text, item.appName).any { it.contains(q, ignoreCase = true) }
    }

    /** Adds a page of older items, one per key (the higher seq wins), newest first. */
    fun merge(list: List<NotificationItem>, more: List<NotificationItem>): List<NotificationItem> {
        val byKey = LinkedHashMap<String, NotificationItem>()
        for (item in list + more) {
            val have = byKey[item.key]
            if (have == null || item.seq > have.seq) byKey[item.key] = item
        }
        return byKey.values.sortedWith(newestFirst)
    }

    /** The seq to page from: the oldest one held. */
    fun oldestSeq(list: List<NotificationItem>): ULong? = list.minOfOrNull { it.seq }

    data class AppEntry(val appId: String, val appName: String, val count: Int)

    /** The apps present in a list, most items first, for the app filter. */
    fun appsIn(items: List<NotificationItem>): List<AppEntry> =
        items.groupBy { it.appId }
            .map { (id, list) -> AppEntry(id, list.first().appName, list.size) }
            .sortedWith(compareByDescending<AppEntry> { it.count }.thenBy { it.appName.lowercase() })

    data class DayGroup(val key: String, val label: String, val items: List<NotificationItem>)

    /** Groups by local calendar day, days in the order met, each day newest first by posting time. */
    fun groupByDay(items: List<NotificationItem>, now: Long, zone: java.util.TimeZone = java.util.TimeZone.getDefault()): List<DayGroup> {
        val groups = LinkedHashMap<String, MutableList<NotificationItem>>()
        for (item in items) groups.getOrPut(dayKey(item.time.toLong(), zone)) { mutableListOf() }.add(item)
        return groups.map { (key, list) ->
            DayGroup(key, dayLabel(list.first().time.toLong(), now, zone), list.sortedByDescending { it.time })
        }
    }

    fun dayKey(time: Long, zone: java.util.TimeZone): String {
        val c = java.util.Calendar.getInstance(zone).apply { timeInMillis = time }
        return String.format(java.util.Locale.ROOT, "%04d-%02d-%02d", c.get(java.util.Calendar.YEAR), c.get(java.util.Calendar.MONTH) + 1, c.get(java.util.Calendar.DAY_OF_MONTH))
    }

    private val WEEKDAYS = listOf("Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday")
    private val MONTHS = listOf("Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec")

    /** "Today", "Yesterday", a weekday within the last week, then "12 Nov" (with the year when not this one). */
    fun dayLabel(time: Long, now: Long, zone: java.util.TimeZone = java.util.TimeZone.getDefault()): String {
        val days = ((startOfDay(now, zone) - startOfDay(time, zone)) / 86_400_000.0).let { Math.round(it) }
        val c = java.util.Calendar.getInstance(zone).apply { timeInMillis = time }
        return when {
            days <= 0 -> "Today"
            days == 1L -> "Yesterday"
            days < 7 -> WEEKDAYS[c.get(java.util.Calendar.DAY_OF_WEEK) - 1]
            else -> {
                val year = java.util.Calendar.getInstance(zone).apply { timeInMillis = now }.get(java.util.Calendar.YEAR)
                val base = "${c.get(java.util.Calendar.DAY_OF_MONTH)} ${MONTHS[c.get(java.util.Calendar.MONTH)]}"
                if (c.get(java.util.Calendar.YEAR) == year) base else "$base ${c.get(java.util.Calendar.YEAR)}"
            }
        }
    }

    private fun startOfDay(time: Long, zone: java.util.TimeZone): Long =
        java.util.Calendar.getInstance(zone).apply {
            timeInMillis = time
            set(java.util.Calendar.HOUR_OF_DAY, 0); set(java.util.Calendar.MINUTE, 0)
            set(java.util.Calendar.SECOND, 0); set(java.util.Calendar.MILLISECOND, 0)
        }.timeInMillis

    /** The reply action, if the notification offers one. */
    fun replyAction(item: NotificationItem): NotificationAction? = item.actions.firstOrNull { it.input }

    /** The actions shown as buttons (a reply is shown as a field instead). */
    fun plainActions(item: NotificationItem): List<NotificationAction> = item.actions.filter { !it.input }

    /** One or two letters standing in for an app icon that has not arrived. */
    fun monogram(name: String): String {
        val words = name.trim().split(Regex("\\s+")).filter { it.isNotEmpty() }
        return when {
            words.isEmpty() -> "?"
            words.size == 1 -> words[0].take(1).uppercase()
            else -> (words[0].take(1) + words[1].take(1)).uppercase()
        }
    }
}
