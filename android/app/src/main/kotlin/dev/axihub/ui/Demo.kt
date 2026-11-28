package dev.axihub.ui

import dev.axihub.core.Capability
import dev.axihub.core.CapabilityRole
import dev.axihub.core.ConnectionState
import dev.axihub.core.DeviceStatus
import dev.axihub.core.DeviceType
import dev.axihub.core.NetworkKind
import dev.axihub.core.PairedDevice
import dev.axihub.core.PathKind
import dev.axihub.core.Platform
import dev.axihub.core.SelfInfo
import dev.axihub.core.Settings
import dev.axihub.hub.HubPhase
import dev.axihub.hub.HubState
import dev.axihub.sync.Caps

/**
 * The debug demo's synthetic desk (debug builds only, Settings > Developer): devices with
 * neutral names and made-up ids, so the screens can be reviewed without real devices. Phase 2
 * runs against the fake gateway; nothing is sent anywhere. The repository is public: no real
 * names, serials, ids or addresses here.
 */
object Demo {
    val PC = "d0".repeat(32)
    val PHONE = "d1".repeat(32)
    val TABLET = "d2".repeat(32)
    val LAPTOP = "d3".repeat(32)
    val SELF = "d9".repeat(32)

    private val all = Caps.PHASE2.map { Capability(it, listOf(CapabilityRole.SOURCE, CapabilityRole.SINK), 1u) } +
        Capability("status", listOf(CapabilityRole.SOURCE, CapabilityRole.SINK), 1u)

    /** A computer shows notifications but is not a source of them. */
    private val computer = all.map { if (it.id == Caps.NOTIFICATIONS) it.copy(roles = listOf(CapabilityRole.SINK)) else it }

    /** The drawings the demo devices stand as. */
    val drawings = mapOf(PC to "desktop-tower", LAPTOP to "thinkpad-x1")

    fun selfName(selfType: DeviceType) = if (selfType == DeviceType.TABLET) "MatePad tablet" else "Pixel phone"

    /** The other devices on the demo desk, seen from a phone or from a tablet. */
    fun devices(selfType: DeviceType, now: Long = System.currentTimeMillis()): List<PairedDevice> {
        fun d(id: String, name: String, type: DeviceType, platform: Platform, state: ConnectionState, battery: Int?, charging: Boolean?, net: NetworkKind?, rtt: Double?, lastSeen: Long?, caps: List<Capability>) =
            PairedDevice(
                id = id, name = name, deviceType = type, platform = platform, pairedAt = (now - 40L * 86_400_000).toULong(), state = state,
                path = if (state == ConnectionState.ONLINE) PathKind.DIRECT else null, rttMs = rtt, lastSeen = lastSeen?.toULong(),
                status = DeviceStatus(battery?.toUByte(), charging, net, (now - 60_000).toULong()),
                capabilities = caps, disabledCapabilities = emptyList(),
            )
        val pc = d(PC, "Study PC", DeviceType.DESKTOP, Platform.WINDOWS, ConnectionState.ONLINE, null, null, NetworkKind.ETHERNET, 12.0, now, computer)
        val phone = d(PHONE, "Pixel phone", DeviceType.PHONE, Platform.ANDROID, ConnectionState.ONLINE, 64, false, NetworkKind.WIFI, 21.0, now, all)
        val tablet = d(TABLET, "MatePad tablet", DeviceType.TABLET, Platform.ANDROID, ConnectionState.ONLINE, 88, true, NetworkKind.WIFI, 34.0, now, all)
        val laptop = d(LAPTOP, "Linux laptop", DeviceType.LAPTOP, Platform.LINUX, ConnectionState.OFFLINE, 31, false, NetworkKind.WIFI, null, now - 2 * 3_600_000L - 29 * 60_000L, computer)
        return if (selfType == DeviceType.TABLET) listOf(phone, pc, laptop) else listOf(pc, tablet, laptop)
    }

    /**
     * Turns the demo on or off for phase 2 ([sync]) and phase 3 ([phone]): synthetic texts, calls,
     * players and folders for the demo phone and PC. Pictures are drawn into [cacheDir].
     */
    fun set(on: Boolean, sync: dev.axihub.sync.SyncController, phone: dev.axihub.sync.PhoneController, selfId: String?, selfType: DeviceType, cacheDir: java.io.File) {
        sync.setDemo(on, selfId ?: SELF, devices(selfType))
        if (on) {
            val now = System.currentTimeMillis()
            phone.startDemo(PhoneSeed.devices(selfType, now)) { PhoneSeed.demoGateway(now, java.io.File(cacheDir, "demo")) }
        } else {
            phone.setDemo(null)
        }
    }

    /** The hub state the demo shows: the real one, with the synthetic devices and this device's demo name. */
    fun hub(real: HubState, selfType: DeviceType, now: Long = System.currentTimeMillis()): HubState {
        val name = selfName(selfType)
        val self = SelfInfo(real.self?.id ?: SELF, name, selfType, Platform.ANDROID, real.self?.appVersion ?: "", DeviceStatus(if (selfType == DeviceType.TABLET) 88u else 64u, selfType == DeviceType.TABLET, NetworkKind.WIFI, now.toULong()), all)
        return real.copy(
            phase = HubPhase.Running,
            self = self,
            // With phase 3: the phone is the line, the computers serve folders and play.
            paired = PhoneSeed.devices(selfType, now),
            settings = Settings(name, startAtLogin = true, localNetworkOnly = false),
        )
    }
}
