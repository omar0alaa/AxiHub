package dev.axihub.ui.format

import dev.axihub.core.ConnectionState
import dev.axihub.core.DeviceStatus
import dev.axihub.core.DeviceType
import dev.axihub.core.NetworkKind
import dev.axihub.core.PairedDevice
import dev.axihub.core.PairingDirection
import dev.axihub.core.PairingMethod
import dev.axihub.core.PairingSession
import dev.axihub.core.PairingStage
import dev.axihub.core.PathKind
import dev.axihub.core.Platform
import java.util.Calendar
import java.util.Locale
import kotlin.math.roundToInt

/**
 * Every string the UI derives from data, as pure functions (English only for now). Mirrors
 * desktop/src/lib/format.ts so both apps say the same things.
 */
object Format {
    private val MONTHS = listOf("Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec")

    fun rtt(ms: Double): String = if (ms < 1.0) "under 1 ms" else "${ms.roundToInt()} ms"

    /** "1:43". Never negative. */
    fun countdown(ms: Long): String {
        val total = ((ms.coerceAtLeast(0) + 999) / 1000).toInt()
        return "${total / 60}:${(total % 60).toString().padStart(2, '0')}"
    }

    /** "just now", "4 min ago", "2 h ago", "yesterday", "3 days ago", then a date. */
    fun relative(time: Long, now: Long): String {
        val diff = now - time
        if (diff < 45_000) return "just now"
        val minutes = (diff / 60_000.0).roundToInt()
        if (minutes < 60) return "$minutes min ago"
        val hours = diff / 3_600_000
        if (hours < 24) return "$hours h ago"
        val days = diff / 86_400_000
        if (days == 1L) return "yesterday"
        if (days < 7) return "$days days ago"
        return date(time, now)
    }

    /** "12 Nov", or "12 Nov 2025" in another year. */
    fun date(time: Long, now: Long): String {
        val c = Calendar.getInstance().apply { timeInMillis = time }
        val year = Calendar.getInstance().apply { timeInMillis = now }.get(Calendar.YEAR)
        val base = "${c.get(Calendar.DAY_OF_MONTH)} ${MONTHS[c.get(Calendar.MONTH)]}"
        return if (c.get(Calendar.YEAR) == year) base else "$base ${c.get(Calendar.YEAR)}"
    }

    /** "14:05:09", local time. */
    fun clock(time: Long): String {
        val c = Calendar.getInstance().apply { timeInMillis = time }
        return String.format(Locale.ROOT, "%02d:%02d:%02d", c.get(Calendar.HOUR_OF_DAY), c.get(Calendar.MINUTE), c.get(Calendar.SECOND))
    }

    /** "14:05", local time. */
    fun hm(time: Long): String {
        val c = Calendar.getInstance().apply { timeInMillis = time }
        return String.format(Locale.ROOT, "%02d:%02d", c.get(Calendar.HOUR_OF_DAY), c.get(Calendar.MINUTE))
    }

    fun deviceType(type: DeviceType) = when (type) {
        DeviceType.PHONE -> "Phone"
        DeviceType.TABLET -> "Tablet"
        DeviceType.DESKTOP -> "Desktop"
        DeviceType.LAPTOP -> "Laptop"
    }

    fun platform(platform: Platform?): String? = when (platform) {
        Platform.ANDROID -> "Android"
        Platform.WINDOWS -> "Windows"
        Platform.LINUX -> "Linux"
        null -> null
    }

    /** "Phone · Android", or "Phone" before the platform is known. */
    fun kindLine(type: DeviceType, platform: Platform?): String =
        platform(platform)?.let { "${deviceType(type)} · $it" } ?: deviceType(type)

    fun state(state: ConnectionState) = when (state) {
        ConnectionState.ONLINE -> "Online"
        ConnectionState.CONNECTING -> "Connecting"
        ConnectionState.OFFLINE -> "Offline"
    }

    fun path(path: PathKind) = when (path) {
        PathKind.DIRECT -> "Direct"
        PathKind.RELAY -> "Relayed"
    }

    fun pathDetail(path: PathKind) = when (path) {
        PathKind.DIRECT -> "Straight to the device, on this network or across the internet."
        PathKind.RELAY -> "Through an encrypted relay. Still end-to-end encrypted, usually slower."
    }

    fun network(kind: NetworkKind?): String? = when (kind) {
        NetworkKind.WIFI -> "Wi-Fi"
        NetworkKind.ETHERNET -> "Ethernet"
        NetworkKind.CELLULAR -> "Mobile data"
        NetworkKind.NO_NETWORK -> "No network"
        null -> null
    }

    /** The line beside the big lamp on a device page. */
    fun connectionDetail(d: PairedDevice, now: Long): String = when (d.state) {
        ConnectionState.ONLINE -> listOfNotNull(d.path?.let(::path), d.rttMs?.let(::rtt)).joinToString(" · ").ifEmpty { "Connected" }
        ConnectionState.CONNECTING -> "Trying every route it might be reachable on"
        ConnectionState.OFFLINE -> d.lastSeen?.let { "Last seen ${relative(it.toLong(), now)}" } ?: "Never connected"
    }

    /** The short line under a device's name in the list or rail. */
    fun slotLine(d: PairedDevice, now: Long): String = when (d.state) {
        ConnectionState.ONLINE -> listOfNotNull(d.path?.let(::path), d.rttMs?.let(::rtt)).joinToString(" · ").ifEmpty { "Online" }
        ConnectionState.CONNECTING -> "Connecting…"
        ConnectionState.OFFLINE -> d.lastSeen?.let { "Offline · ${relative(it.toLong(), now)}" } ?: "Offline"
    }

    enum class BatteryLevel { FULL, OK, LOW, CRITICAL }

    data class BatteryView(val percent: Int, val level: BatteryLevel, val label: String)

    /** Null when the device reports no battery. */
    fun battery(status: DeviceStatus?): BatteryView? {
        val raw = status?.batteryPercent ?: return null
        val percent = raw.toInt().coerceIn(0, 100)
        val level = when {
            percent >= 95 -> BatteryLevel.FULL
            percent > 20 -> BatteryLevel.OK
            percent > 10 -> BatteryLevel.LOW
            else -> BatteryLevel.CRITICAL
        }
        val label = when (status.charging) {
            true -> if (percent >= 100) "Fully charged" else "Charging"
            false -> "On battery"
            null -> "Charging state unknown"
        }
        return BatteryView(percent, level, label)
    }

    /** 64 hex characters: eight groups of eight in full, or "3f9ac21e…77d0". */
    fun deviceId(id: String, full: Boolean = false): String =
        if (full) id.chunked(8).joinToString(" ") else if (id.length > 14) "${id.take(8)}…${id.takeLast(4)}" else id

    /** "123456" or "123 456" becomes "123 456". */
    fun pairingCode(code: String): String {
        val digits = code.filter { it.isDigit() }
        return if (digits.length == 6) "${digits.take(3)} ${digits.drop(3)}" else code
    }

    /** Title and text of the pairing question, for the in-app prompt and the notification. */
    fun pairingRequestText(s: PairingSession): Pair<String, String> {
        val peer = s.peer.name
        return if (s.code != null) {
            "Pair with $peer?" to "Code ${pairingCode(s.code!!)}. Accept only if $peer shows the same code."
        } else {
            "$peer wants to pair" to "$peer used this device's pairing code. Pair with it?"
        }
    }

    enum class StepState { DONE, CURRENT, TODO }

    data class Step(val label: String, val state: StepState)

    /**
     * The progress row of an outgoing session. Code pairing has a compare step; token pairing
     * skips it (the token already proves who is who). Empty once the session has failed.
     */
    fun pairingSteps(s: PairingSession): List<Step> {
        val all = buildList {
            add(listOf(PairingStage.CONNECTING) to "Reach the device")
            if (s.method == PairingMethod.CODE) add(listOf(PairingStage.AWAITING_CONFIRMATION) to "Compare codes")
            add(listOf(PairingStage.WAITING_FOR_PEER) to "Other device confirms")
            add(listOf(PairingStage.PAIRED) to "Paired")
        }
        if (s.stage in listOf(PairingStage.DECLINED, PairingStage.FAILED, PairingStage.EXPIRED, PairingStage.CANCELLED)) return emptyList()
        val current = all.indexOfFirst { s.stage in it.first }
        return all.mapIndexed { i, (_, label) ->
            val state = when {
                s.stage == PairingStage.PAIRED || i < current -> StepState.DONE
                i == current -> StepState.CURRENT
                else -> StepState.TODO
            }
            Step(label, state)
        }
    }

    /** Headline and explanation of how a session ended, or null while it runs. */
    fun pairingOutcome(s: PairingSession): Pair<String, String>? {
        val peer = s.peer.name
        return when (s.stage) {
            PairingStage.PAIRED -> "Paired with $peer" to "$peer is now part of your hub. It connects whenever both devices are on, on this network or away from it."
            PairingStage.DECLINED -> "Pairing was declined" to (s.error ?: if (s.direction == PairingDirection.OUTGOING) "You said the codes did not match, so nothing was paired." else "You declined, so nothing was paired.")
            PairingStage.FAILED -> "Pairing failed" to (s.error ?: "Nothing was paired.")
            PairingStage.EXPIRED -> "The request expired" to (s.error ?: "Nobody answered within 90 seconds. Nothing was paired.")
            PairingStage.CANCELLED -> "Pairing cancelled" to "Stopped on this device. Nothing was paired."
            else -> null
        }
    }
}
