package dev.axihub.sync

import dev.axihub.core.NotificationAction
import dev.axihub.core.PostedNotification
import android.app.ActivityOptions
import android.app.Notification
import android.app.PendingIntent
import android.app.RemoteInput
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.pm.ApplicationInfo
import android.graphics.Bitmap
import android.graphics.Canvas
import android.os.Build
import android.os.Bundle
import android.service.notification.NotificationListenerService
import android.service.notification.StatusBarNotification
import android.util.LruCache
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import dev.axihub.AxiHubApp
import java.io.ByteArrayOutputStream

/**
 * This device as a notification source: hands posted and removed notifications to the hub,
 * performs actions and replies that another device asks for, and cancels the real notification
 * when another device dismisses it.
 *
 * Bound by the system once the user grants notification access (Settings, a restricted setting
 * for sideloaded apps on Android 13 and later; Setup leads the user through it). Runs in the app
 * process, so it reaches the hub through [AxiHubApp.sync].
 */
class AxiNotificationListener : NotificationListenerService() {
    private val app get() = application as AxiHubApp
    private val tracker = ForwardTracker()

    override fun onListenerConnected() {
        current = this
        tracker.clear()
        app.sync.setListenerStatus(ListenerStatus(granted = true, connected = true))
        app.controller.log("notification access: listener connected")
        // Hand over what is showing now, so other devices start from the current state.
        runCatching { activeNotifications }.getOrNull()?.forEach { posted(it) }
    }

    override fun onListenerDisconnected() {
        if (current === this) current = null
        app.sync.setListenerStatus(ListenerStatus(granted = isGranted(this), connected = false))
        app.controller.log("notification access: listener disconnected")
    }

    override fun onNotificationPosted(sbn: StatusBarNotification?) {
        sbn?.let { runCatching { posted(it) }.onFailure { e -> app.controller.log("could not read a notification from ${it.packageName}: $e") } }
    }

    override fun onNotificationRemoved(sbn: StatusBarNotification?, rankingMap: RankingMap?, reason: Int) {
        val key = sbn?.key ?: return
        if (tracker.removed(key)) app.sync.notificationRemoved(key)
    }

    private fun posted(sbn: StatusBarNotification) {
        val facts = NotificationReader.facts(sbn)
        // Settings > Notifications > "Send this phone's notifications" off: nothing leaves.
        if (!NotificationRules.shouldForward(facts, packageName) || !app.prefs.forwardNotifications) {
            // Forwarded before and now filtered (it became ongoing, for example): it is gone for the others.
            if (tracker.removed(sbn.key)) app.sync.notificationRemoved(sbn.key)
            return
        }
        val n = NotificationReader.posted(this, sbn, facts, icon = null)
        if (!tracker.shouldSend(sbn.key, ForwardTracker.fingerprint(n))) return
        app.sync.notificationPosted(n.copy(iconPng = NotificationReader.appIconPng(this, sbn.packageName)))
    }

    /** Performs action [actionId] (its index) of notification [key]; with [text], as a reply. Null when done. */
    fun perform(key: String, actionId: String, text: String?): String? {
        val sbn = runCatching { getActiveNotifications(arrayOf(key)) }.getOrNull()?.firstOrNull()
            ?: return "it is no longer showing"
        val action = sbn.notification.actions?.getOrNull(actionId.toIntOrNull() ?: -1) ?: return "that action is gone"
        val fill = Intent()
        if (text != null) {
            val inputs = action.remoteInputs?.filter { it.allowFreeFormInput }.orEmpty()
            if (inputs.isEmpty()) return "it takes no reply"
            val results = Bundle().apply { inputs.forEach { putCharSequence(it.resultKey, text) } }
            RemoteInput.addResultsToIntent(inputs.toTypedArray(), fill, results)
            RemoteInput.setResultsSource(fill, RemoteInput.SOURCE_FREE_FORM_INPUT)
        }
        return try {
            val options = if (Build.VERSION.SDK_INT >= 34) {
                @Suppress("DEPRECATION") // ALLOWED still means "allowed when this app could start one"
                ActivityOptions.makeBasic()
                    .setPendingIntentBackgroundActivityStartMode(ActivityOptions.MODE_BACKGROUND_ACTIVITY_START_ALLOWED)
                    .toBundle()
            } else {
                null
            }
            action.actionIntent.send(this, 0, fill, null, null, null, options)
            null
        } catch (e: PendingIntent.CanceledException) {
            "the app withdrew the action"
        }
    }

    fun cancel(key: String): Boolean = runCatching { cancelNotification(key) }.isSuccess

    companion object {
        @Volatile var current: AxiNotificationListener? = null
            private set

        fun component(context: Context) = ComponentName(context, AxiNotificationListener::class.java)

        fun isGranted(context: Context): Boolean =
            NotificationManagerCompat.getEnabledListenerPackages(context).contains(context.packageName)

        /** Granted but not bound (the system or the vendor dropped it): ask for a new binding. */
        fun rebindIfNeeded(context: Context) {
            if (isGranted(context) && current == null) runCatching { requestRebind(component(context)) }
        }
    }
}

/** Reads a [StatusBarNotification] into the plain values the rules and the hub need. */
object NotificationReader {
    /** Set on every notification AxiHub presents for another device, so the listener never sends it back. */
    const val EXTRA_PRESENTATION = "dev.axihub.extra.PRESENTATION"

    private val labels = LruCache<String, String>(128)
    private val icons = LruCache<String, ByteArray>(48)

    fun facts(sbn: StatusBarNotification): NotificationFacts {
        val n = sbn.notification
        val (title, text) = titleAndText(n)
        return NotificationFacts(
            packageName = sbn.packageName,
            key = sbn.key,
            ongoing = n.flags and Notification.FLAG_ONGOING_EVENT != 0,
            foregroundService = n.flags and Notification.FLAG_FOREGROUND_SERVICE != 0,
            groupSummary = n.flags and Notification.FLAG_GROUP_SUMMARY != 0,
            localOnly = n.flags and Notification.FLAG_LOCAL_ONLY != 0,
            category = n.category,
            title = title,
            text = text,
            axiHubPresentation = n.extras?.getBoolean(EXTRA_PRESENTATION, false) == true,
        )
    }

    fun posted(context: Context, sbn: StatusBarNotification, facts: NotificationFacts, icon: ByteArray?): PostedNotification {
        val actions = sbn.notification.actions.orEmpty().mapIndexedNotNull { i, a ->
            val label = a.title?.toString()?.takeIf { it.isNotBlank() } ?: return@mapIndexedNotNull null
            NotificationAction(i.toString(), label, input = a.remoteInputs?.any { it.allowFreeFormInput } == true)
        }
        return PostedNotification(
            key = sbn.key,
            appId = sbn.packageName,
            appName = appName(context, sbn),
            title = NotificationRules.clip(facts.title),
            text = NotificationRules.clip(facts.text),
            time = sbn.postTime.toULong(),
            actions = actions,
            iconPng = icon,
        )
    }

    /** Title and text, with chats read as their last few messages and inbox styles as their lines. */
    fun titleAndText(n: Notification): Pair<String, String> {
        val ex = n.extras ?: Bundle.EMPTY
        val chat = runCatching { NotificationCompat.MessagingStyle.extractMessagingStyleFromNotification(n) }.getOrNull()
        if (chat != null && chat.messages.isNotEmpty()) {
            val title = chat.conversationTitle?.toString()
                ?: ex.getCharSequence(Notification.EXTRA_TITLE)?.toString().orEmpty()
            val text = NotificationRules.chatText(chat.messages.map { (it.person?.name?.toString()) to (it.text?.toString().orEmpty()) })
            return title to text
        }
        val title = (ex.getCharSequence(Notification.EXTRA_TITLE_BIG) ?: ex.getCharSequence(Notification.EXTRA_TITLE))?.toString().orEmpty()
        val lines = ex.getCharSequenceArray(Notification.EXTRA_TEXT_LINES)?.joinToString("\n")
        val text = (ex.getCharSequence(Notification.EXTRA_BIG_TEXT)?.toString()?.takeIf { it.isNotBlank() }
            ?: lines?.takeIf { it.isNotBlank() }
            ?: ex.getCharSequence(Notification.EXTRA_TEXT)?.toString()).orEmpty()
        return title.trim() to text.trim()
    }

    fun appName(context: Context, sbn: StatusBarNotification): String {
        val pkg = sbn.packageName
        labels.get(pkg)?.let { return it }
        val pm = context.packageManager
        @Suppress("DEPRECATION")
        val info: ApplicationInfo? = runCatching { pm.getApplicationInfo(pkg, 0) }.getOrNull()
            ?: runCatching { sbn.notification.extras?.getParcelable<ApplicationInfo>("android.appInfo") }.getOrNull()
        val name = info?.let { runCatching { pm.getApplicationLabel(it).toString() }.getOrNull() } ?: pkg
        labels.put(pkg, name)
        return name
    }

    /** The app's icon as a 96 px PNG (well under the contract's 512 KiB), cached per app. */
    fun appIconPng(context: Context, pkg: String): ByteArray? {
        icons.get(pkg)?.let { return it }
        val png = runCatching {
            val d = context.packageManager.getApplicationIcon(pkg)
            val size = 96
            val bmp = Bitmap.createBitmap(size, size, Bitmap.Config.ARGB_8888)
            d.setBounds(0, 0, size, size)
            d.draw(Canvas(bmp))
            ByteArrayOutputStream().use { out ->
                bmp.compress(Bitmap.CompressFormat.PNG, 100, out)
                out.toByteArray()
            }
        }.getOrNull() ?: return null
        icons.put(pkg, png)
        return png
    }
}
