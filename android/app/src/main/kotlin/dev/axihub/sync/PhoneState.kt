package dev.axihub.sync

import dev.axihub.core.ActivityEntry
import dev.axihub.core.CallDirection
import dev.axihub.core.CallInfo
import dev.axihub.core.CallKind
import dev.axihub.core.CallRecord
import dev.axihub.core.CallState
import dev.axihub.core.ClipboardRecord
import dev.axihub.core.HubEvent
import dev.axihub.core.MediaPlayback
import dev.axihub.core.MediaSession
import dev.axihub.core.MediaState
import dev.axihub.core.NetworkHealth
import dev.axihub.core.NotificationItem
import dev.axihub.core.PhoneApps
import dev.axihub.core.ScreenRole
import dev.axihub.core.ScreenSession
import dev.axihub.core.SimInfo
import dev.axihub.core.SmsDirection
import dev.axihub.core.SmsMessage
import dev.axihub.core.SmsSendRequest
import dev.axihub.core.SmsSendState
import dev.axihub.core.SmsSettings
import dev.axihub.core.SmsThread
import java.util.Calendar
import java.util.Locale

/** A ringing call that asked to be shown (`calls_changed` with `ring`), until it stops ringing. */
data class Ringing(val source: String, val callId: String, val since: Long)

/**
 * Everything phase 3 shows of other devices, in one immutable value owned by [PhoneController].
 * Long lists (a conversation, the whole call log, a folder) are not held here: views page through
 * them with the controller's loaders and reload when the source's version changes. What is held
 * is the head of each list, for counts, the overview cards, home and the faces.
 */
data class PhoneState(
    /** The hub implements phase 3. */
    val available: Boolean = false,
    /** The newest conversations of each phone (the first page), for counts and cards. */
    val threads: Map<String, List<SmsThread>> = emptyMap(),
    /** Bumped for a phone whenever its messages change: open views reload. */
    val smsVersion: Map<String, Int> = emptyMap(),
    /** When a bulk change (an import, a backfill) last arrived from each phone. */
    val bulkAt: Map<String, Long> = emptyMap(),
    /** Send requests made here, by request id. */
    val sends: Map<String, SmsSendRequest> = emptyMap(),
    val sims: Map<String, List<SimInfo>> = emptyMap(),
    /** Calls in progress per phone. */
    val calls: Map<String, List<CallInfo>> = emptyMap(),
    /** The call ringing for attention, if any. */
    val ringing: Ringing? = null,
    /** Calls silenced from here ("source|call"). */
    val silenced: Set<String> = emptySet(),
    /** The newest calls of each phone's log (the first page). */
    val callLog: Map<String, List<CallRecord>> = emptyMap(),
    val callsVersion: Map<String, Int> = emptyMap(),
    /** When the user last looked at a phone's Calls paper: older missed calls are not counted. */
    val callsSeenAt: Map<String, Long> = emptyMap(),
    /** What is playing on each device that reports it. */
    val media: Map<String, MediaState> = emptyMap(),
    /** Media pictures fetched so far: hash to a local file. */
    val art: Map<String, String> = emptyMap(),
    /** The core's record of what happened, newest first (the first page). */
    val activity: List<ActivityEntry> = emptyList(),
    val health: NetworkHealth? = null,
    /** The last thing copied with each device, either way, this run. */
    val lastClip: Map<String, ClipboardRecord> = emptyMap(),
    /** Screen sessions where this device looks at another, by the other device's id. */
    val viewing: Map<String, ScreenSession> = emptyMap(),
    val smsSettings: SmsSettings? = null,
    /** Keys of actions in progress (see [PhoneBusy]). */
    val busy: Set<String> = emptySet(),
    /** Each phone's messaging and dialler apps, while its texts and calls are shared (get_phone_apps). */
    val apps: Map<String, PhoneApps> = emptyMap(),
) {
    fun isBusy(key: String) = key in busy

    /**
     * A phone's current notifications without the ones Messages and Calls already show: the
     * messaging app's while texts are shared, the dialler's while calls are. History keeps them all.
     */
    fun shownNotifications(source: String, items: List<NotificationItem>): List<NotificationItem> = Covered.visible(items, apps[source])

    fun threadsOf(source: String): List<SmsThread> = threads[source].orEmpty()

    /** Conversations with unread messages, newest first. */
    fun unreadThreads(source: String): List<SmsThread> = threadsOf(source).filter { it.unread > 0u }

    /** Unread messages on a phone (from its newest conversations). */
    fun unreadCount(source: String): Int = threadsOf(source).sumOf { it.unread.toInt() }

    /** Missed calls the user has not looked at yet. */
    fun missedUnseen(source: String): List<CallRecord> {
        val seen = callsSeenAt[source] ?: 0L
        return callLog[source].orEmpty().filter { it.kind == CallKind.MISSED && it.time.toLong() > seen }
    }

    fun callsOf(source: String): List<CallInfo> = calls[source].orEmpty()

    /** The phone is copying a lot of messages (an import or a backfill), as far as this device can tell. */
    fun importing(source: String, now: Long): Boolean = bulkAt[source]?.let { now - it < IMPORT_WINDOW_MS } == true

    fun sessionsOf(source: String): List<MediaSession> = media[source]?.sessions.orEmpty()

    companion object {
        /** A bulk change this recent means the phone may still be copying older messages. */
        const val IMPORT_WINDOW_MS = 30_000L
    }
}

object PhoneBusy {
    const val SMS_SETTINGS = "sms-settings"
    const val CLEAR_ACTIVITY = "clear-activity"
    fun call(source: String) = "call:$source"
    fun dial(source: String) = "dial:$source"
    fun media(source: String) = "media:$source"
    fun fetch(source: String) = "fetch:$source"
    fun upload(source: String) = "upload:$source"
    fun screen(source: String) = "screen:$source"
}

/** Pure state transitions, tested directly. */
object PhoneReducer {
    const val MAX_ACTIVITY = 200

    fun apply(state: PhoneState, events: List<HubEvent>, now: Long): PhoneState {
        var s = state
        for (e in events) {
            s = when (e) {
                is HubEvent.SmsChanged -> bump(s, e.v1.item.source)
                is HubEvent.SmsRemoved -> bump(s, e.v1.source)
                is HubEvent.SmsHistoryChanged -> bump(s, e.v1.source).let { it.copy(bulkAt = it.bulkAt + (e.v1.source to now)) }
                is HubEvent.SmsSendChanged -> s.copy(sends = s.sends + (e.v1.requestId to e.v1))
                is HubEvent.CallsChanged -> callsChanged(s, e.v1.source, e.v1.calls, e.v1.ring, now)
                is HubEvent.CallHistoryChanged -> s.copy(callsVersion = s.callsVersion + (e.v1.source to ((s.callsVersion[e.v1.source] ?: 0) + 1)))
                is HubEvent.MediaChanged -> if (e.v1.sessions.isEmpty() && e.v1.volume == null) s.copy(media = s.media - e.v1.source) else s.copy(media = s.media + (e.v1.source to e.v1))
                is HubEvent.ActivityAdded -> s.copy(activity = (listOf(e.v1) + s.activity.filter { it.id != e.v1.id }).take(MAX_ACTIVITY))
                is HubEvent.NetworkHealthChanged -> s.copy(health = e.v1)
                is HubEvent.ClipboardExchanged -> s.copy(lastClip = s.lastClip + (e.v1.device to e.v1))
                is HubEvent.ScreenChanged -> if (e.v1.role == ScreenRole.VIEWER) s.copy(viewing = s.viewing + (e.v1.peer to e.v1)) else s
                else -> s
            }
        }
        return s
    }

    fun bump(s: PhoneState, source: String): PhoneState = s.copy(smsVersion = s.smsVersion + (source to ((s.smsVersion[source] ?: 0) + 1)))

    /**
     * A phone's calls changed. `ring` marks a new incoming call that should be shown; it stays
     * the ringing one until it stops ringing (answered, declined, ended) or the list empties.
     */
    fun callsChanged(s: PhoneState, source: String, calls: List<CallInfo>, ring: Boolean, now: Long): PhoneState {
        var ringing = s.ringing
        if (ring) {
            calls.firstOrNull { it.state == CallState.RINGING && it.direction == CallDirection.INCOMING }?.let { ringing = Ringing(source, it.id, now) }
        }
        if (ringing?.source == source && calls.none { it.id == ringing!!.callId && it.state == CallState.RINGING }) ringing = null
        val live = calls.map { "$source|${it.id}" }.toSet()
        val silenced = s.silenced.filter { !it.startsWith("$source|") || it in live }.toSet()
        return s.copy(calls = if (calls.isEmpty()) s.calls - source else s.calls + (source to calls), ringing = ringing, silenced = silenced)
    }

    /** Forgets what belonged to devices that are no longer paired. */
    fun keepDevices(s: PhoneState, paired: Set<String>): PhoneState = s.copy(
        threads = s.threads.filterKeys { it in paired },
        calls = s.calls.filterKeys { it in paired },
        callLog = s.callLog.filterKeys { it in paired },
        media = s.media.filterKeys { it in paired },
        lastClip = s.lastClip.filterKeys { it in paired },
        viewing = s.viewing.filterKeys { it in paired },
        ringing = s.ringing?.takeIf { it.source in paired },
        apps = s.apps.filterKeys { it in paired },
    )
}

/**
 * Which of a phone's notifications its Messages and Calls papers already cover (pure, tested).
 * The core names the apps only while texts (messaging) or calls (dialler) are shared for that
 * phone, so a null id hides nothing.
 */
object Covered {
    fun hidden(apps: PhoneApps?): Set<String> = setOfNotNull(apps?.messagingAppId, apps?.dialerAppId)

    fun visible(items: List<NotificationItem>, apps: PhoneApps?): List<NotificationItem> {
        val hidden = hidden(apps)
        return if (hidden.isEmpty()) items else items.filter { it.appId !in hidden }
    }
}

/** Words and grouping for messages (pure, tested). */
object Texts {
    /** "Maya Okafor", or the number or sender as the phone stores it. */
    fun name(contactName: String?, address: String): String = contactName?.takeIf { it.isNotBlank() } ?: address.ifBlank { "Unknown" }

    fun threadName(t: SmsThread): String = name(t.contactName, t.addresses.firstOrNull() ?: t.last.address)

    /** Two initials for a name ("MO"), one for a single word ("M"), none for a number (a person glyph instead). */
    fun initials(contactName: String?): String? {
        val n = contactName?.trim().orEmpty()
        if (n.isEmpty() || n.none { it.isLetter() }) return null
        val words = n.split(Regex("\\s+")).filter { w -> w.any { it.isLetter() } }
        return when {
            words.isEmpty() -> null
            words.size == 1 -> words[0].first { it.isLetter() }.uppercase()
            else -> (words[0].first { it.isLetter() }.toString() + words[1].first { it.isLetter() }).uppercase()
        }
    }

    /** A number one can call back or text: not a short code or a sender name ("72000", "Bank"). */
    fun isDialable(address: String?): Boolean {
        val a = address?.trim() ?: return false
        if (a.any { it.isLetter() }) return false
        return a.count { it.isDigit() } >= 7
    }

    /** Digits only, to compare numbers written differently. */
    fun digits(address: String): String = address.filter { it.isDigit() }

    /** The list row's preview: "You: " before your own. */
    fun preview(m: SmsMessage): String {
        val body = m.body.lineSequence().joinToString(" ").trim().ifEmpty { if (m.attachments > 0u) "Attachment" else "" }
        return if (m.direction == SmsDirection.OUTGOING) "You: $body" else body
    }

    /** "21:45" today, "Yesterday", the weekday's first three letters within a week, else "12 Nov". */
    fun listTime(time: Long, now: Long): String {
        val c = Calendar.getInstance().apply { timeInMillis = time }
        val n = Calendar.getInstance().apply { timeInMillis = now }
        val days = dayIndex(n) - dayIndex(c)
        return when {
            days <= 0 -> String.format(Locale.ROOT, "%02d:%02d", c.get(Calendar.HOUR_OF_DAY), c.get(Calendar.MINUTE))
            days == 1L -> "Yesterday"
            days < 7 -> listOf("Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat")[c.get(Calendar.DAY_OF_WEEK) - 1]
            else -> "${c.get(Calendar.DAY_OF_MONTH)} ${listOf("Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec")[c.get(Calendar.MONTH)]}"
        }
    }

    private fun dayIndex(c: Calendar): Long {
        val copy = c.clone() as Calendar
        copy.set(Calendar.HOUR_OF_DAY, 12); copy.set(Calendar.MINUTE, 0); copy.set(Calendar.SECOND, 0); copy.set(Calendar.MILLISECOND, 0)
        return Math.floorDiv(copy.timeInMillis + copy.get(Calendar.ZONE_OFFSET) + copy.get(Calendar.DST_OFFSET), 86_400_000L)
    }

    /** One item of a conversation as drawn: a day heading, or a bubble with its place in a run. */
    sealed interface Line {
        data class Day(val label: String) : Line
        data class Bubble(
            val message: SmsMessage,
            /** The last bubble of a run of the same side: it gets the tail corner and the time. */
            val lastOfRun: Boolean,
            val firstOfRun: Boolean,
        ) : Line
    }

    /**
     * Lays out a conversation, oldest first: a day heading where the day changes, bubbles grouped
     * in runs (same side, less than 5 minutes apart).
     */
    fun lines(oldestFirst: List<SmsMessage>, now: Long, zone: java.util.TimeZone = java.util.TimeZone.getDefault()): List<Line> {
        val out = mutableListOf<Line>()
        var lastDay: String? = null
        oldestFirst.forEachIndexed { i, m ->
            val day = History.dayKey(m.time.toLong(), zone)
            if (day != lastDay) {
                out += Line.Day(History.dayLabel(m.time.toLong(), now, zone))
                lastDay = day
            }
            val prev = oldestFirst.getOrNull(i - 1)
            val next = oldestFirst.getOrNull(i + 1)
            fun sameRun(a: SmsMessage?, b: SmsMessage?) = a != null && b != null && a.direction == b.direction &&
                kotlin.math.abs(a.time.toLong() - b.time.toLong()) < RUN_GAP_MS && History.dayKey(a.time.toLong(), zone) == History.dayKey(b.time.toLong(), zone)
            out += Line.Bubble(m, lastOfRun = !sameRun(m, next), firstOfRun = !sameRun(prev, m))
        }
        return out
    }

    const val RUN_GAP_MS = 5 * 60_000L

    /**
     * Why a text was not sent, in plain words (spec/phase3.md 2.2): the phone's reason rewritten.
     */
    fun failure(error: String?, phone: String): String {
        val e = error.orEmpty().lowercase()
        return when {
            "no service" in e || "radio" in e || "no signal" in e -> "No signal on $phone"
            "did not answer" in e || "didn't answer" in e || "timed out" in e || "no answer" in e || "within" in e -> "$phone didn't answer"
            "not connected" in e || "unreachable" in e || "offline" in e -> "$phone is away"
            "permission" in e || "not allowed" in e -> "$phone isn't allowed to send texts. Check AxiHub's permissions there"
            else -> "$phone couldn't send it"
        }
    }

    /** The line under a bubble that is being sent, or null once it is sent. */
    fun sendLine(state: SmsSendState, phone: String): String? = when (state) {
        SmsSendState.QUEUED -> "Waiting for $phone"
        SmsSendState.SENDING -> "Sending from $phone"
        SmsSendState.SENT, SmsSendState.FAILED -> null
    }

    /** A person one can write to: from the conversations and the call log (there is no contact list). */
    data class Person(val name: String, val address: String, val thread: String?)

    /** People this phone has texted or called, filtered by what was typed (names, numbers). */
    fun people(threads: List<SmsThread>, calls: List<CallRecord>, query: String, limit: Int = 8): List<Person> {
        val all = LinkedHashMap<String, Person>()
        for (t in threads) {
            val address = t.addresses.firstOrNull() ?: t.last.address
            if (!isDialable(address) && t.contactName == null) continue
            all.putIfAbsent(digits(address).ifEmpty { address }, Person(threadName(t), address, t.thread))
        }
        for (c in calls) {
            val number = c.number ?: continue
            all.putIfAbsent(digits(number).ifEmpty { number }, Person(name(c.contactName, number), number, null))
        }
        val q = query.trim()
        if (q.isEmpty()) return all.values.take(limit)
        val qd = digits(q)
        return all.values.filter { p ->
            p.name.contains(q, ignoreCase = true) || (qd.length >= 2 && digits(p.address).contains(qd))
        }.take(limit)
    }

    /** Typed text that reads as a phone number: digits, spaces, +, -, brackets. */
    fun looksLikeNumber(text: String): Boolean {
        val t = text.trim()
        return t.isNotEmpty() && t.all { it.isDigit() || it in " +-()." } && t.count { it.isDigit() } >= 3
    }
}

/** Words for calls (pure, tested). */
object CallWords {
    /** "2:31", "12:48", "1:02:05". */
    fun duration(seconds: Long): String {
        val s = seconds.coerceAtLeast(0)
        val h = s / 3600
        val m = (s % 3600) / 60
        val sec = s % 60
        return if (h > 0) String.format(Locale.ROOT, "%d:%02d:%02d", h, m, sec) else String.format(Locale.ROOT, "%d:%02d", m, sec)
    }

    /** "Missed", "Declined", "Incoming · 2:31", "Outgoing · 12:48". */
    fun kindLine(r: CallRecord): String = when (r.kind) {
        CallKind.MISSED -> "Missed"
        CallKind.DECLINED -> "Declined"
        CallKind.INCOMING -> "Incoming · ${duration(r.durationS.toLong())}"
        CallKind.OUTGOING -> "Outgoing · ${duration(r.durationS.toLong())}"
    }

    fun who(number: String?, contactName: String?): String = contactName?.takeIf { it.isNotBlank() } ?: number ?: "No caller ID"

    /** The line under the name of a call that rings: its number, or why there is none. */
    fun numberLine(number: String?, contactName: String?): String = when {
        number == null -> "No caller ID"
        contactName.isNullOrBlank() -> "Not in your contacts"
        else -> number
    }

    /** The SIM's label for a slot, when the phone has more than one. */
    fun simLabel(sims: List<SimInfo>, slot: UInt?): String? {
        if (slot == null || sims.size < 2) return null
        return sims.firstOrNull { it.slot == slot }?.label?.takeIf { it.isNotBlank() }
    }

    /** "Personal SIM", or "SIM 2" when the phone gives no label. */
    fun simName(sims: List<SimInfo>, slot: UInt?): String? {
        if (slot == null || sims.size < 2) return null
        val label = simLabel(sims, slot)
        return if (label != null) "$label SIM" else "SIM ${slot.toInt() + 1}"
    }

    /** Why a call action failed, in plain words, from the phone's reason. */
    fun refusal(error: String?, phone: String): String {
        val e = error.orEmpty()
        return when {
            e.isBlank() -> "$phone couldn't do that"
            e.startsWith(phone) -> e
            else -> e.replaceFirstChar { it.uppercase() }
        }
    }
}

/** Words for what is playing (pure, tested). */
object MediaWords {
    /** Where a session's position is now: it advances by its rate while playing. */
    fun position(s: MediaSession, now: Long): Long? {
        val p = s.positionMs?.toLong() ?: return null
        val advanced = if (s.state == MediaPlayback.PLAYING) p + ((now - s.positionAt.toLong()).coerceAtLeast(0) * s.rate).toLong() else p
        val d = s.durationMs?.toLong()
        return if (d != null && d > 0) advanced.coerceIn(0, d) else advanced.coerceAtLeast(0)
    }

    /** "1:43". */
    fun clock(ms: Long): String = CallWords.duration(ms / 1000)

    fun subtitle(s: MediaSession): String = listOf(s.artist, s.album).filter { it.isNotBlank() }.joinToString(" · ")

    fun stateWord(s: MediaSession): String = when (s.state) {
        MediaPlayback.PLAYING -> "Playing"
        MediaPlayback.PAUSED -> "Paused"
        MediaPlayback.BUFFERING -> "Loading"
        MediaPlayback.STOPPED -> "Stopped"
    }
}
