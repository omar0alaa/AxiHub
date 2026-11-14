package dev.axihub.sync

import android.Manifest
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.media.AudioAttributes
import android.media.AudioManager
import android.media.MediaPlayer
import android.media.RingtoneManager
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.VibrationEffect
import android.os.Vibrator
import android.os.VibratorManager
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat
import dev.axihub.R
import dev.axihub.ui.RingActivity
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/**
 * Rings this device for another one: the alarm sound on the alarm stream at full volume (alarms
 * play in silent and vibrate modes), vibration, and a full-screen stop control that shows over
 * the lock screen. Stops when the user stops it, when the asking device says so, or after
 * [MAX_MS]. The alarm volume is put back afterwards.
 */
class Ringer(context: Context) {
    private val app = context.applicationContext
    private val main = Handler(Looper.getMainLooper())
    private val _ringing = MutableStateFlow<String?>(null)

    /** The name of the device that asked, while ringing. */
    val ringing: StateFlow<String?> = _ringing.asStateFlow()

    private var player: MediaPlayer? = null
    private var savedVolume = -1
    /** Called when the ring ran out by itself (nobody stopped it), so the asking device can be told. */
    @Volatile var onTimeout: (() -> Unit)? = null

    private val timeout = Runnable {
        stop()
        onTimeout?.invoke()
    }

    @Synchronized
    fun start(fromName: String) {
        _ringing.value = fromName
        postNotification(fromName)
        if (player != null) return
        val audio = app.getSystemService(AudioManager::class.java)
        runCatching {
            savedVolume = audio.getStreamVolume(AudioManager.STREAM_ALARM)
            audio.setStreamVolume(AudioManager.STREAM_ALARM, audio.getStreamMaxVolume(AudioManager.STREAM_ALARM), 0)
        }
        val uri = RingtoneManager.getActualDefaultRingtoneUri(app, RingtoneManager.TYPE_ALARM)
            ?: RingtoneManager.getDefaultUri(RingtoneManager.TYPE_ALARM)
            ?: RingtoneManager.getDefaultUri(RingtoneManager.TYPE_RINGTONE)
        player = runCatching {
            MediaPlayer().apply {
                setAudioAttributes(
                    AudioAttributes.Builder()
                        .setUsage(AudioAttributes.USAGE_ALARM)
                        .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION)
                        .build(),
                )
                setDataSource(app, uri)
                isLooping = true
                prepare()
                start()
            }
        }.getOrNull()
        vibrator()?.vibrate(VibrationEffect.createWaveform(longArrayOf(0, 700, 500), 0))
        main.removeCallbacks(timeout)
        main.postDelayed(timeout, MAX_MS)
    }

    @Synchronized
    fun stop() {
        main.removeCallbacks(timeout)
        player?.let { runCatching { it.stop() }; it.release() }
        player = null
        vibrator()?.cancel()
        if (savedVolume >= 0) {
            runCatching { app.getSystemService(AudioManager::class.java).setStreamVolume(AudioManager.STREAM_ALARM, savedVolume, 0) }
            savedVolume = -1
        }
        NotificationManagerCompat.from(app).cancel(NOTIFICATION_ID)
        _ringing.value = null
    }

    private fun vibrator(): Vibrator? = if (Build.VERSION.SDK_INT >= 31) {
        app.getSystemService(VibratorManager::class.java)?.defaultVibrator
    } else {
        @Suppress("DEPRECATION")
        app.getSystemService(Vibrator::class.java)
    }

    private fun postNotification(fromName: String) {
        if (Build.VERSION.SDK_INT >= 33 &&
            ContextCompat.checkSelfPermission(app, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
        ) return
        val full = PendingIntent.getActivity(
            app, 30,
            Intent(app, RingActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_NO_USER_ACTION),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val b = NotificationCompat.Builder(app, CHANNEL)
            .setSmallIcon(R.drawable.ic_stat_hub)
            .setContentTitle("Ringing")
            .setContentText("$fromName asked this device to ring.")
            .setCategory(NotificationCompat.CATEGORY_ALARM)
            .setPriority(NotificationCompat.PRIORITY_MAX)
            .setOngoing(true)
            .setSilent(true)
            .setFullScreenIntent(full, true)
            .setContentIntent(full)
            .setVisibility(NotificationCompat.VISIBILITY_PUBLIC)
            .addAction(NotificationCompat.Action.Builder(0, "Stop", SyncActionReceiver.stopRingIntent(app)).build())
            .setTimeoutAfter(MAX_MS)
        runCatching { NotificationManagerCompat.from(app).notify(NOTIFICATION_ID, b.build()) }
    }

    companion object {
        const val CHANNEL = "ring"
        const val NOTIFICATION_ID = 30
        const val MAX_MS = 5 * 60_000L

        fun createChannel(context: Context) {
            val channel = NotificationChannel(CHANNEL, "Ring", NotificationManager.IMPORTANCE_HIGH).apply {
                description = "Another of your devices asks this one to ring so you can find it. The sound plays at alarm volume."
                setSound(null, null)
                enableVibration(false)
                lockscreenVisibility = android.app.Notification.VISIBILITY_PUBLIC
            }
            context.getSystemService(NotificationManager::class.java).createNotificationChannel(channel)
        }
    }
}
