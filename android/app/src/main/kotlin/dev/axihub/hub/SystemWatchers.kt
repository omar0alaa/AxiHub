package dev.axihub.hub

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.net.ConnectivityManager
import android.net.LinkProperties
import android.net.Network
import android.net.NetworkCapabilities
import android.os.BatteryManager
import androidx.core.content.ContextCompat
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/**
 * Watches the default network and reports each change once, debounced: Android reports a
 * burst of callbacks for one change. iroh cannot see network changes from native code on
 * Android, so every report becomes `network_changed()` (contract, platform commands).
 */
class NetworkWatcher(
    context: Context,
    private val scope: CoroutineScope,
    private val onChange: (reason: String) -> Unit,
) {
    private val cm = context.getSystemService(ConnectivityManager::class.java)
    private var callback: ConnectivityManager.NetworkCallback? = null
    private var pending: Job? = null
    @Volatile private var lastNetwork: Network? = null
    @Volatile private var lastAddresses: List<String> = emptyList()

    fun start() {
        if (callback != null) return
        val cb = object : ConnectivityManager.NetworkCallback() {
            override fun onAvailable(network: Network) {
                if (network != lastNetwork) changed("now on $network")
            }

            override fun onLost(network: Network) = changed("lost $network")

            override fun onLinkPropertiesChanged(network: Network, lp: LinkProperties) {
                val addrs = lp.linkAddresses.map { it.toString() }.sorted()
                if (addrs != lastAddresses) {
                    lastAddresses = addrs
                    changed("addresses of $network changed")
                }
            }

            override fun onCapabilitiesChanged(network: Network, caps: NetworkCapabilities) {
                // Fires for signal strength too; only a different default network matters.
                if (network != lastNetwork) changed("default network now $network")
            }
        }
        cm.registerDefaultNetworkCallback(cb)
        callback = cb
    }

    fun stop() {
        callback?.let { runCatching { cm.unregisterNetworkCallback(it) } }
        callback = null
        pending?.cancel()
    }

    private fun changed(reason: String) {
        pending?.cancel()
        pending = scope.launch {
            delay(DEBOUNCE_MS)
            lastNetwork = cm.activeNetwork
            onChange(reason)
        }
    }

    companion object {
        const val DEBOUNCE_MS = 1_000L
    }
}

/**
 * Reports battery level and power changes, so the core reads its status provider at once
 * instead of at its next 15 s poll. `ACTION_BATTERY_CHANGED` also fires for temperature and
 * voltage, so only a change of level or power source is passed on.
 */
class BatteryWatcher(
    private val context: Context,
    private val onChange: () -> Unit,
) {
    private var lastKey: Pair<Int, Int>? = null
    private val receiver = object : BroadcastReceiver() {
        override fun onReceive(c: Context, intent: Intent) {
            val key = when (intent.action) {
                Intent.ACTION_BATTERY_CHANGED -> intent.getIntExtra(BatteryManager.EXTRA_LEVEL, -1) to intent.getIntExtra(BatteryManager.EXTRA_PLUGGED, -1)
                else -> null
            }
            if (key != null && key == lastKey) return
            if (key != null) lastKey = key
            onChange()
        }
    }
    private var registered = false

    fun start() {
        if (registered) return
        val filter = IntentFilter().apply {
            addAction(Intent.ACTION_BATTERY_CHANGED)
            addAction(Intent.ACTION_POWER_CONNECTED)
            addAction(Intent.ACTION_POWER_DISCONNECTED)
        }
        ContextCompat.registerReceiver(context, receiver, filter, ContextCompat.RECEIVER_NOT_EXPORTED)
        registered = true
    }

    fun stop() {
        if (!registered) return
        runCatching { context.unregisterReceiver(receiver) }
        registered = false
    }
}
