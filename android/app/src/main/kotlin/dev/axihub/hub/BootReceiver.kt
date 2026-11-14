package dev.axihub.hub

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent

/**
 * Starts the hub after a reboot, and again after the app was updated (an update stops the
 * running service). Both broadcasts allow starting a foreground service from the background.
 * Only when the user has the hub switched on and "Start at boot" set.
 */
class BootReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action != Intent.ACTION_BOOT_COMPLETED && intent.action != Intent.ACTION_MY_PACKAGE_REPLACED) return
        val prefs = AppPrefs(context)
        if (prefs.hubEnabled && prefs.startAtBoot) {
            HubService.start(context)
        }
    }
}
