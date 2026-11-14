package dev.axihub.sync

import dev.axihub.core.PostedNotification

/**
 * What the notification listener knows about one posted notification, as plain values so the
 * forwarding rules can be tested on the JVM ([NotificationReader] fills it in on Android).
 */
data class NotificationFacts(
    val packageName: String,
    val key: String,
    /** FLAG_ONGOING_EVENT: media players, downloads, navigation, calls in progress. */
    val ongoing: Boolean,
    /** FLAG_FOREGROUND_SERVICE: another app's service notification. */
    val foregroundService: Boolean,
    /** FLAG_GROUP_SUMMARY: the bundle header; its children are forwarded instead. */
    val groupSummary: Boolean,
    /** FLAG_LOCAL_ONLY: the app asked for it not to be bridged to other devices. */
    val localOnly: Boolean,
    val category: String?,
    val title: String,
    val text: String,
    /** Carries this app's marker: AxiHub's own presentation of another device's notification. */
    val axiHubPresentation: Boolean,
)

/**
 * Which local notifications go to the hub (contract: "ongoing notifications, the hub's own and
 * the shell's own presentations of synced notifications are never forwarded; the shell filters
 * these before calling notification_posted"). The per-app modes are applied by the core.
 */
object NotificationRules {
    /** Categories that are status, not news. */
    private val SKIPPED_CATEGORIES = setOf(
        "transport", // media playback controls
        "progress", // downloads, uploads, installs
        "service", // a running background service
        "sys", // system status
        "stopwatch",
        "navigation",
        "call", // a call in progress or ringing: calls are phase 4
    )

    /** Why it is not forwarded, or null when it is. */
    fun skipReason(f: NotificationFacts, ownPackage: String): String? = when {
        f.axiHubPresentation -> "an AxiHub presentation"
        f.packageName == ownPackage -> "AxiHub's own"
        f.ongoing -> "ongoing"
        f.foregroundService -> "a service notification"
        f.groupSummary -> "a group summary"
        f.localOnly -> "marked local only by its app"
        f.category in SKIPPED_CATEGORIES -> "category ${f.category}"
        f.title.isBlank() && f.text.isBlank() -> "no text"
        else -> null
    }

    fun shouldForward(f: NotificationFacts, ownPackage: String) = skipReason(f, ownPackage) == null

    /** Texts are cut here so one notification cannot carry a whole e-mail. */
    const val MAX_TEXT = 4000

    fun clip(text: String): String = if (text.length <= MAX_TEXT) text else text.take(MAX_TEXT - 1) + "…"

    /** The text of a chat notification: the last few messages, oldest first, "Sender: text". */
    fun chatText(messages: List<Pair<String?, String>>, max: Int = 5): String =
        messages.takeLast(max).joinToString("\n") { (sender, body) -> if (sender.isNullOrBlank()) body else "$sender: $body" }
}

/**
 * Remembers what was forwarded, so an app re-posting the same notification (a timestamp tick,
 * a progress bump) is not sent again, and a removal is reported only for what was forwarded.
 * Thread-safe; the listener calls it from its own thread.
 */
class ForwardTracker {
    private val sent = HashMap<String, Int>()

    /** True when [key] should be forwarded now: new, or its content changed. */
    @Synchronized
    fun shouldSend(key: String, fingerprint: Int): Boolean {
        if (sent[key] == fingerprint) return false
        sent[key] = fingerprint
        return true
    }

    /** True when [key] had been forwarded (its removal is news to the hub). */
    @Synchronized
    fun removed(key: String): Boolean = sent.remove(key) != null

    @Synchronized
    fun clear() = sent.clear()

    companion object {
        fun fingerprint(n: PostedNotification): Int =
            listOf(n.appName, n.title, n.text, n.actions.map { "${it.id}/${it.label}/${it.input}" }).hashCode()
    }
}
