package dev.axihub.hub

import android.content.Context
import androidx.core.content.edit

/**
 * What the Android shell itself remembers. The core keeps the device's own settings (name,
 * local-network-only, start at login); these are the shell's switches, which must be readable
 * before the core runs (for example by the boot receiver).
 */
interface LocalPrefs {
    /** The user wants the hub running. Off only after "Turn the hub off". */
    var hubEnabled: Boolean
    /** Start the hub after a reboot (mirrors the core's `start_at_login`). */
    var startAtBoot: Boolean
    /** The first-run setup was shown once. */
    var setupSeen: Boolean
    /** Brand-specific setup steps the user marked as done (they cannot be detected). */
    var stepsDone: Set<String>
    var lastFreeze: FreezeReport?
    /** The secret the clipboard worker checks (written to the handshake file); made on first use. */
    val workerToken: String
    /** The drawing the user chose per device id (a model id from ui.device.Models). */
    var drawings: Map<String, String>
    /** "system", "light" or "dark" (Settings > Appearance). */
    var theme: String
    /** Hand this device's notifications to the hub (Settings > Notifications). */
    var forwardNotifications: Boolean
    /** When the boot and update broadcasts last reached the app, and when the watchdog last ran (wall clock). */
    var startEvidence: StartEvidence

    // Phase 3: this device as a source. Each is off until the user switches it on (Settings).
    /** Settings > Messages and calls > Show texts on your devices. */
    var smsSource: Boolean
    /** Settings > Messages and calls > Let your devices take calls. */
    var callsSource: Boolean
    /** Settings > This phone's screen > Let your devices ask to see it. */
    var screenSource: Boolean
    /** Settings > Files on this phone > Let your devices browse this phone. */
    var storageSource: Boolean
    /** Where the first import of this phone's messages got to (see source.ImportCursor); empty before it started. */
    var smsImport: String
    /** When the user last looked at each phone's calls (device id to wall clock). */
    var callsSeenAt: Map<String, Long>
}

/**
 * Proof that the system lets AxiHub start by itself: when the boot and update broadcasts last
 * reached it, and when its watchdog job last ran. ColorOS and HarmonyOS hold these back from
 * apps without auto launch, and no API says so; their absence after a reboot or an update is
 * the only sign (see setup.AutoStart).
 */
data class StartEvidence(val bootSeenAt: Long = 0L, val replacedSeenAt: Long = 0L, val watchdogAt: Long = 0L)

class AppPrefs(context: Context) : LocalPrefs {
    private val prefs = context.applicationContext.getSharedPreferences("axihub", Context.MODE_PRIVATE)

    override var hubEnabled: Boolean
        get() = prefs.getBoolean("hub_enabled", true)
        set(v) = prefs.edit { putBoolean("hub_enabled", v) }

    override var startAtBoot: Boolean
        get() = prefs.getBoolean("start_at_boot", true)
        set(v) = prefs.edit { putBoolean("start_at_boot", v) }

    override var setupSeen: Boolean
        get() = prefs.getBoolean("setup_seen", false)
        set(v) = prefs.edit { putBoolean("setup_seen", v) }

    override var stepsDone: Set<String>
        get() = prefs.getStringSet("steps_done", emptySet())?.toSet() ?: emptySet()
        set(v) = prefs.edit { putStringSet("steps_done", v) }

    override var lastFreeze: FreezeReport?
        get() {
            val at = prefs.getLong("freeze_at", 0L)
            return if (at == 0L) null else FreezeReport(at, prefs.getLong("freeze_ms", 0L))
        }
        set(v) = prefs.edit {
            if (v == null) {
                remove("freeze_at"); remove("freeze_ms")
            } else {
                putLong("freeze_at", v.at); putLong("freeze_ms", v.durationMs)
            }
        }

    override val workerToken: String
        @Synchronized get() = prefs.getString("worker_token", null) ?: DeviceFiles.newToken().also { prefs.edit(commit = true) { putString("worker_token", it) } }

    override var drawings: Map<String, String>
        get() = prefs.getStringSet("drawings", emptySet()).orEmpty().mapNotNull { e -> e.split('=', limit = 2).takeIf { it.size == 2 }?.let { it[0] to it[1] } }.toMap()
        set(v) = prefs.edit { putStringSet("drawings", v.map { (k, m) -> "$k=$m" }.toSet()) }

    override var theme: String
        get() = prefs.getString("theme", "system") ?: "system"
        set(v) = prefs.edit { putString("theme", v) }

    override var forwardNotifications: Boolean
        get() = prefs.getBoolean("forward_notifications", true)
        set(v) = prefs.edit { putBoolean("forward_notifications", v) }

    override var startEvidence: StartEvidence
        get() = StartEvidence(prefs.getLong("boot_seen_at", 0L), prefs.getLong("replaced_seen_at", 0L), prefs.getLong("watchdog_at", 0L))
        // Committed at once: the receivers that write it may be the process's last act.
        set(v) = prefs.edit(commit = true) {
            putLong("boot_seen_at", v.bootSeenAt); putLong("replaced_seen_at", v.replacedSeenAt); putLong("watchdog_at", v.watchdogAt)
        }

    override var smsSource: Boolean
        get() = prefs.getBoolean("sms_source", false)
        set(v) = prefs.edit { putBoolean("sms_source", v) }

    override var callsSource: Boolean
        get() = prefs.getBoolean("calls_source", false)
        set(v) = prefs.edit { putBoolean("calls_source", v) }

    override var screenSource: Boolean
        get() = prefs.getBoolean("screen_source", false)
        set(v) = prefs.edit { putBoolean("screen_source", v) }

    override var storageSource: Boolean
        get() = prefs.getBoolean("storage_source", false)
        set(v) = prefs.edit { putBoolean("storage_source", v) }

    override var smsImport: String
        get() = prefs.getString("sms_import", "") ?: ""
        set(v) = prefs.edit { putString("sms_import", v) }

    override var callsSeenAt: Map<String, Long>
        get() = prefs.getStringSet("calls_seen_at", emptySet()).orEmpty().mapNotNull { e ->
            e.split('=', limit = 2).takeIf { it.size == 2 }?.let { p -> p[1].toLongOrNull()?.let { p[0] to it } }
        }.toMap()
        set(v) = prefs.edit { putStringSet("calls_seen_at", v.map { (k, t) -> "$k=$t" }.toSet()) }
}

/** For tests and previews. */
class MemoryPrefs : LocalPrefs {
    override var hubEnabled = true
    override var startAtBoot = true
    override var setupSeen = false
    override var stepsDone: Set<String> = emptySet()
    override var lastFreeze: FreezeReport? = null
    override val workerToken = "test-token-0123456789abcdef"
    override var drawings: Map<String, String> = emptyMap()
    override var theme = "system"
    override var forwardNotifications = true
    override var startEvidence = StartEvidence()
    override var smsSource = false
    override var callsSource = false
    override var screenSource = false
    override var storageSource = false
    override var smsImport = ""
    override var callsSeenAt: Map<String, Long> = emptyMap()
}
