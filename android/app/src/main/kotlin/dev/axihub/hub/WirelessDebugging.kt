package dev.axihub.hub

import android.Manifest
import android.content.Context
import android.content.pm.PackageManager
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.provider.Settings

/**
 * Keeps wireless debugging on, so a computer running AxiHub can reach this device over adb
 * (for mirroring and for starting the clipboard worker) after Android switched it off, which
 * it does when the device leaves Wi-Fi.
 *
 * Works only once the computer has granted WRITE_SECURE_SETTINGS over adb
 * (`pm grant dev.axihub android.permission.WRITE_SECURE_SETTINGS`); without it this does
 * nothing. It sets the global setting `adb_wifi_enabled` to 1 when the device is on Wi-Fi and
 * the setting is 0, and logs what it did.
 */
object WirelessDebugging {
    const val SETTING = "adb_wifi_enabled"

    fun granted(context: Context): Boolean =
        context.checkSelfPermission(Manifest.permission.WRITE_SECURE_SETTINGS) == PackageManager.PERMISSION_GRANTED

    /** Call when the default network changes, and once at start. */
    fun ensureOn(context: Context, log: (String) -> Unit) {
        if (!granted(context)) return
        if (!onWifi(context)) return
        val current = runCatching { Settings.Global.getInt(context.contentResolver, SETTING, 0) }.getOrDefault(0)
        if (current == 1) return
        val done = runCatching { Settings.Global.putInt(context.contentResolver, SETTING, 1) }
        done.onSuccess { ok -> log(if (ok) "wireless debugging was off on Wi-Fi: switched it back on" else "could not switch wireless debugging on (the system refused)") }
            .onFailure { log("could not switch wireless debugging on: ${it.message}") }
    }

    private fun onWifi(context: Context): Boolean {
        val cm = context.getSystemService(ConnectivityManager::class.java) ?: return false
        val caps = cm.getNetworkCapabilities(cm.activeNetwork) ?: return false
        return caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI)
    }
}
