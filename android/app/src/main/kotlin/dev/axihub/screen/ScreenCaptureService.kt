package dev.axihub.screen

import android.app.Service
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.ServiceInfo
import android.media.projection.MediaProjectionManager
import android.os.Build
import android.os.IBinder
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat

/**
 * The foreground service a screen capture needs (type mediaProjection; plus microphone while
 * the device's sound is captured), with the "Screen is being viewed by <device>" notice and its
 * Stop action for the whole session.
 *
 * Order, as Android 14+ requires and earlier versions accept: the user accepts the system prompt
 * → the consent activity, still in the foreground, starts this service → `startForeground` with
 * the mediaProjection type → `getMediaProjection` with the prompt's result (once: the token is
 * single use) → the pipeline registers its callback and creates the one virtual display.
 *
 * It ends the session when the screen turns off (the lock screen), which Android 15 QPR1 and
 * later do by themselves too.
 */
class ScreenCaptureService : Service() {
    private var pipeline: CapturePipeline? = null
    private var sessionId: String? = null

    private val screenOff = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            sessionId?.let { ScreenSource.endedHere(context, it, SourceSessionMachine.REASON_LOCKED) }
        }
    }
    private var receiverRegistered = false

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val id = intent?.getStringExtra(EXTRA_SESSION)
        if (intent?.action != ACTION_START || id == null || pipeline != null) {
            // Restarted by the system after the process died: the consent is gone with it.
            if (pipeline == null) stopSelf()
            return START_NOT_STICKY
        }
        sessionId = id
        val peerName = intent.getStringExtra(EXTRA_PEER).orEmpty().ifBlank { "another device" }
        ScreenNotices.createChannels(this)
        val notice = ScreenNotices.session(this, peerName, id)
        var audio = ScreenSource.consentWantsAudio() && AudioCapture.unavailableReason(this) == null
        try {
            startInForeground(notice, audio)
        } catch (e: Exception) {
            if (!audio) return fail(id, "could not start the capture service: ${e.message}")
            // The microphone type was refused (Android 14+ checks eligibility): carry on without sound.
            audio = false
            try {
                startInForeground(notice, false)
            } catch (e2: Exception) {
                return fail(id, "could not start the capture service: ${e2.message}")
            }
        }
        val consent = ScreenSource.takeConsent() ?: return fail(id, "the screen-capture permission was already used")
        val projection = try {
            getSystemService(MediaProjectionManager::class.java).getMediaProjection(consent.first, consent.second)
        } catch (e: Exception) {
            null
        } ?: return fail(id, "the system gave no screen capture")
        if (!receiverRegistered) {
            ContextCompat.registerReceiver(this, screenOff, IntentFilter(Intent.ACTION_SCREEN_OFF), ContextCompat.RECEIVER_NOT_EXPORTED)
            receiverRegistered = true
        }
        val request = ScreenSource.pendingOrActiveRequest() ?: ScreenRequest()
        pipeline = CapturePipeline(this, projection, request, audio, ScreenSource.pipelineListener(id)).also {
            ScreenSource.pipeline = it
            it.start()
        }
        return START_NOT_STICKY
    }

    private fun startInForeground(notice: android.app.Notification, audio: Boolean) {
        var type = ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PROJECTION
        if (audio && Build.VERSION.SDK_INT >= 30) type = type or ServiceInfo.FOREGROUND_SERVICE_TYPE_MICROPHONE
        ServiceCompat.startForeground(this, ScreenNotices.ID_SESSION, notice, type)
    }

    private fun fail(id: String, reason: String): Int {
        ScreenSource.captureFailed(id, reason)
        stopSelf()
        return START_NOT_STICKY
    }

    override fun onDestroy() {
        if (receiverRegistered) runCatching { unregisterReceiver(screenOff) }
        receiverRegistered = false
        pipeline?.stop()
        if (ScreenSource.pipeline === pipeline) ScreenSource.pipeline = null
        pipeline = null
        super.onDestroy()
    }

    companion object {
        private const val ACTION_START = "dev.axihub.action.SCREEN_CAPTURE_START"
        private const val EXTRA_SESSION = "session"
        private const val EXTRA_PEER = "peer"

        /** From the consent activity, while it is in the foreground. */
        fun start(context: Context, sessionId: String, peerName: String) {
            val intent = Intent(context, ScreenCaptureService::class.java)
                .setAction(ACTION_START)
                .putExtra(EXTRA_SESSION, sessionId)
                .putExtra(EXTRA_PEER, peerName)
            try {
                ContextCompat.startForegroundService(context, intent)
            } catch (e: Exception) {
                ScreenSource.captureFailed(sessionId, "could not start the capture service: ${e.message}")
            }
        }

        fun stop(context: Context) {
            context.stopService(Intent(context, ScreenCaptureService::class.java))
        }
    }
}
