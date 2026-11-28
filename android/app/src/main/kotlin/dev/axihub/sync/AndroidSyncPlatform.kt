package dev.axihub.sync

import dev.axihub.core.ClipboardContent
import dev.axihub.core.NotificationItem
import dev.axihub.core.Transfer
import dev.axihub.core.TransferDirection
import dev.axihub.core.TransferState
import android.Manifest
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat
import dev.axihub.R

/**
 * [SyncPlatform] on Android: the clipboard writer, the sink notifier, the notification listener,
 * the ringer, received links and transfer notifications.
 */
class AndroidSyncPlatform(
    context: Context,
    /** True while an activity of this app is on screen (links may then open directly). */
    private val onScreen: () -> Boolean,
) : SyncPlatform {
    private val app = context.applicationContext
    private val manager = NotificationManagerCompat.from(app)
    val clipboard = AndroidClipboard(app)
    val sink = SinkNotifier(app)
    val ringer = Ringer(app)

    override fun writeClipboard(content: ClipboardContent) = clipboard.write(content)

    override fun present(item: NotificationItem, deviceName: String, iconPath: String?, alert: Boolean) =
        sink.present(item, deviceName, iconPath, alert)

    override fun withdraw(source: String, key: String) = sink.withdraw(source, key)
    override fun withdrawAll(source: String?) = sink.withdrawAll(source)
    override fun replyResult(source: String, key: String, text: String, error: String?) = sink.replyResult(source, key, text, error)

    override fun performLocal(key: String, actionId: String, text: String?): String? {
        val listener = AxiNotificationListener.current ?: return "notification access is off on this device"
        return listener.perform(key, actionId, text)
    }

    override fun cancelLocal(key: String): Boolean = AxiNotificationListener.current?.cancel(key) ?: false

    override fun ringStart(from: String, fromName: String) = ringer.start(fromName)
    override fun ringStop() = ringer.stop()

    // ---- Links ----

    override fun linkReceived(from: String, fromName: String, text: String, openNow: Boolean) {
        val url = Links.asUrl(text)
        if (url != null && openNow && onScreen()) {
            try {
                app.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url)).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
                return
            } catch (_: ActivityNotFoundException) {
                // No app opens it: show it instead.
            }
        }
        if (!allowed()) return
        val tag = "link|${System.currentTimeMillis()}"
        val b = NotificationCompat.Builder(app, CHANNEL_LINKS)
            .setSmallIcon(R.drawable.ic_stat_hub)
            .setContentTitle(if (url != null) "Link from $fromName" else "Text from $fromName")
            .setContentText(text)
            .setStyle(NotificationCompat.BigTextStyle().bigText(text))
            .setAutoCancel(true)
            .addAction(NotificationCompat.Action.Builder(0, "Copy", SyncActionReceiver.copyIntent(app, text, tag, ID_LINK)).build())
        if (url != null) {
            val open = PendingIntent.getActivity(
                app, tag.hashCode(), Intent(Intent.ACTION_VIEW, Uri.parse(url)).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
                PendingIntent.FLAG_IMMUTABLE,
            )
            b.setContentIntent(open).addAction(NotificationCompat.Action.Builder(0, "Open", open).build())
        } else {
            b.setContentIntent(SyncIntents.openDevice(app, from, "files"))
        }
        post(tag, ID_LINK, b.build())
    }

    // ---- Transfers ----

    override fun transferChanged(transfer: Transfer, peerName: String) {
        if (!allowed()) return
        val t = transfer
        val tag = "transfer|${t.id}"
        val what = Transfers.what(t)
        val incoming = t.direction == TransferDirection.INCOMING
        when (t.state) {
            TransferState.OFFERED -> if (incoming) {
                val b = NotificationCompat.Builder(app, CHANNEL_FILES)
                    .setSmallIcon(R.drawable.ic_stat_hub)
                    .setContentTitle("$peerName wants to send $what")
                    .setContentText(Transfers.sizeLine(t))
                    .setContentIntent(SyncIntents.openDevice(app, t.peer, "files"))
                    .addAction(NotificationCompat.Action.Builder(0, "Decline", SyncActionReceiver.transferIntent(app, SyncActionReceiver.ACTION_DECLINE, t.id)).build())
                    .addAction(NotificationCompat.Action.Builder(0, "Accept", SyncActionReceiver.transferIntent(app, SyncActionReceiver.ACTION_ACCEPT, t.id)).build())
                post(tag, ID_TRANSFER, b.build())
            }
            TransferState.TRANSFERRING -> {
                val total = t.bytesTotal.toLong().coerceAtLeast(1)
                val percent = (t.bytesDone.toLong() * 100 / total).toInt().coerceIn(0, 100)
                val b = NotificationCompat.Builder(app, CHANNEL_PROGRESS)
                    .setSmallIcon(R.drawable.ic_stat_hub)
                    .setContentTitle(if (incoming) "Receiving $what from $peerName" else "Sending $what to $peerName")
                    .setContentText(Transfers.progressLine(t))
                    .setProgress(100, percent, t.bytesTotal == 0uL)
                    .setOngoing(true)
                    .setSilent(true)
                    .setOnlyAlertOnce(true)
                    .setContentIntent(SyncIntents.openDevice(app, t.peer, "files"))
                    .addAction(NotificationCompat.Action.Builder(0, "Cancel", SyncActionReceiver.transferIntent(app, SyncActionReceiver.ACTION_CANCEL, t.id)).build())
                post(tag, ID_TRANSFER, b.build())
            }
            TransferState.DONE -> {
                manager.cancel(tag, ID_TRANSFER)
                if (!incoming) return
                val single = t.savedPaths.singleOrNull()
                val open = if (single != null) {
                    val mime = t.items.singleOrNull()?.mime ?: runCatching { app.contentResolver.getType(Uri.parse(single)) }.getOrNull()
                    PendingIntent.getActivity(
                        app, tag.hashCode(),
                        Intent(Intent.ACTION_VIEW).setDataAndType(Uri.parse(single), mime ?: "*/*")
                            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK),
                        PendingIntent.FLAG_IMMUTABLE,
                    )
                } else {
                    SyncIntents.openDevice(app, t.peer, "files")
                }
                val b = NotificationCompat.Builder(app, CHANNEL_FILES)
                    .setSmallIcon(R.drawable.ic_stat_hub)
                    .setContentTitle("Received $what from $peerName")
                    .setContentText("Saved in Downloads/AxiHub · ${Transfers.size(t.bytesTotal.toLong())}")
                    .setContentIntent(open)
                    .setAutoCancel(true)
                post("$tag|done", ID_TRANSFER, b.build())
            }
            TransferState.FAILED -> {
                manager.cancel(tag, ID_TRANSFER)
                val b = NotificationCompat.Builder(app, CHANNEL_FILES)
                    .setSmallIcon(R.drawable.ic_stat_hub)
                    .setContentTitle(if (incoming) "Could not receive $what from $peerName" else "Could not send $what to $peerName")
                    .setContentText(t.error ?: "The transfer stopped.")
                    .setContentIntent(SyncIntents.openDevice(app, t.peer, "files"))
                    .setAutoCancel(true)
                post("$tag|done", ID_TRANSFER, b.build())
            }
            TransferState.CANCELLED, TransferState.DECLINED -> manager.cancel(tag, ID_TRANSFER)
        }
    }

    private fun post(tag: String, id: Int, n: android.app.Notification) {
        try {
            manager.notify(tag, id, n)
        } catch (_: SecurityException) {
            // Notification permission withdrawn between the check and the call.
        }
    }

    private fun allowed(): Boolean =
        (Build.VERSION.SDK_INT < 33 ||
            ContextCompat.checkSelfPermission(app, Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED) &&
            manager.areNotificationsEnabled()

    companion object {
        const val CHANNEL_FILES = "files"
        const val CHANNEL_PROGRESS = "transfers"
        const val CHANNEL_LINKS = "links"
        const val ID_TRANSFER = 40
        const val ID_LINK = 41

        fun createChannels(context: Context) {
            val nm = context.getSystemService(NotificationManager::class.java)
            nm.createNotificationChannel(
                NotificationChannel(CHANNEL_FILES, "Received files", NotificationManager.IMPORTANCE_DEFAULT).apply {
                    description = "A file arrived from another of your devices, or a transfer needs you."
                },
            )
            nm.createNotificationChannel(
                NotificationChannel(CHANNEL_PROGRESS, "Transfers in progress", NotificationManager.IMPORTANCE_LOW).apply {
                    description = "Progress of files being sent or received, with Cancel."
                    setShowBadge(false)
                },
            )
            nm.createNotificationChannel(
                NotificationChannel(CHANNEL_LINKS, "Links and texts", NotificationManager.IMPORTANCE_HIGH).apply {
                    description = "A link or a short text sent from another of your devices."
                },
            )
            Ringer.createChannel(context)
        }
    }
}

/** Links as received: what counts as one (pure, tested). */
object Links {
    private val URL = Regex("^(https?://|www\\.)\\S+$", RegexOption.IGNORE_CASE)

    /** The text as a URL to open, or null when it is plain text. */
    fun asUrl(text: String): String? {
        val t = text.trim()
        if (!URL.matches(t)) return null
        return if (t.startsWith("www.", ignoreCase = true)) "https://$t" else t
    }
}

/** Lines about transfers, shared by the notifications and the Files tab (pure, tested). */
object Transfers {
    fun size(bytes: Long): String = when {
        bytes < 1024 -> "$bytes bytes"
        bytes < 1024 * 1024 -> "${(bytes + 512) / 1024} KB"
        bytes < 1024L * 1024 * 1024 -> String.format(java.util.Locale.ROOT, "%.1f MB", bytes / 1048576.0)
        else -> String.format(java.util.Locale.ROOT, "%.2f GB", bytes / 1073741824.0)
    }

    /** "report.pdf", or "3 files". */
    fun what(t: Transfer): String = t.items.singleOrNull()?.name?.substringAfterLast('/') ?: "${t.items.size} files"

    fun sizeLine(t: Transfer): String = size(t.bytesTotal.toLong())

    /** "1.2 MB of 4.0 MB". */
    fun progressLine(t: Transfer): String = "${size(t.bytesDone.toLong())} of ${size(t.bytesTotal.toLong())}"

    fun fraction(t: Transfer): Float =
        if (t.bytesTotal == 0uL) 0f else (t.bytesDone.toDouble() / t.bytesTotal.toDouble()).toFloat().coerceIn(0f, 1f)

    /** Active first (offered, then transferring), then the rest newest first. */
    fun ordered(list: Collection<Transfer>): List<Transfer> =
        list.sortedWith(compareBy<Transfer> { if (it.state == TransferState.OFFERED) 0 else if (it.state == TransferState.TRANSFERRING) 1 else 2 }.thenByDescending { it.startedAt })

    fun stateLine(t: Transfer): String = when (t.state) {
        TransferState.OFFERED -> if (t.direction == TransferDirection.INCOMING) "Waiting for you to accept" else "Waiting for the other device to accept"
        TransferState.TRANSFERRING -> if (t.error != null) "Interrupted, waiting to resume: ${t.error}" else progressLine(t)
        TransferState.DONE -> if (t.direction == TransferDirection.INCOMING) "Received · ${size(t.bytesTotal.toLong())}" else "Sent · ${size(t.bytesTotal.toLong())}"
        TransferState.FAILED -> "Failed: ${t.error ?: "the transfer stopped"}"
        TransferState.CANCELLED -> "Cancelled"
        TransferState.DECLINED -> "Declined"
    }
}
