package dev.axihub.setup

import dev.axihub.hub.StartEvidence

/**
 * Whether the system lets AxiHub start by itself (after a restart, after an update). ColorOS
 * ("Auto launch") and HarmonyOS ("App launch") offer no API to read this setting; what the app
 * can observe is whether the broadcasts that should have started it arrived. A boot or an update
 * that the receiver never saw means the system held it back.
 */
enum class AutoStartState { CONFIRMED, BLOCKED, UNKNOWN }

data class AutoStartCheck(val state: AutoStartState, val reason: String? = null, val at: Long = 0L)

object AutoStart {
    /** BOOT_COMPLETED can come minutes after a boot on a busy phone; only judge after this. */
    const val BOOT_GRACE_MS = 5 * 60_000L

    /** MY_PACKAGE_REPLACED comes within seconds of an update; only judge after this. */
    const val UPDATE_GRACE_MS = 60_000L

    /**
     * [lastUpdateTime] and [firstInstallTime] from PackageInfo; [bootTime] = now - elapsedRealtime.
     * The newest event decides: whichever of the last boot and the last update happened later.
     */
    fun assess(e: StartEvidence, firstInstallTime: Long, lastUpdateTime: Long, bootTime: Long, now: Long): AutoStartCheck {
        val updated = lastUpdateTime > firstInstallTime + 1_000
        // Events the app could have seen: a boot after it was installed, an update.
        val bootRelevant = bootTime > firstInstallTime + 1_000 && now - bootTime > BOOT_GRACE_MS
        val updateRelevant = updated && now - lastUpdateTime > UPDATE_GRACE_MS
        val bootSeen = e.bootSeenAt >= bootTime
        val updateSeen = e.replacedSeenAt >= lastUpdateTime
        // The most recent relevant event wins.
        val events = buildList {
            if (bootRelevant) add(Triple(bootTime, bootSeen, "When this device restarted"))
            if (updateRelevant) add(Triple(lastUpdateTime, updateSeen, "When AxiHub was updated"))
        }
        val latest = events.maxByOrNull { it.first } ?: return when {
            updateSeen && updated -> AutoStartCheck(AutoStartState.CONFIRMED, at = e.replacedSeenAt)
            bootSeen -> AutoStartCheck(AutoStartState.CONFIRMED, at = e.bootSeenAt)
            else -> AutoStartCheck(AutoStartState.UNKNOWN)
        }
        return if (latest.second) {
            AutoStartCheck(AutoStartState.CONFIRMED, at = latest.first)
        } else {
            AutoStartCheck(
                AutoStartState.BLOCKED,
                "${latest.third}, the system did not let AxiHub start by itself, so your other devices could not reach it until you opened AxiHub.",
                latest.first,
            )
        }
    }
}
