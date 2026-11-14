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
}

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
}

/** For tests and previews. */
class MemoryPrefs : LocalPrefs {
    override var hubEnabled = true
    override var startAtBoot = true
    override var setupSeen = false
    override var stepsDone: Set<String> = emptySet()
    override var lastFreeze: FreezeReport? = null
    override val workerToken = "test-token-0123456789abcdef"
}
