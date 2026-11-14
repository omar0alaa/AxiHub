package dev.axihub.ui.format

import dev.axihub.core.DeviceType
import dev.axihub.core.Platform

/**
 * The feature areas a device page will hold, in roadmap order (docs/05-features.md, mirroring
 * desktop/src/lib/featureAreas.ts). Areas this app has built show on the device page once this
 * device's hub implements their capability; until then, and for areas not built, they are
 * listed as plain "not built yet" lines with no controls, so each has its place from the start.
 */
enum class FeatureArea(
    val title: String,
    val capability: String?,
    val phase: Int,
    val built: Boolean,
) {
    STATUS("Status", "status", 1, true),
    CLIPBOARD("Clipboard", "clipboard", 2, true),
    NOTIFICATIONS("Notifications", "notifications", 2, true),
    FILES("Files and links", "files", 2, true),
    SCREEN("Screen", null, 3, false),
    MEDIA("Media", null, 3, false),
    MESSAGES("Calls and messages", null, 4, false);

    data class Target(val type: DeviceType, val platform: Platform?)

    fun appliesTo(t: Target): Boolean = when (this) {
        NOTIFICATIONS -> isAndroid(t)
        MESSAGES -> t.type == DeviceType.PHONE
        else -> true
    }

    /** One line, phrased for the device the page is about, seen from this Android device. */
    fun summary(t: Target): String = when (this) {
        STATUS -> "Battery, charging and network, shared both ways."
        CLIPBOARD -> "Copy here, paste there, both ways."
        NOTIFICATIONS -> "Its notifications on your other devices, with reply and dismiss."
        FILES -> if (isAndroid(t)) "Send files and links, and browse its storage." else "Send files and links."
        SCREEN -> if (isComputer(t)) "View and control its screen from here." else "Mirror and control its screen from a computer."
        MEDIA -> "See what is playing and control it."
        MESSAGES -> "Read and send texts, answer calls on a computer."
    }

    companion object {
        private fun isAndroid(t: Target) =
            t.platform == Platform.ANDROID || (t.platform == null && (t.type == DeviceType.PHONE || t.type == DeviceType.TABLET))

        private fun isComputer(t: Target) = t.type == DeviceType.DESKTOP || t.type == DeviceType.LAPTOP

        /**
         * Areas still to come for a device: not built in this app, or built but not implemented by
         * this device's hub ([supported]: the capability ids it implements).
         */
        fun upcoming(t: Target, supported: Set<String> = setOf("status")): List<FeatureArea> =
            entries.filter { (!it.built || it.capability !in supported) && it.appliesTo(t) }.sortedBy { it.phase }

        private val DESCRIPTIONS = mapOf(
            "status" to ("Status" to "Share battery, charging and network state with this device, and receive its own."),
            "clipboard" to ("Clipboard" to "Copy on one device, paste on the other, both ways."),
            "notifications" to ("Notifications" to "Its notifications here, with reply and dismiss, and a history readable while it is off."),
            "files" to ("Files" to "Send files both ways. Received files go to Downloads/AxiHub."),
            "link" to ("Links" to "Send a link or a short text; it opens there or waits in a notification."),
            "ring" to ("Ring" to "Make it ring at full volume to find it, even when it is on silent."),
        )

        /** Title and description of a capability the other device offers. */
        fun describeCapability(id: String): Pair<String, String> =
            DESCRIPTIONS[id] ?: (id to "Offered by the other device. This version of AxiHub cannot use it yet.")
    }
}
