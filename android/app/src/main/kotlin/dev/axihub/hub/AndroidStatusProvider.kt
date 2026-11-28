package dev.axihub.hub

import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.os.BatteryManager
import dev.axihub.core.LocalStatus
import dev.axihub.core.NetworkKind
import dev.axihub.core.StatusProvider

/**
 * This device's battery, charging and network, for the `status` capability. The core calls it
 * every 15 s and after `statusChanged()`, which [HubService] calls from the battery and network
 * callbacks. Runs on a core thread; every call here is a cheap system query.
 */
class AndroidStatusProvider(context: Context) : StatusProvider {
    private val app = context.applicationContext

    override fun currentStatus(): LocalStatus {
        // The sticky battery broadcast carries level, scale and plug state in one read.
        val battery = app.registerReceiver(null, IntentFilter(Intent.ACTION_BATTERY_CHANGED))
        val percent = battery?.let { batteryPercent(it.getIntExtra(BatteryManager.EXTRA_LEVEL, -1), it.getIntExtra(BatteryManager.EXTRA_SCALE, -1)) }
            ?: app.getSystemService(BatteryManager::class.java)
                ?.getIntProperty(BatteryManager.BATTERY_PROPERTY_CAPACITY)
                ?.takeIf { it in 0..100 }
        val present = battery?.getBooleanExtra(BatteryManager.EXTRA_PRESENT, true) ?: true
        // "Charging" in the contract means "on external power": plugged in, even when full.
        val plugged = battery?.getIntExtra(BatteryManager.EXTRA_PLUGGED, -1)
        return LocalStatus(
            batteryPercent = if (present) percent?.toUByte() else null,
            charging = if (!present || plugged == null || plugged < 0) null else plugged != 0,
            network = networkKind(app),
            wifiName = wifiName(app),
        )
    }

    companion object {
        /**
         * The Wi-Fi network's name, only when Android hands it over. Android 10 and later give an
         * app the SSID only with precise location (and location on), which AxiHub does not ask
         * for: on those versions this is null and other devices show "Wi-Fi", never a guess.
         */
        @Suppress("DEPRECATION")
        fun wifiName(context: Context): String? {
            val wm = context.getSystemService(android.net.wifi.WifiManager::class.java) ?: return null
            val raw = runCatching { wm.connectionInfo?.ssid }.getOrNull() ?: return null
            return ssid(raw)
        }

        /** The name from WifiInfo's quoted SSID, or null for the placeholder Android gives without permission. */
        fun ssid(raw: String): String? {
            val s = raw.trim()
            if (s.isEmpty() || s == "<unknown ssid>" || s == "0x") return null
            return (if (s.length >= 2 && s.startsWith('"') && s.endsWith('"')) s.substring(1, s.length - 1) else s).takeIf { it.isNotBlank() }
        }

        fun batteryPercent(level: Int, scale: Int): Int? =
            if (level < 0 || scale <= 0) null else (level * 100 / scale).coerceIn(0, 100)

        fun networkKind(context: Context): NetworkKind? {
            val cm = context.getSystemService(ConnectivityManager::class.java) ?: return null
            val network = cm.activeNetwork ?: return NetworkKind.NO_NETWORK
            val caps = cm.getNetworkCapabilities(network) ?: return NetworkKind.NO_NETWORK
            return networkKind(
                wifi = caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI),
                ethernet = caps.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET),
                cellular = caps.hasTransport(NetworkCapabilities.TRANSPORT_CELLULAR),
            )
        }

        /** A VPN network also reports its underlying transport; anything else is unknown. */
        fun networkKind(wifi: Boolean, ethernet: Boolean, cellular: Boolean): NetworkKind? = when {
            wifi -> NetworkKind.WIFI
            ethernet -> NetworkKind.ETHERNET
            cellular -> NetworkKind.CELLULAR
            else -> null
        }
    }
}
