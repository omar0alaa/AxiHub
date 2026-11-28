package dev.axihub.sync

import android.Manifest
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Typeface
import android.media.AudioAttributes
import android.media.RingtoneManager
import android.os.Build
import android.os.Bundle
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.app.Person
import androidx.core.app.RemoteInput
import androidx.core.content.ContextCompat
import androidx.core.graphics.drawable.IconCompat
import dev.axihub.AxiHubApp
import dev.axihub.R
import dev.axihub.core.CallAction
import dev.axihub.core.CallInfo
import dev.axihub.core.CallState
import dev.axihub.core.SmsDirection
import dev.axihub.core.SmsMessage
import dev.axihub.core.SmsSendRequest
import dev.axihub.core.SmsSendState
import dev.axihub.ui.MainActivity

/**
 * [PhonePlatform] on Android (spec/phase3.md 2.8 and 3.4): a text from the phone as a
 * `MessagingStyle` notification with Reply and Mark as read (channel "Texts from your phone"), and
 * an incoming call as a `CallStyle` notification with Decline, Answer on phone and Silence (channel
 * "Calls from your phone", full screen when Android allows it), then the call in progress with
 * Mute and Hang up. HarmonyOS 4.3 draws the same actions as a plain heads-up.
 *
 * Every notification carries [NotificationReader.EXTRA_PRESENTATION], so this device's own
 * listener never sends it back. Nothing of a text is logged.
 */
class AndroidPhonePlatform(context: Context) : PhonePlatform {
    private val app = context.applicationContext
    private val manager = NotificationManagerCompat.from(app)

    /** The texts shown per conversation ("source|thread"), oldest first, for the notification's history. */
    private val shown = HashMap<String, MutableList<SmsMessage>>()

    @Synchronized
    override fun presentText(message: SmsMessage, deviceName: String) {
        if (!allowed()) return
        val key = "${message.source}|${message.thread}"
        val list = shown.getOrPut(key) { mutableListOf() }
        list.removeAll { it.id == message.id }
        list += message
        while (list.size > 6) list.removeAt(0)
        notify(textTag(message.source, message.thread), ID_TEXT, textNotification(message, list, deviceName, reply = null).build())
    }

    @Synchronized
    override fun replyChanged(source: String, thread: String, request: SmsSendRequest, deviceName: String) {
        val list = shown["$source|$thread"] ?: return
        val last = list.lastOrNull() ?: return
        if (!allowed()) return
        notify(textTag(source, thread), ID_TEXT, textNotification(last, list, deviceName, reply = request).build())
    }

    @Synchronized
    override fun withdrawText(source: String?, thread: String?) {
        val keys = shown.keys.filter { k -> (source == null || k.startsWith("$source|")) && (thread == null || k.endsWith("|$thread")) }
        for (k in keys) {
            shown.remove(k)
            manager.cancel(textTag(k.substringBefore('|'), k.substringAfter('|')), ID_TEXT)
        }
        if (source != null && thread != null) manager.cancel(textTag(source, thread), ID_TEXT)
    }

    private fun textNotification(m: SmsMessage, list: List<SmsMessage>, deviceName: String, reply: SmsSendRequest?): NotificationCompat.Builder {
        val name = Texts.name(m.contactName, m.address)
        val person = Person.Builder().setName(name).setIcon(IconCompat.createWithBitmap(initialsBitmap(Texts.initials(m.contactName)))).setKey(m.address).build()
        val me = Person.Builder().setName("You").build()
        val style = NotificationCompat.MessagingStyle(me)
        for (x in list) style.addMessage(x.body.ifEmpty { if (x.attachments > 0u) "Attachment" else "" }, x.time.toLong(), if (x.direction == SmsDirection.INCOMING) person else null)
        if (reply != null && reply.state != SmsSendState.FAILED) style.addMessage(reply.body, reply.time.toLong(), null as Person?)
        val failed = reply?.state == SmsSendState.FAILED
        val b = NotificationCompat.Builder(app, CHANNEL_TEXTS)
            .setSmallIcon(R.drawable.ic_stat_hub)
            .setStyle(style)
            .setSubText(deviceName)
            .setCategory(NotificationCompat.CATEGORY_MESSAGE)
            .setShortcutInfo(null)
            .setContentIntent(PhoneIntents.openConversation(app, m.source, m.thread))
            .setDeleteIntent(PhoneActionReceiver.intent(app, PhoneActionReceiver.ACTION_TEXT_FORGET, m.source, m.thread, m.address, m.sim))
            .setAutoCancel(true)
            .addExtras(Bundle().apply { putBoolean(NotificationReader.EXTRA_PRESENTATION, true) })
        if (reply != null) b.setSilent(true) else b.setOnlyAlertOnce(false)
        if (failed) {
            b.setContentText("Not sent: ${Texts.failure(reply?.error, deviceName)}")
            b.addAction(
                NotificationCompat.Action.Builder(0, "Try again", PhoneActionReceiver.intent(app, PhoneActionReceiver.ACTION_TEXT_RETRY, m.source, m.thread, m.address, m.sim, body = reply?.body)).build(),
            )
        }
        val input = RemoteInput.Builder(PhoneActionReceiver.KEY_REPLY).setLabel("Reply to ${name.take(40)}").build()
        b.addAction(
            NotificationCompat.Action.Builder(0, "Reply", PhoneActionReceiver.intent(app, PhoneActionReceiver.ACTION_TEXT_REPLY, m.source, m.thread, m.address, m.sim, mutable = true))
                .addRemoteInput(input)
                .setAllowGeneratedReplies(false)
                .setSemanticAction(NotificationCompat.Action.SEMANTIC_ACTION_REPLY)
                .build(),
        )
        b.addAction(
            NotificationCompat.Action.Builder(0, "Mark as read", PhoneActionReceiver.intent(app, PhoneActionReceiver.ACTION_TEXT_READ, m.source, m.thread, m.address, m.sim))
                .setSemanticAction(NotificationCompat.Action.SEMANTIC_ACTION_MARK_AS_READ)
                .setShowsUserInterface(false)
                .build(),
        )
        return b
    }

    // ---- Calls ----

    @Synchronized
    override fun callsChanged(source: String, deviceName: String, calls: List<CallInfo>, ringing: Ringing?, silenced: Set<String>) {
        val tag = callTag(source)
        val ring = calls.firstOrNull { it.id == ringing?.callId && it.state == CallState.RINGING }
        val active = calls.firstOrNull { it.state == CallState.ACTIVE || it.state == CallState.DIALING || it.state == CallState.HELD }
        if (!allowed() || (ring == null && active == null)) {
            manager.cancel(tag, ID_CALL)
            return
        }
        // Android 12+ accepts CallStyle only with a full-screen intent (or from a foreground
        // service); where that is refused, the same actions go on a plain notification.
        val styled = runCatching { notify(tag, ID_CALL, callNotification(source, deviceName, ring, active, silenced, callStyle = canFullScreen())) }
        if (styled.isFailure) runCatching { notify(tag, ID_CALL, callNotification(source, deviceName, ring, active, silenced, callStyle = false)) }
    }

    private fun callNotification(source: String, deviceName: String, ring: CallInfo?, active: CallInfo?, silenced: Set<String>, callStyle: Boolean): Notification {
        val call = ring ?: active!!
        val who = CallWords.who(call.number, call.contactName)
        val person = Person.Builder().setName(who).setIcon(IconCompat.createWithBitmap(initialsBitmap(Texts.initials(call.contactName)))).setImportant(true).build()
        val open = PhoneIntents.openCall(app, source)
        fun act(label: String, id: String, a: CallAction) = NotificationCompat.Action.Builder(0, label, PhoneActionReceiver.callIntent(app, PhoneActionReceiver.ACTION_CALL, source, id, a)).build()
        val b: NotificationCompat.Builder
        if (ring != null) {
            val quiet = "$source|${ring.id}" in silenced
            b = NotificationCompat.Builder(app, if (quiet) CHANNEL_IN_CALL else CHANNEL_CALLS)
                .setContentTitle(who)
                .setContentText("Incoming call · $deviceName · Answer on phone")
                .setCategory(NotificationCompat.CATEGORY_CALL)
                .setOngoing(true)
                .setSilent(quiet)
                .setContentIntent(open)
            if (callStyle) {
                b.setStyle(
                    NotificationCompat.CallStyle.forIncomingCall(
                        person,
                        PhoneActionReceiver.callIntent(app, PhoneActionReceiver.ACTION_CALL, source, ring.id, CallAction.DECLINE),
                        PhoneActionReceiver.callIntent(app, PhoneActionReceiver.ACTION_CALL, source, ring.id, CallAction.ANSWER),
                    ),
                ).setFullScreenIntent(open, !quiet)
            } else {
                b.addAction(act("Decline", ring.id, CallAction.DECLINE)).addAction(act("Answer on phone", ring.id, CallAction.ANSWER))
            }
            if (!quiet) b.addAction(act("Silence", ring.id, CallAction.SILENCE))
        } else {
            val c = active!!
            b = NotificationCompat.Builder(app, CHANNEL_IN_CALL)
                .setContentTitle(who)
                .setContentText("On a call · $deviceName · sound on the phone")
                .setCategory(NotificationCompat.CATEGORY_CALL)
                .setOngoing(true)
                .setSilent(true)
                .setContentIntent(open)
            if (callStyle) {
                b.setStyle(NotificationCompat.CallStyle.forOngoingCall(person, PhoneActionReceiver.callIntent(app, PhoneActionReceiver.ACTION_CALL, source, c.id, CallAction.HANG_UP)))
                    .setFullScreenIntent(open, false)
            } else {
                b.addAction(act("Hang up", c.id, CallAction.HANG_UP))
            }
            c.connectedAt?.let { b.setWhen(it.toLong()).setUsesChronometer(true).setShowWhen(true) }
            val muted = c.muted == true
            b.addAction(act(if (muted) "Unmute" else "Mute", c.id, if (muted) CallAction.UNMUTE else CallAction.MUTE))
        }
        b.setSmallIcon(R.drawable.ic_stat_hub)
            .setSubText(deviceName)
            .addExtras(Bundle().apply { putBoolean(NotificationReader.EXTRA_PRESENTATION, true) })
        val n = b.build()
        // A ringing call rings until answered, declined or silenced.
        if (ring != null && "$source|${ring.id}" !in silenced) n.flags = n.flags or Notification.FLAG_INSISTENT
        return n
    }

    private fun canFullScreen(): Boolean =
        Build.VERSION.SDK_INT < 34 || app.getSystemService(NotificationManager::class.java).canUseFullScreenIntent()

    // ---- Helpers ----

    /** The person's initials on a round paper tile (a person glyph's place when there are none). */
    private fun initialsBitmap(initials: String?): Bitmap {
        val size = 96
        val bmp = Bitmap.createBitmap(size, size, Bitmap.Config.ARGB_8888)
        val canvas = Canvas(bmp)
        val p = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = 0xFFEDEBE7.toInt() }
        canvas.drawCircle(size / 2f, size / 2f, size / 2f, p)
        p.color = 0xFF57564F.toInt()
        if (initials != null) {
            p.textSize = if (initials.length > 1) 36f else 42f
            p.typeface = Typeface.create(Typeface.DEFAULT, Typeface.BOLD)
            p.textAlign = Paint.Align.CENTER
            canvas.drawText(initials, size / 2f, size / 2f - (p.descent() + p.ascent()) / 2f, p)
        } else {
            // A simple person: head and shoulders.
            canvas.drawCircle(size / 2f, size * 0.40f, size * 0.15f, p)
            canvas.drawArc(size * 0.24f, size * 0.60f, size * 0.76f, size * 1.05f, 180f, 180f, true, p)
        }
        return bmp
    }

    private fun notify(tag: String, id: Int, n: Notification) {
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
        const val CHANNEL_TEXTS = "texts"
        const val CHANNEL_CALLS = "calls"
        const val CHANNEL_IN_CALL = "in-call"
        const val ID_TEXT = 50
        const val ID_CALL = 51

        fun textTag(source: String, thread: String) = "text|${source.take(16)}|$thread"
        fun callTag(source: String) = "call|${source.take(16)}"

        fun createChannels(context: Context) {
            val nm = context.getSystemService(NotificationManager::class.java)
            nm.createNotificationChannel(
                NotificationChannel(CHANNEL_TEXTS, "Texts from your phone", NotificationManager.IMPORTANCE_HIGH).apply {
                    description = "A text that arrived on your phone, with Reply. Sending goes through the phone."
                },
            )
            nm.createNotificationChannel(
                NotificationChannel(CHANNEL_CALLS, "Calls from your phone", NotificationManager.IMPORTANCE_HIGH).apply {
                    description = "Your phone is ringing: answer it on the phone, decline or silence it from here."
                    setSound(
                        RingtoneManager.getDefaultUri(RingtoneManager.TYPE_RINGTONE),
                        AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_NOTIFICATION_RINGTONE).setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION).build(),
                    )
                },
            )
            nm.createNotificationChannel(
                NotificationChannel(CHANNEL_IN_CALL, "Calls in progress", NotificationManager.IMPORTANCE_LOW).apply {
                    description = "A call on your phone, with Mute and Hang up."
                    setShowBadge(false)
                },
            )
        }
    }
}

/** Pending intents that open the app at a conversation or at the call. */
object PhoneIntents {
    fun openConversation(context: Context, source: String, thread: String): PendingIntent = PendingIntent.getActivity(
        context, "conv|$source|$thread".hashCode(),
        Intent(context, MainActivity::class.java).setAction(MainActivity.ACTION_OPEN_DEVICE)
            .putExtra(MainActivity.EXTRA_DEVICE, source).putExtra(MainActivity.EXTRA_TAB, Paper.MESSAGES.code).putExtra(MainActivity.EXTRA_THREAD, thread)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP),
        PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
    )

    fun openCall(context: Context, source: String): PendingIntent = PendingIntent.getActivity(
        context, "call|$source".hashCode(),
        Intent(context, MainActivity::class.java).setAction(MainActivity.ACTION_OPEN_CALL).putExtra(MainActivity.EXTRA_DEVICE, source)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP),
        PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
    )
}

/** Reply, Mark as read and Try again on a text; Answer, Decline, Silence, Mute and Hang up on a call. Not exported. */
class PhoneActionReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val app = context.applicationContext as AxiHubApp
        val phone = app.phone
        val source = intent.getStringExtra(EXTRA_SOURCE).orEmpty()
        val thread = intent.getStringExtra(EXTRA_THREAD).orEmpty()
        val address = intent.getStringExtra(EXTRA_ADDRESS).orEmpty()
        val sim = intent.getIntExtra(EXTRA_SIM, -1).takeIf { it >= 0 }?.toUInt()
        when (intent.action) {
            ACTION_TEXT_REPLY -> {
                val text = RemoteInput.getResultsFromIntent(intent)?.getCharSequence(KEY_REPLY)?.toString()?.trim()
                if (!text.isNullOrEmpty()) phone.sendTextFromNotification(source, thread, address, text, sim)
            }
            ACTION_TEXT_RETRY -> intent.getStringExtra(EXTRA_BODY)?.let { phone.sendTextFromNotification(source, thread, address, it, sim) }
            ACTION_TEXT_READ -> phone.markRead(source, thread)
            ACTION_TEXT_FORGET -> app.phonePlatform.withdrawText(source, thread)
            ACTION_CALL -> {
                val call = intent.getStringExtra(EXTRA_CALL) ?: return
                val action = runCatching { CallAction.valueOf(intent.getStringExtra(EXTRA_ACTION).orEmpty()) }.getOrNull() ?: return
                phone.callAction(source, call, action)
            }
        }
    }

    companion object {
        const val ACTION_TEXT_REPLY = "dev.axihub.action.TEXT_REPLY"
        const val ACTION_TEXT_RETRY = "dev.axihub.action.TEXT_RETRY"
        const val ACTION_TEXT_READ = "dev.axihub.action.TEXT_READ"
        const val ACTION_TEXT_FORGET = "dev.axihub.action.TEXT_FORGET"
        const val ACTION_CALL = "dev.axihub.action.CALL"
        const val EXTRA_SOURCE = "source"
        const val EXTRA_THREAD = "thread"
        const val EXTRA_ADDRESS = "address"
        const val EXTRA_SIM = "sim"
        const val EXTRA_BODY = "body"
        const val EXTRA_CALL = "call"
        const val EXTRA_ACTION = "call_action"
        const val KEY_REPLY = "axihub_text_reply"

        fun intent(context: Context, action: String, source: String, thread: String, address: String, sim: UInt?, mutable: Boolean = false, body: String? = null): PendingIntent {
            val i = Intent(context, PhoneActionReceiver::class.java).setAction(action)
                .putExtra(EXTRA_SOURCE, source).putExtra(EXTRA_THREAD, thread).putExtra(EXTRA_ADDRESS, address).putExtra(EXTRA_SIM, sim?.toInt() ?: -1)
            if (body != null) i.putExtra(EXTRA_BODY, body)
            return PendingIntent.getBroadcast(
                context, "$action|$source|$thread".hashCode(), i,
                (if (mutable) PendingIntent.FLAG_MUTABLE else PendingIntent.FLAG_IMMUTABLE) or PendingIntent.FLAG_UPDATE_CURRENT,
            )
        }

        fun callIntent(context: Context, action: String, source: String, callId: String, callAction: CallAction): PendingIntent = PendingIntent.getBroadcast(
            context, "$action|$source|$callId|${callAction.name}".hashCode(),
            Intent(context, PhoneActionReceiver::class.java).setAction(action).putExtra(EXTRA_SOURCE, source).putExtra(EXTRA_CALL, callId).putExtra(EXTRA_ACTION, callAction.name),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
    }
}
