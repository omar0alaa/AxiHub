package dev.axihub.hub

import android.Manifest
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat
import dev.axihub.R
import dev.axihub.core.PairingSession
import dev.axihub.core.PairingStage
import dev.axihub.ui.MainActivity
import dev.axihub.ui.format.Format

/**
 * The pairing notification (contract: an incoming request while the app is not on screen must
 * reach the user). High priority, so it shows as a heads-up; Accept and Decline work from the
 * notification itself through [PairingActionReceiver], without opening the app.
 *
 * Device session 2026-11-13: without it the phone sat on its home screen while the PC waited
 * for a confirmation that never came, and the pairing timed out.
 */
class PairingNotifier(context: Context) : PairingAlerts {
    private val app = context.applicationContext
    private val manager = NotificationManagerCompat.from(app)

    /** Sessions this notifier has a notification up for, with the stage it shows. */
    private val shown = HashMap<String, PairingStage>()

    @Synchronized
    override fun requestAttention(session: PairingSession) {
        if (!allowed()) return
        val (title, text) = Format.pairingRequestText(session)
        val builder = base(session)
            .setContentTitle(title)
            .setContentText(text)
            .setStyle(NotificationCompat.BigTextStyle().bigText(text))
            .setPriority(NotificationCompat.PRIORITY_HIGH)
            .setCategory(NotificationCompat.CATEGORY_RECOMMENDATION)
            .setAutoCancel(false)
            .setOngoing(true)
            .addAction(
                NotificationCompat.Action.Builder(0, "Decline", answerIntent(session, accept = false))
                    .build(),
            )
            .addAction(
                NotificationCompat.Action.Builder(0, if (session.code != null) "Codes match" else "Pair", answerIntent(session, accept = true))
                    // Pairing from a locked phone would let anyone nearby add a device.
                    .setAuthenticationRequired(true)
                    .build(),
            )
        val remaining = session.expiresAt.toLong() - System.currentTimeMillis()
        if (remaining > 0) builder.setTimeoutAfter(remaining)
        notify(session, builder)
        shown[session.sessionId] = session.stage
    }

    @Synchronized
    override fun sessionChanged(session: PairingSession) {
        val id = session.sessionId
        if (id !in shown) return
        val peer = session.peer.name
        when (session.stage) {
            PairingStage.AWAITING_CONFIRMATION -> Unit // still up; the app is on screen now
            PairingStage.CONNECTING, PairingStage.WAITING_FOR_PEER -> quiet(session, "Waiting for $peer", "Accepted here. $peer confirms next.", 90_000)
            PairingStage.PAIRED -> quiet(session, "Paired with $peer", "$peer is now part of your hub.", 15_000)
            PairingStage.DECLINED, PairingStage.FAILED, PairingStage.EXPIRED, PairingStage.CANCELLED -> {
                manager.cancel(TAG, notificationId(id))
                shown.remove(id)
            }
        }
        if (session.stage.isFinal) shown.remove(id)
    }

    @Synchronized
    override fun clearRequests() {
        val waiting = shown.filterValues { it == PairingStage.AWAITING_CONFIRMATION }.keys
        for (id in waiting) {
            manager.cancel(TAG, notificationId(id))
            shown.remove(id)
        }
    }

    /** Called by [PairingActionReceiver] right after a tap, before the core's event arrives. */
    @Synchronized
    fun answered(sessionId: String, peer: String, accept: Boolean) {
        if (sessionId !in shown) return
        if (!accept) {
            manager.cancel(TAG, notificationId(sessionId))
            shown.remove(sessionId)
            return
        }
        val builder = NotificationCompat.Builder(app, CHANNEL)
            .setSmallIcon(R.drawable.ic_stat_hub)
            .setContentTitle("Pairing with $peer")
            .setContentText("Accepted here. $peer confirms next.")
            .setOnlyAlertOnce(true)
            .setSilent(true)
            .setTimeoutAfter(90_000)
            .setContentIntent(openIntent())
        if (allowed()) {
            try {
                manager.notify(TAG, notificationId(sessionId), builder.build())
            } catch (_: SecurityException) {
                // Notification permission withdrawn between the check and the call.
            }
        }
        shown[sessionId] = PairingStage.WAITING_FOR_PEER
    }

    private fun quiet(session: PairingSession, title: String, text: String, timeoutMs: Long) {
        if (!allowed()) return
        val builder = base(session)
            .setContentTitle(title)
            .setContentText(text)
            .setSilent(true)
            .setAutoCancel(true)
            .setTimeoutAfter(timeoutMs)
        notify(session, builder)
        shown[session.sessionId] = session.stage
    }

    private fun base(session: PairingSession) = NotificationCompat.Builder(app, CHANNEL)
        .setSmallIcon(R.drawable.ic_stat_hub)
        .setOnlyAlertOnce(true)
        .setVisibility(NotificationCompat.VISIBILITY_PUBLIC)
        .setContentIntent(openIntent())
        .setGroup("pairing-${session.sessionId}")

    private fun notify(session: PairingSession, builder: NotificationCompat.Builder) {
        try {
            manager.notify(TAG, notificationId(session.sessionId), builder.build())
        } catch (_: SecurityException) {
            // Notification permission withdrawn between the check and the call.
        }
    }

    private fun allowed(): Boolean =
        (Build.VERSION.SDK_INT < 33 ||
            ContextCompat.checkSelfPermission(app, Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED) &&
            manager.areNotificationsEnabled()

    private fun openIntent(): PendingIntent = PendingIntent.getActivity(
        app, 10,
        Intent(app, MainActivity::class.java)
            .setAction(MainActivity.ACTION_OPEN_PAIRING)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP),
        PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
    )

    private fun answerIntent(session: PairingSession, accept: Boolean): PendingIntent = PendingIntent.getBroadcast(
        app,
        // Distinct request codes per session and answer, so the extras are never shared.
        notificationId(session.sessionId) * 2 + if (accept) 1 else 0,
        Intent(app, PairingActionReceiver::class.java)
            .setAction(if (accept) PairingActionReceiver.ACTION_ACCEPT else PairingActionReceiver.ACTION_DECLINE)
            .putExtra(PairingActionReceiver.EXTRA_SESSION, session.sessionId)
            .putExtra(PairingActionReceiver.EXTRA_PEER, session.peer.name),
        PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
    )

    companion object {
        const val CHANNEL = "pairing"
        private const val TAG = "pairing"

        fun notificationId(sessionId: String) = (sessionId.hashCode() and 0x3fffffff) % 1_000_000 + 1000

        fun createChannel(context: Context) {
            val channel = NotificationChannel(CHANNEL, "Pairing requests", NotificationManager.IMPORTANCE_HIGH).apply {
                description = "Another device asks to pair with this one. Accept or decline from the notification."
                setShowBadge(true)
            }
            context.getSystemService(NotificationManager::class.java).createNotificationChannel(channel)
        }
    }
}
