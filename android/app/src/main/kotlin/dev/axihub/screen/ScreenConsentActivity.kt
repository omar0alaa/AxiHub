package dev.axihub.screen

import android.Manifest
import android.app.Activity
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.media.projection.MediaProjectionConfig
import android.media.projection.MediaProjectionManager
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.result.contract.ActivityResultContracts
import androidx.core.content.ContextCompat
import androidx.lifecycle.lifecycleScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/**
 * Shows nothing itself: asks for the microphone permission when the viewer wants sound and it
 * is not granted yet, then opens the system's screen-capture prompt and reports the answer to
 * [ScreenSource]. On Android 14 and later the prompt is asked for the whole screen
 * (`MediaProjectionConfig.createConfigForDefaultDisplay`), so the "a single app" choice is not
 * offered: touches could not be placed on one app's window.
 *
 * It stays (invisible) until the capture service runs, because Android 14 lets a service of type
 * mediaProjection (and microphone) start only while the app is in the foreground.
 */
class ScreenConsentActivity : ComponentActivity() {
    private var sessionId: String = ""
    private var launched = false
    private var answered = false

    private val audioPermission = registerForActivityResult(ActivityResultContracts.RequestPermission()) { askForCapture() }

    private val capture = registerForActivityResult(ActivityResultContracts.StartActivityForResult()) { result ->
        answered = true
        val data = result.data
        if (result.resultCode == Activity.RESULT_OK && data != null) {
            val audio = ContextCompat.checkSelfPermission(this, Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED
            ScreenSource.consentAccepted(this, sessionId, result.resultCode, data, audio)
            // Leave once the service is up (the session moves on), or after a few seconds.
            lifecycleScope.launch {
                delay(FINISH_AFTER_MS)
                finish()
            }
        } else {
            ScreenSource.consentDeclined(this, sessionId, SourceSessionMachine.REASON_DECLINED)
            finish()
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        sessionId = intent.getStringExtra(EXTRA_SESSION).orEmpty()
        launched = savedInstanceState?.getBoolean(STATE_LAUNCHED) == true
        ScreenNotices.cancelRequest(this)
        val request = ScreenSource.pendingRequest(sessionId)
        if (request == null && !launched) {
            finish()
            return
        }
        // Close when the session no longer waits for this screen (answered elsewhere, timed out, stopped).
        lifecycleScope.launch {
            ScreenSource.session.collect { s ->
                val waiting = s != null && s.id == sessionId && (s.state == ScreenState.AWAITING_CONSENT || s.state == ScreenState.STARTING)
                if (!waiting) finish()
            }
        }
        if (launched) return // recreated while the prompt is open: its result comes to the new instance
        launched = true
        val wantsAudio = request?.audio == true
        if (wantsAudio && ContextCompat.checkSelfPermission(this, Manifest.permission.RECORD_AUDIO) != PackageManager.PERMISSION_GRANTED) {
            audioPermission.launch(Manifest.permission.RECORD_AUDIO)
        } else {
            askForCapture()
        }
    }

    private fun askForCapture() {
        val mpm = getSystemService(MediaProjectionManager::class.java)
        val intent = if (Build.VERSION.SDK_INT >= 34) {
            runCatching { mpm.createScreenCaptureIntent(MediaProjectionConfig.createConfigForDefaultDisplay()) }.getOrNull()
                ?: mpm.createScreenCaptureIntent()
        } else {
            mpm.createScreenCaptureIntent()
        }
        try {
            capture.launch(intent)
        } catch (e: Exception) {
            ScreenSource.consentDeclined(this, sessionId, "the screen-capture prompt could not open")
            finish()
        }
    }

    override fun onSaveInstanceState(outState: Bundle) {
        super.onSaveInstanceState(outState)
        outState.putBoolean(STATE_LAUNCHED, launched)
    }

    override fun onDestroy() {
        // Leaving before any answer (back pressed on a slow prompt) is not a decline: the request
        // notification is gone, so say no rather than leave the viewer waiting for a minute.
        if (isFinishing && launched && !answered && !isChangingConfigurations) {
            ScreenSource.consentDeclined(this, sessionId, SourceSessionMachine.REASON_DECLINED)
        }
        super.onDestroy()
    }

    companion object {
        private const val EXTRA_SESSION = "session"
        private const val STATE_LAUNCHED = "launched"
        private const val FINISH_AFTER_MS = 4_000L

        fun intent(context: Context, sessionId: String): Intent =
            Intent(context, ScreenConsentActivity::class.java)
                .putExtra(EXTRA_SESSION, sessionId)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)

        /**
         * Puts the request in front of the user: always as a notification (it names the device;
         * the system prompt does not), and straight away as the prompt when Android allows an
         * activity to start now (AxiHub on screen, or its accessibility service bound, which
         * exempts it from the background-start limits).
         */
        fun offer(context: Context, sessionId: String, peerName: String, request: ScreenRequest) {
            ScreenNotices.createChannels(context)
            ScreenNotices.showRequest(context, sessionId, peerName, request.control)
            if (ScreenSource.canStartActivity(context)) {
                runCatching { context.startActivity(intent(context, sessionId)) }
            }
        }
    }
}
