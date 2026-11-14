package dev.axihub.sync

import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import androidx.core.app.NotificationManagerCompat
import androidx.core.app.RemoteInput
import dev.axihub.AxiHubApp

/**
 * The buttons on AxiHub's phase 2 notifications: reply, the other actions and dismissal of other
 * devices' notifications; stop ringing; copy a received text; accept, decline or cancel a
 * transfer. Not exported: only this app's pending intents reach it.
 */
class SyncActionReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val app = context.applicationContext as AxiHubApp
        val sync = app.sync
        val source = intent.getStringExtra(EXTRA_SOURCE).orEmpty()
        val key = intent.getStringExtra(EXTRA_KEY).orEmpty()
        when (intent.action) {
            ACTION_REPLY -> {
                val text = RemoteInput.getResultsFromIntent(intent)?.getCharSequence(KEY_REPLY)?.toString()?.trim()
                if (!text.isNullOrEmpty()) sync.notificationAction(source, key, intent.getStringExtra(EXTRA_ACTION).orEmpty(), text, fromPresentation = true)
            }
            ACTION_DO -> sync.notificationAction(source, key, intent.getStringExtra(EXTRA_ACTION).orEmpty(), null, fromPresentation = true)
            ACTION_DISMISS -> sync.notificationDismiss(source, key)
            ACTION_STOP_RING -> sync.stopLocalRing()
            ACTION_COPY -> {
                val text = intent.getStringExtra(EXTRA_TEXT).orEmpty()
                context.getSystemService(ClipboardManager::class.java)?.setPrimaryClip(ClipData.newPlainText("AxiHub", text))
                intent.getStringExtra(EXTRA_TAG)?.let { NotificationManagerCompat.from(context).cancel(it, intent.getIntExtra(EXTRA_ID, 0)) }
            }
            ACTION_ACCEPT -> sync.acceptTransfer(key)
            ACTION_DECLINE -> sync.declineTransfer(key)
            ACTION_CANCEL -> sync.cancelTransfer(key)
        }
    }

    companion object {
        const val ACTION_REPLY = "dev.axihub.action.SYNC_REPLY"
        const val ACTION_DO = "dev.axihub.action.SYNC_ACTION"
        const val ACTION_DISMISS = "dev.axihub.action.SYNC_DISMISS"
        const val ACTION_STOP_RING = "dev.axihub.action.STOP_RING"
        const val ACTION_COPY = "dev.axihub.action.COPY_TEXT"
        const val ACTION_ACCEPT = "dev.axihub.action.TRANSFER_ACCEPT"
        const val ACTION_DECLINE = "dev.axihub.action.TRANSFER_DECLINE"
        const val ACTION_CANCEL = "dev.axihub.action.TRANSFER_CANCEL"
        const val EXTRA_SOURCE = "source"
        const val EXTRA_KEY = "key"
        const val EXTRA_ACTION = "action_id"
        const val EXTRA_TEXT = "text"
        const val EXTRA_TAG = "tag"
        const val EXTRA_ID = "id"
        const val KEY_REPLY = "axihub_reply"

        private fun intent(context: Context, action: String, source: String, key: String) =
            Intent(context, SyncActionReceiver::class.java).setAction(action).putExtra(EXTRA_SOURCE, source).putExtra(EXTRA_KEY, key)

        private fun broadcast(context: Context, code: String, intent: Intent, mutable: Boolean = false): PendingIntent =
            PendingIntent.getBroadcast(
                context, code.hashCode(), intent,
                (if (mutable) PendingIntent.FLAG_MUTABLE else PendingIntent.FLAG_IMMUTABLE) or PendingIntent.FLAG_UPDATE_CURRENT,
            )

        /** Mutable: the system adds the typed reply to it. */
        fun replyIntent(context: Context, source: String, key: String, actionId: String) =
            broadcast(context, "reply|$source|$key", intent(context, ACTION_REPLY, source, key).putExtra(EXTRA_ACTION, actionId), mutable = true)

        fun actionIntent(context: Context, source: String, key: String, actionId: String) =
            broadcast(context, "do|$source|$key|$actionId", intent(context, ACTION_DO, source, key).putExtra(EXTRA_ACTION, actionId))

        fun dismissIntent(context: Context, source: String, key: String) =
            broadcast(context, "dismiss|$source|$key", intent(context, ACTION_DISMISS, source, key))

        fun stopRingIntent(context: Context) =
            broadcast(context, "stop-ring", Intent(context, SyncActionReceiver::class.java).setAction(ACTION_STOP_RING))

        fun copyIntent(context: Context, text: String, tag: String, id: Int) = broadcast(
            context, "copy|$tag",
            Intent(context, SyncActionReceiver::class.java).setAction(ACTION_COPY).putExtra(EXTRA_TEXT, text).putExtra(EXTRA_TAG, tag).putExtra(EXTRA_ID, id),
        )

        fun transferIntent(context: Context, action: String, transferId: String) =
            broadcast(context, "$action|$transferId", intent(context, action, "", transferId))
    }
}
