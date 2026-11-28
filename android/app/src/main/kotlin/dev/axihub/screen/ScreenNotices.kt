package dev.axihub.screen

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import androidx.core.app.NotificationCompat
import dev.axihub.R
import dev.axihub.ui.MainActivity

/**
 * The screen session's notifications: the request ("<device> wants to see this screen", with
 * Allow and Decline) and, for the whole session, the notice the contract requires ("Screen is
 * being viewed by <device>", with Stop), which is also the capture service's foreground
 * notification.
 */
object ScreenNotices {
    const val CHANNEL_REQUESTS = "screen_requests"
    const val CHANNEL_SESSION = "screen_session"
    const val ID_REQUEST = 40
    const val ID_SESSION = 41

    fun createChannels(context: Context) {
        val nm = context.getSystemService(NotificationManager::class.java)
        nm.createNotificationChannel(
            NotificationChannel(CHANNEL_REQUESTS, "Screen requests", NotificationManager.IMPORTANCE_HIGH).apply {
                description = "When one of your devices asks to see and control this screen."
            },
        )
        nm.createNotificationChannel(
            NotificationChannel(CHANNEL_SESSION, "Screen being viewed", NotificationManager.IMPORTANCE_DEFAULT).apply {
                description = "Shows for as long as another device sees this screen, with a way to stop it."
                setSound(null, null)
                enableVibration(false)
                setShowBadge(false)
            },
        )
    }

    fun requestTitle(peerName: String) = "$peerName wants to see this screen"

    fun requestText(control: Boolean) =
        if (control) "Allow to share your screen with it. It will be able to tap and type here." else "Allow to share your screen with it."

    fun sessionTitle(peerName: String) = "Screen is being viewed by $peerName"

    const val SESSION_TEXT = "Everything on the screen is visible to it. Tap Stop to end."

    fun showRequest(context: Context, sessionId: String, peerName: String, control: Boolean) {
        val allow = PendingIntent.getActivity(
            context, 1, ScreenConsentActivity.intent(context, sessionId),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val decline = PendingIntent.getBroadcast(
            context, 2, ScreenActionReceiver.intent(context, ScreenActionReceiver.ACTION_DECLINE, sessionId),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val n = NotificationCompat.Builder(context, CHANNEL_REQUESTS)
            .setSmallIcon(R.drawable.ic_stat_hub)
            .setContentTitle(requestTitle(peerName))
            .setContentText(requestText(control))
            .setCategory(NotificationCompat.CATEGORY_REMINDER)
            .setPriority(NotificationCompat.PRIORITY_HIGH)
            .setContentIntent(allow)
            .setDeleteIntent(decline)
            .addAction(0, "Decline", decline)
            .addAction(0, "Allow", allow)
            .setAutoCancel(true)
            .setTimeoutAfter(SourceSessionMachine.CONSENT_TIMEOUT_MS)
            .build()
        runCatching { context.getSystemService(NotificationManager::class.java).notify(ID_REQUEST, n) }
    }

    fun cancelRequest(context: Context) {
        runCatching { context.getSystemService(NotificationManager::class.java).cancel(ID_REQUEST) }
    }

    fun session(context: Context, peerName: String, sessionId: String): Notification {
        val stop = PendingIntent.getBroadcast(
            context, 3, ScreenActionReceiver.intent(context, ScreenActionReceiver.ACTION_STOP, sessionId),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val open = PendingIntent.getActivity(context, 4, Intent(context, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE)
        return NotificationCompat.Builder(context, CHANNEL_SESSION)
            .setSmallIcon(R.drawable.ic_stat_hub)
            .setContentTitle(sessionTitle(peerName))
            .setContentText(SESSION_TEXT)
            .setOngoing(true)
            .setSilent(true)
            .setUsesChronometer(true)
            .setShowWhen(true)
            .setCategory(NotificationCompat.CATEGORY_SERVICE)
            .setForegroundServiceBehavior(NotificationCompat.FOREGROUND_SERVICE_IMMEDIATE)
            .setContentIntent(open)
            .addAction(0, "Stop", stop)
            .build()
    }
}

/** Decline on the request, Stop on the session notice. */
class ScreenActionReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val id = intent.getStringExtra(EXTRA_SESSION) ?: return
        when (intent.action) {
            ACTION_DECLINE -> ScreenSource.consentDeclined(context, id, SourceSessionMachine.REASON_DECLINED)
            ACTION_STOP -> ScreenSource.endedHere(context, id, SourceSessionMachine.REASON_STOPPED_HERE)
        }
    }

    companion object {
        const val ACTION_DECLINE = "dev.axihub.action.SCREEN_DECLINE"
        const val ACTION_STOP = "dev.axihub.action.SCREEN_STOP"
        const val EXTRA_SESSION = "session"

        fun intent(context: Context, action: String, sessionId: String): Intent =
            Intent(context, ScreenActionReceiver::class.java).setAction(action).putExtra(EXTRA_SESSION, sessionId)
    }
}
