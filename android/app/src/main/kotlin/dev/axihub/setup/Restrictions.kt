package dev.axihub.setup

import dev.axihub.hub.FreezeReport

/** Phone makers whose systems stop background apps beyond what Android does. */
enum class Brand(val systemName: String) {
    /** OPPO, OnePlus and realme: ColorOS (OxygenOS outside China). */
    COLOR_OS("ColorOS"),
    /** Huawei and Honor: HarmonyOS 4 or EMUI. */
    HUAWEI("HarmonyOS"),
    OTHER("Android");

    companion object {
        fun detect(manufacturer: String, brand: String): Brand {
            val m = "$manufacturer $brand".lowercase()
            return when {
                listOf("oppo", "oneplus", "realme").any { it in m } -> COLOR_OS
                listOf("huawei", "honor").any { it in m } -> HUAWEI
                else -> OTHER
            }
        }
    }
}

/** Where a setup button leads. Turned into an Intent by the UI, tried in order. */
sealed interface SettingsTarget {
    /** A vendor screen. These move between system versions, so each step lists several. */
    data class Component(val pkg: String, val cls: String) : SettingsTarget
    /** An intent action, optionally with this app's `package:` URI. */
    data class Action(val action: String, val withPackage: Boolean = false) : SettingsTarget
    /** This app's own page in system settings: always exists, the last resort. */
    data object AppDetails : SettingsTarget
}

/** One thing the user does in system settings. */
data class SetupStep(
    val id: String,
    val title: String,
    /** What to do, in the words the system uses. */
    val how: String,
    /** Why it matters, in one sentence. */
    val why: String,
    val targets: List<SettingsTarget>,
    val buttonLabel: String = "Open settings",
)

/** What the app can read about its own restrictions. */
data class SystemChecks(
    val sdkInt: Int,
    val brand: Brand,
    val notificationsAllowed: Boolean,
    val pairingChannelEnabled: Boolean,
    val batteryOptimizationExempt: Boolean,
    /** The user restricted this app's background activity (`ActivityManager.isBackgroundRestricted`). */
    val backgroundRestricted: Boolean,
)

enum class Severity { BLOCKING, WARNING }

/** A restriction the app detected. */
data class Issue(val id: String, val title: String, val detail: String, val severity: Severity)

object Restrictions {
    /** A freeze older than this is no longer reported on the home screen. */
    const val FREEZE_REPORT_WINDOW_MS = 24 * 60 * 60_000L

    /** Steps for this device's brand, after the general ones. None of these can be detected. */
    fun brandSteps(brand: Brand): List<SetupStep> = when (brand) {
        Brand.COLOR_OS -> listOf(
            SetupStep(
                id = "coloros_auto_launch",
                title = "Allow auto launch",
                how = "Find AxiHub in the list and switch it on. On some versions this is App info > Battery usage > Allow auto launch.",
                why = "Without it ColorOS keeps the hub from starting after a reboot or after it was stopped.",
                targets = listOf(
                    SettingsTarget.Action("com.oplus.battery.permission.startup.StartupAppListActivity"),
                    SettingsTarget.Component("com.oplus.battery", "com.oplus.startupapp.view.StartupAppListActivity"),
                    SettingsTarget.Component("com.coloros.safecenter", "com.coloros.safecenter.startupapp.StartupAppListActivity"),
                    SettingsTarget.Component("com.oplus.safecenter", "com.oplus.safecenter.startupapp.StartupAppListActivity"),
                    SettingsTarget.AppDetails,
                ),
                buttonLabel = "Open auto launch",
            ),
            SetupStep(
                id = "coloros_background",
                title = "Allow background activity",
                how = "App info > Battery usage: switch on Allow background activity (some versions call it Unrestricted).",
                why = "Without it ColorOS can pause AxiHub in the background, even while its notification is showing, and your other devices cannot reach this phone until you open it again.",
                targets = listOf(SettingsTarget.AppDetails),
                buttonLabel = "Open app info",
            ),
            SetupStep(
                id = "coloros_lock_recents",
                title = "Lock AxiHub in recent apps",
                how = "Open recent apps, then pull the AxiHub card down (or tap its menu) and choose Lock. A padlock appears on the card.",
                why = "A locked app is not cleared when you clear recent apps or when ColorOS tidies up memory.",
                targets = emptyList(),
            ),
        )
        Brand.HUAWEI -> listOf(
            SetupStep(
                id = "huawei_app_launch",
                title = "Set App launch to Manage manually",
                how = "Settings > Battery > App launch: find AxiHub and switch off Manage automatically. In the dialog, keep Auto-launch, Secondary launch and Run in background on, then OK.",
                why = "Automatic management stops background apps it judges idle, which includes a hub waiting for your devices.",
                targets = listOf(
                    SettingsTarget.Component("com.huawei.systemmanager", "com.huawei.systemmanager.appcontrol.activity.StartupAppControlActivity"),
                    SettingsTarget.Component("com.huawei.systemmanager", "com.huawei.systemmanager.startupmgr.ui.StartupNormalAppListActivity"),
                    SettingsTarget.AppDetails,
                ),
                buttonLabel = "Open App launch",
            ),
            SetupStep(
                id = "huawei_lock_recents",
                title = "Lock AxiHub in recent apps",
                how = "Open recent apps and pull the AxiHub card down until a padlock appears.",
                why = "A locked app is not cleared when you clear recent apps.",
                targets = emptyList(),
            ),
        )
        Brand.OTHER -> emptyList()
    }

    /**
     * What looks wrong right now, most serious first. [stepsDone] are brand steps the user
     * marked as done; brand steps not done count as warnings because they cannot be checked.
     */
    fun assess(checks: SystemChecks, stepsDone: Set<String>, lastFreeze: FreezeReport?, now: Long, autoStart: AutoStartCheck? = null): List<Issue> {
        val issues = mutableListOf<Issue>()
        val launchStep = autoLaunchStep(checks.brand)
        if (autoStart?.state == AutoStartState.BLOCKED) {
            // Seen, not guessed: a restart or an update that the app was not allowed to follow.
            issues += Issue(
                "auto_start_blocked",
                "AxiHub could not start by itself",
                autoStart.reason.orEmpty() + if (launchStep != null && launchStep.id in stepsDone) " You marked ${launchStep.title.lowercase()} as done; this clears after the next restart that AxiHub follows." else "",
                if (launchStep != null && launchStep.id in stepsDone) Severity.WARNING else Severity.BLOCKING,
            )
        }
        if (lastFreeze != null && now - lastFreeze.at < FREEZE_REPORT_WINDOW_MS) {
            issues += Issue(
                "frozen",
                "The system paused AxiHub",
                "For ${formatSeconds(lastFreeze.durationMs)} while this ${if (checks.brand == Brand.OTHER) "device" else "phone"} was awake, AxiHub did not run, so your other devices could not reach it. Finish the setup steps below.",
                Severity.BLOCKING,
            )
        }
        if (checks.backgroundRestricted) {
            issues += Issue(
                "background_restricted",
                "Background use is restricted",
                "Android stops AxiHub when it is not on screen. Remove the restriction in the app's battery settings.",
                Severity.BLOCKING,
            )
        }
        if (!checks.batteryOptimizationExempt) {
            issues += Issue(
                "battery_optimized",
                "Battery optimisation is on for AxiHub",
                "The system may stop the hub in the background, and your devices lose it.",
                Severity.BLOCKING,
            )
        }
        if (!checks.notificationsAllowed) {
            issues += Issue(
                "notifications_off",
                "Notifications are off",
                "Pairing requests cannot reach you while AxiHub is not on screen.",
                Severity.BLOCKING,
            )
        } else if (!checks.pairingChannelEnabled) {
            issues += Issue(
                "pairing_channel_off",
                "Pairing notifications are off",
                "Requests from your other devices cannot reach you while AxiHub is not on screen.",
                Severity.WARNING,
            )
        }
        // A start the app was seen to make by itself proves the auto-launch step.
        val proven = if (autoStart?.state == AutoStartState.CONFIRMED) setOfNotNull(launchStep?.id) else emptySet()
        val pending = brandSteps(checks.brand).filter { it.id !in stepsDone && it.id !in proven }
        if (pending.isNotEmpty()) {
            issues += Issue(
                "brand_steps",
                "${checks.brand.systemName} steps not confirmed",
                "${pending.size} ${if (pending.size == 1) "step" else "steps"} that ${checks.brand.systemName} needs and AxiHub cannot check: ${pending.joinToString(", ") { it.title.lowercase() }}.",
                Severity.WARNING,
            )
        }
        return issues.sortedBy { it.severity.ordinal }
    }

    /** The step that lets the app start by itself on this brand, if it has one. */
    fun autoLaunchStep(brand: Brand): SetupStep? = brandSteps(brand).firstOrNull { it.id == "coloros_auto_launch" || it.id == "huawei_app_launch" }

    /** True when something detected will stop the hub in the background. */
    fun looksRestricted(issues: List<Issue>) = issues.any { it.severity == Severity.BLOCKING }

    private fun formatSeconds(ms: Long): String {
        val s = ms / 1000
        return if (s < 120) "$s s" else "${s / 60} min"
    }
}
