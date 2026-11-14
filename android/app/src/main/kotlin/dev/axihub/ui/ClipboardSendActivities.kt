package dev.axihub.ui

import android.app.PendingIntent
import android.content.Intent
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.service.quicksettings.Tile
import android.service.quicksettings.TileService
import android.widget.Toast
import androidx.activity.ComponentActivity
import dev.axihub.AxiHubApp
import dev.axihub.sync.SyncController

/**
 * The quick-settings tile "Send clipboard": the manual path that works on every device with no
 * setup. A tap opens [ClipboardSendActivity] for a moment, because Android lets only the focused
 * app read the clipboard.
 */
class SendClipboardTile : TileService() {
    override fun onStartListening() {
        val app = application as AxiHubApp
        val s = app.sync.state.value
        qsTile?.apply {
            state = if (app.controller.state.value.running && (s.available || s.demo)) Tile.STATE_INACTIVE else Tile.STATE_UNAVAILABLE
            if (Build.VERSION.SDK_INT >= 29) subtitle = if (s.automaticClipboard) "Automatic is on" else "To your devices"
            updateTile()
        }
    }

    override fun onClick() {
        val intent = Intent(this, ClipboardSendActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        val go = {
            if (Build.VERSION.SDK_INT >= 34) {
                startActivityAndCollapse(PendingIntent.getActivity(this, 0, intent, PendingIntent.FLAG_IMMUTABLE))
            } else {
                @Suppress("DEPRECATION", "StartActivityAndCollapseDeprecated")
                startActivityAndCollapse(intent)
            }
        }
        if (isLocked) unlockAndRun { go() } else go()
    }
}

/**
 * Takes focus without showing anything, reads the clipboard, hands it to the hub and sends it
 * to every device, then closes. Sensitive content is not sent.
 */
class ClipboardSendActivity : ComponentActivity() {
    private var done = false
    private val main = Handler(Looper.getMainLooper())

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // If focus never comes (a system dialog on top), give up quietly.
        main.postDelayed({ if (!done) finish() }, 3000)
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (!hasFocus || done) return
        done = true
        Toast.makeText(this, send(), Toast.LENGTH_SHORT).show()
        finish()
    }

    private fun send(): String {
        val app = application as AxiHubApp
        val sync = app.sync
        val s = sync.state.value
        if (!app.controller.state.value.running) return "AxiHub is not running"
        if (!s.available && !s.demo) return "Sending the clipboard is not available yet on this device"
        val max = (s.clipboardSettings?.maxImageBytes ?: (10uL * 1024u * 1024u)).toLong()
        val clip = app.platform.clipboard.read(max) ?: return "The clipboard is empty (or holds something AxiHub cannot send)"
        if (clip.sensitive) {
            app.controller.log("clipboard (tile): ${SyncController.describe(clip.content)} marked sensitive, not sent")
            return "Not sent: the clipboard is marked sensitive"
        }
        sync.sendClipboard(null, clip.content, sensitive = false, via = "tile")
        return "Sending the clipboard to your devices"
    }

    override fun onDestroy() {
        main.removeCallbacksAndMessages(null)
        super.onDestroy()
    }
}
