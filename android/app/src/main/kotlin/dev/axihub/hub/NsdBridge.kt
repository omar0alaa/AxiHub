package dev.axihub.hub

import android.content.Context
import android.net.nsd.NsdManager
import android.net.nsd.NsdServiceInfo
import android.os.Build
import java.net.Inet4Address
import java.net.Inet6Address
import java.net.InetAddress
import java.util.ArrayDeque

/**
 * The second discovery path on Android: the system's own mDNS (NsdManager) browses
 * `_axihub0._udp` and passes each device it resolves to the core's `add_nearby_hint`. The core's
 * own mDNS runs too; on the MatePad both paths found the PC (spike S2). Browse only: the core's
 * advertisement is what makes this device visible.
 */
class NsdBridge(
    context: Context,
    private val log: (String) -> Unit,
    private val onHint: (instance: String, userData: String, addrs: List<String>) -> Unit,
) {
    private val nsd = context.getSystemService(NsdManager::class.java)
    private val queue = ArrayDeque<NsdServiceInfo>()
    private var resolving = false
    private var listener: NsdManager.DiscoveryListener? = null

    @Synchronized
    fun start() {
        if (listener != null) return
        val l = object : NsdManager.DiscoveryListener {
            override fun onDiscoveryStarted(serviceType: String) = log("nsd: browsing $serviceType")
            override fun onDiscoveryStopped(serviceType: String) = log("nsd: stopped")
            override fun onStartDiscoveryFailed(serviceType: String, errorCode: Int) = log("nsd: start failed, error $errorCode")
            override fun onStopDiscoveryFailed(serviceType: String, errorCode: Int) = Unit
            override fun onServiceFound(info: NsdServiceInfo) = enqueue(info)
            override fun onServiceLost(info: NsdServiceInfo) = Unit
        }
        listener = l
        runCatching { nsd.discoverServices(SERVICE_TYPE, NsdManager.PROTOCOL_DNS_SD, l) }
            .onFailure { log("nsd: discoverServices failed: ${it.message}"); listener = null }
    }

    @Synchronized
    fun stop() {
        listener?.let { runCatching { nsd.stopServiceDiscovery(it) } }
        listener = null
        queue.clear()
    }

    /** Browsing again after a network change makes NsdManager report everything afresh. */
    fun restart() {
        stop()
        start()
    }

    @Synchronized
    private fun enqueue(info: NsdServiceInfo) {
        if (queue.any { it.serviceName == info.serviceName }) return
        queue.add(info)
        if (!resolving) next()
    }

    /** The classic resolveService allows one resolve at a time, so resolves are queued. */
    @Synchronized
    private fun next() {
        val info = queue.poll() ?: run { resolving = false; return }
        resolving = true
        @Suppress("DEPRECATION") // The replacement (registerServiceInfoCallback) needs API 34.
        nsd.resolveService(info, object : NsdManager.ResolveListener {
            override fun onResolveFailed(si: NsdServiceInfo, errorCode: Int) {
                log("nsd: could not resolve ${si.serviceName.take(12)} (error $errorCode)")
                next()
            }

            override fun onServiceResolved(si: NsdServiceInfo) {
                val userData = si.attributes["user-data"]?.decodeToString() ?: ""
                val addrs = hostAddresses(si).mapNotNull { formatAddress(it, si.port) }
                runCatching { onHint(si.serviceName, userData, addrs) }
                    .onFailure { log("nsd: hint for ${si.serviceName.take(12)} rejected: ${it.message}") }
                next()
            }
        })
    }

    private fun hostAddresses(si: NsdServiceInfo): List<InetAddress> =
        if (Build.VERSION.SDK_INT >= 34) {
            si.hostAddresses
        } else {
            @Suppress("DEPRECATION")
            listOfNotNull(si.host)
        }

    companion object {
        const val SERVICE_TYPE = "_axihub0._udp"

        /** "ip:port" as the core expects. Link-local IPv6 needs a scope the core cannot use. */
        fun formatAddress(address: InetAddress, port: Int): String? {
            val ip = address.hostAddress?.substringBefore('%') ?: return null
            return when (address) {
                is Inet4Address -> "$ip:$port"
                is Inet6Address -> if (address.isLinkLocalAddress) null else "[$ip]:$port"
                else -> null
            }
        }
    }
}
