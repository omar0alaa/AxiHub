package dev.axihub.hub

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent

/**
 * Starts the hub after a reboot (with "Start at boot" on) and after the app was updated (an
 * update stops the running service, so the hub comes back if it was switched on). Both
 * broadcasts allow starting a foreground service from the background.
 *
 * Each arrival is recorded ([StartEvidence]): ColorOS and HarmonyOS hold these broadcasts back
 * from apps without auto launch, and setup uses their absence to tell the user so.
 */
class BootReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val now = System.currentTimeMillis()
        val prefs = AppPrefs(context)
        when (intent.action) {
            Intent.ACTION_BOOT_COMPLETED -> {
                prefs.startEvidence = prefs.startEvidence.copy(bootSeenAt = now)
                if (prefs.hubEnabled && prefs.startAtBoot) start(context)
            }
            Intent.ACTION_MY_PACKAGE_REPLACED -> {
                prefs.startEvidence = prefs.startEvidence.copy(replacedSeenAt = now)
                if (prefs.hubEnabled) start(context)
            }
            else -> return
        }
        HubWatchdog.ensureScheduled(context)
    }

    private fun start(context: Context) {
        runCatching { HubService.start(context) }
    }
}
