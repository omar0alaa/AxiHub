package dev.axihub.sync

import dev.axihub.core.Capability
import dev.axihub.core.CapabilityRole
import dev.axihub.core.DeviceType
import dev.axihub.core.PairedDevice
import dev.axihub.core.Platform

/** Whether a phase 2 feature can be used with a device (mirrors desktop/src/lib/features.ts). */
sealed interface Availability {
    /** Usable, subject to the device being online. */
    data object Ready : Availability

    /** This device's hub does not implement it (it is not running, or it is a version without phase 2). */
    data object NoCore : Availability

    /** The other device does not offer it; [known] is false until it has said what it offers. */
    data class NoPeer(val known: Boolean) : Availability

    /** Switched off for that device by the user. */
    data object Off : Availability
}

/** The views inside a device page. */
enum class DeviceTab(val label: String) {
    OVERVIEW("Overview"),
    NOTIFICATIONS("Notifications"),
    FILES("Files"),
    DETAILS("Details"),
}

/**
 * Availability comes from the hub, never from which gateway is attached:
 * 1. this device's hub implements the capability (the gateway has phase 2 and `get_self` lists it);
 * 2. the other device offers it (from its last hello, kept while it is offline);
 * 3. it is not switched off for that device.
 * Being online is separate: history is readable offline, sending is not.
 *
 * In the debug demo the real core still lists only "status", so the demo pretends both sides
 * offer everything, with notifications coming only from Android devices.
 */
object Features {
    private val NEEDS: Map<String, Pair<List<CapabilityRole>, List<CapabilityRole>>> = mapOf(
        // This device shows other devices' notifications; the other device must be a source.
        Caps.NOTIFICATIONS to (listOf(CapabilityRole.SINK) to listOf(CapabilityRole.SOURCE)),
    )

    private fun offers(caps: List<Capability>, id: String, roles: List<CapabilityRole>): Boolean {
        val cap = caps.firstOrNull { it.id == id } ?: return false
        return roles.all { it in cap.roles }
    }

    fun selfSupports(sync: SyncState, selfCaps: List<Capability>?, id: String): Boolean {
        if (sync.demo) return true
        if (!sync.available || selfCaps == null) return false
        return offers(selfCaps, id, NEEDS[id]?.first.orEmpty())
    }

    fun availability(sync: SyncState, selfCaps: List<Capability>?, device: PairedDevice, id: String): Availability {
        if (!selfSupports(sync, selfCaps, id)) return Availability.NoCore
        if (sync.demo) {
            if (id == Caps.NOTIFICATIONS && !isAndroid(device)) return Availability.NoPeer(known = true)
            return if (id in device.disabledCapabilities) Availability.Off else Availability.Ready
        }
        if (device.capabilities.isEmpty()) return Availability.NoPeer(known = false)
        if (!offers(device.capabilities, id, NEEDS[id]?.second.orEmpty())) return Availability.NoPeer(known = true)
        if (id in device.disabledCapabilities) return Availability.Off
        return Availability.Ready
    }

    fun forDevice(sync: SyncState, selfCaps: List<Capability>?, device: PairedDevice): Map<String, Availability> =
        Caps.PHASE2.associateWith { availability(sync, selfCaps, device, it) }

    private fun usable(a: Availability?) = a == Availability.Ready || a == Availability.Off

    /** Overview and Details always; Notifications when the device is a source this one shows; Files when files or links work. */
    fun tabs(features: Map<String, Availability>): List<DeviceTab> = buildList {
        add(DeviceTab.OVERVIEW)
        if (usable(features[Caps.NOTIFICATIONS])) add(DeviceTab.NOTIFICATIONS)
        if (usable(features[Caps.FILES]) || usable(features[Caps.LINK])) add(DeviceTab.FILES)
        add(DeviceTab.DETAILS)
    }

    /** One line saying why a feature cannot be used, or null when it can. */
    fun unavailableReason(a: Availability, deviceName: String, what: String): String? = when (a) {
        Availability.Ready -> null
        Availability.NoCore -> "$what is not available yet on this device."
        is Availability.NoPeer -> if (a.known) {
            "$deviceName does not offer ${what.lowercase()}. Updating AxiHub there may add it."
        } else {
            "$deviceName says what it can do when it connects. Nothing has arrived yet."
        }
        Availability.Off -> "You switched ${what.lowercase()} off for $deviceName."
    }

    fun isAndroid(d: PairedDevice) =
        d.platform == Platform.ANDROID || (d.platform == null && (d.deviceType == DeviceType.PHONE || d.deviceType == DeviceType.TABLET))
}
