package dev.axihub.sync

import dev.axihub.core.NotificationItem
import android.Manifest
import android.app.NotificationChannel
import android.app.NotificationChannelGroup
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.BitmapFactory
import android.os.Build
import android.os.Bundle
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.app.RemoteInput
import androidx.core.content.ContextCompat
import dev.axihub.R
import dev.axihub.ui.MainActivity

/**
 * Other devices' notifications, presented as Android notifications here: one channel per source
 * device ("From Pixel phone", so each can be tuned in system settings), grouped per device under
 * a summary, attributed in the header ("AxiHub · Pixel phone · WhatsApp"). Reply, the other
 * actions and dismissal go back through [SyncActionReceiver] to the hub; a presentation is
 * withdrawn when the notification is dismissed anywhere.
 *
 * Every presentation carries [NotificationReader.EXTRA_PRESENTATION], and it is posted by this
 * app, so the notification listener never sends it back.
 */
class SinkNotifier(context: Context) {
    private val app = context.applicationContext
    private val manager = NotificationManagerCompat.from(app)

    /** What is on screen per source: key to item (for summaries and for re-posting after a reply). */
    private val shown = HashMap<String, LinkedHashMap<String, Pair<NotificationItem, String>>>()

    @Synchronized
    fun present(item: NotificationItem, deviceName: String, iconPath: String?, alert: Boolean) {
        if (!allowed()) return
        ensureChannel(item.source, deviceName)
        val builder = build(item, deviceName, iconPath, alert, replied = null, error = null)
        notify(tag(item.source, item.key), builder)
        shown.getOrPut(item.source) { LinkedHashMap() }.apply {
            remove(item.key)
            put(item.key, item to deviceName)
        }
        postSummary(item.source, deviceName)
    }

    @Synchronized
    fun withdraw(source: String, key: String) {
        manager.cancel(tag(source, key), ID)
        val list = shown[source] ?: return
        list.remove(key)
        if (list.isEmpty()) {
            shown.remove(source)
            manager.cancel(summaryTag(source), ID)
        } else {
            postSummary(source, list.values.last().second)
        }
    }

    @Synchronized
    fun withdrawAll(source: String?) {
        val sources = if (source == null) shown.keys.toList() else listOf(source)
        for (s in sources) {
            shown.remove(s)?.keys?.forEach { manager.cancel(tag(s, it), ID) }
            manager.cancel(summaryTag(s), ID)
        }
    }

    /** After a reply from the notification: stop the spinner and show what was sent, or why not. */
    @Synchronized
    fun replyResult(source: String, key: String, text: String, error: String?) {
        val (item, deviceName) = shown[source]?.get(key) ?: return
        if (!allowed()) return
        notify(tag(source, key), build(item, deviceName, null, alert = false, replied = text, error = error))
    }

    private fun build(item: NotificationItem, deviceName: String, iconPath: String?, alert: Boolean, replied: String?, error: String?): NotificationCompat.Builder {
        val source = item.source
        val title = item.title.ifBlank { item.appName }
        val text = if (error != null) "Not sent: $error" else item.text
        val b = NotificationCompat.Builder(app, channelId(source))
            .setSmallIcon(R.drawable.ic_stat_hub)
            .setContentTitle(title)
            .setContentText(text)
            .setStyle(NotificationCompat.BigTextStyle().bigText(text))
            .setSubText("$deviceName · ${item.appName}")
            .setWhen(item.time.toLong())
            .setShowWhen(true)
            .setGroup(groupKey(source))
            .setCategory(if (Format.hasReply(item)) NotificationCompat.CATEGORY_MESSAGE else NotificationCompat.CATEGORY_EVENT)
            .setContentIntent(SyncIntents.openDevice(app, source, "notifications"))
            .setDeleteIntent(SyncActionReceiver.dismissIntent(app, source, item.key))
            .setAutoCancel(false)
            .addExtras(Bundle().apply { putBoolean(NotificationReader.EXTRA_PRESENTATION, true) })
        if (!alert || replied != null) b.setSilent(true) else b.setOnlyAlertOnce(true)
        if (replied != null && error == null) b.setRemoteInputHistory(arrayOf(replied))
        iconPath?.let { path -> runCatching { BitmapFactory.decodeFile(path) }.getOrNull()?.let { b.setLargeIcon(it) } }
        // Reply first (it is what people use), then up to two more actions.
        History.replyAction(item)?.let { a ->
            val input = RemoteInput.Builder(SyncActionReceiver.KEY_REPLY).setLabel("Reply to ${title.take(40)}").build()
            b.addAction(
                NotificationCompat.Action.Builder(0, a.label, SyncActionReceiver.replyIntent(app, source, item.key, a.id))
                    .addRemoteInput(input)
                    .setAllowGeneratedReplies(false)
                    .setSemanticAction(NotificationCompat.Action.SEMANTIC_ACTION_REPLY)
                    .build(),
            )
        }
        for (a in History.plainActions(item).take(if (History.replyAction(item) != null) 2 else 3)) {
            b.addAction(NotificationCompat.Action.Builder(0, a.label, SyncActionReceiver.actionIntent(app, source, item.key, a.id)).build())
        }
        return b
    }

    private fun postSummary(source: String, deviceName: String) {
        val items = shown[source]?.values?.map { it.first }.orEmpty()
        if (items.isEmpty()) return
        val inbox = NotificationCompat.InboxStyle().setSummaryText(deviceName)
        items.takeLast(5).reversed().forEach { inbox.addLine("${it.appName}: ${it.title.ifBlank { it.text }}") }
        val b = NotificationCompat.Builder(app, channelId(source))
            .setSmallIcon(R.drawable.ic_stat_hub)
            .setContentTitle(deviceName)
            .setContentText("${items.size} ${if (items.size == 1) "notification" else "notifications"}")
            .setSubText(deviceName)
            .setStyle(inbox)
            .setGroup(groupKey(source))
            .setGroupSummary(true)
            .setGroupAlertBehavior(NotificationCompat.GROUP_ALERT_CHILDREN)
            .setSilent(true)
            .setContentIntent(SyncIntents.openDevice(app, source, "notifications"))
            .addExtras(Bundle().apply { putBoolean(NotificationReader.EXTRA_PRESENTATION, true) })
        notify(summaryTag(source), b)
    }

    private fun ensureChannel(source: String, deviceName: String) {
        val nm = app.getSystemService(NotificationManager::class.java)
        if (nm.getNotificationChannelGroup(GROUP) == null) {
            nm.createNotificationChannelGroup(NotificationChannelGroup(GROUP, "Your other devices"))
        }
        val id = channelId(source)
        val existing = nm.getNotificationChannel(id)
        if (existing != null && existing.name == "From $deviceName") return
        // Creating it again with a new name renames it; the user's own settings for it stay.
        val channel = NotificationChannel(id, "From $deviceName", NotificationManager.IMPORTANCE_HIGH).apply {
            description = "Notifications from $deviceName, shown here by AxiHub. Reply and dismiss go back to $deviceName."
            group = GROUP
            setShowBadge(true)
        }
        nm.createNotificationChannel(channel)
    }

    private fun notify(tag: String, builder: NotificationCompat.Builder) {
        try {
            manager.notify(tag, ID, builder.build())
        } catch (_: SecurityException) {
            // Notification permission withdrawn between the check and the call.
        }
    }

    private fun allowed(): Boolean =
        (Build.VERSION.SDK_INT < 33 ||
            ContextCompat.checkSelfPermission(app, Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED) &&
            manager.areNotificationsEnabled()

    private object Format {
        fun hasReply(item: NotificationItem) = item.actions.any { it.input }
    }

    companion object {
        const val GROUP = "devices"
        const val ID = 20

        fun channelId(source: String) = "from-${source.take(16)}"
        fun groupKey(source: String) = "dev.axihub.from.${source.take(16)}"
        fun tag(source: String, key: String) = "n|${source.take(16)}|$key"
        fun summaryTag(source: String) = "summary|${source.take(16)}"
    }
}

/** Pending intents that open the app on a page. */
object SyncIntents {
    fun openDevice(context: Context, deviceId: String, tab: String): PendingIntent = PendingIntent.getActivity(
        context,
        ("open|$deviceId|$tab").hashCode(),
        Intent(context, MainActivity::class.java)
            .setAction(MainActivity.ACTION_OPEN_DEVICE)
            .putExtra(MainActivity.EXTRA_DEVICE, deviceId)
            .putExtra(MainActivity.EXTRA_TAB, tab)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP),
        PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
    )
}
