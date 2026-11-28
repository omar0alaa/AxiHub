package dev.axihub.ui.format

import dev.axihub.core.ConnectionState
import dev.axihub.core.DeviceType
import dev.axihub.core.PairedDevice
import dev.axihub.core.PathKind
import dev.axihub.core.Transfer
import dev.axihub.core.TransferDirection
import dev.axihub.core.TransferState
import dev.axihub.sync.Transfers
import dev.axihub.ui.device.FaceLogic

/**
 * The Tabletop's words, derived from data (pure, tested): "Asleep" for offline, "connected
 * directly", "via relay", "This phone". Never "adb", ports or keys outside Settings and the log.
 */
object Words {
    /** "This phone" or "This tablet". */
    fun selfWord(type: DeviceType): String = if (type == DeviceType.TABLET) "This tablet" else "This phone"

    fun kindWord(type: DeviceType): String = when (type) {
        DeviceType.PHONE -> "phone"
        DeviceType.TABLET -> "tablet"
        DeviceType.LAPTOP -> "laptop"
        DeviceType.DESKTOP -> "computer"
    }

    fun battery(d: PairedDevice): Int? = d.status?.takeIf { "status" !in d.disabledCapabilities }?.batteryPercent?.toInt()?.coerceIn(0, 100)

    private fun charging(d: PairedDevice) = d.status?.charging == true

    /** The state line under a device's name on its page: "64% · connected directly". */
    fun stateLine(d: PairedDevice, now: Long): String = when (d.state) {
        ConnectionState.OFFLINE -> asleepSince(d, now)
        ConnectionState.CONNECTING -> "Connecting"
        ConnectionState.ONLINE -> {
            val b = battery(d)?.let { "$it%" + if (charging(d)) " · charging" else "" } ?: "Awake"
            "$b · " + if (d.path == PathKind.RELAY) "via relay" else "connected directly"
        }
    }

    /** The state on a home card: "64%", "88%, charging", "Awake", "Asleep since 19:12", "· via relay". */
    fun cardState(d: PairedDevice, now: Long): String = when (d.state) {
        ConnectionState.OFFLINE -> asleepSince(d, now)
        ConnectionState.CONNECTING -> "Connecting"
        ConnectionState.ONLINE -> {
            val b = battery(d)?.let { "$it%" + if (charging(d)) ", charging" else "" } ?: "Awake"
            if (d.path == PathKind.RELAY) "$b · via relay" else b
        }
    }

    /** The short line on a tablet placard: "64%", "Awake", "Asleep". */
    fun placard(d: PairedDevice): String = when (d.state) {
        ConnectionState.OFFLINE -> "Asleep"
        ConnectionState.CONNECTING -> "Connecting"
        ConnectionState.ONLINE -> battery(d)?.let { "$it%" + if (charging(d)) " charging" else "" } ?: "Awake"
    }

    fun asleepSince(d: PairedDevice, now: Long): String =
        d.lastSeen?.let { "Asleep since ${FaceLogic.since(it.toLong(), now)}" } ?: "Asleep"

    /** "Directly on Wi-Fi · 12 ms", "Through the relay · 183 ms", or "Last seen today at 19:12". */
    fun connection(d: PairedDevice, now: Long): String = when (d.state) {
        ConnectionState.ONLINE -> {
            val how = if (d.path == PathKind.RELAY) "Through the relay" else "Directly"
            // The network's own name when the device reports it (docs/10 wifi_name); never a guess.
            val net = (d.status?.wifiName?.takeIf { it.isNotBlank() } ?: d.status?.network?.let { FaceLogic.networkLabel(it) })?.let { " on $it" }.orEmpty()
            "$how$net" + (d.rttMs?.let { " · ${Format.rtt(it)}" } ?: "")
        }
        ConnectionState.CONNECTING -> "Trying every route it might be reachable on"
        ConnectionState.OFFLINE -> d.lastSeen?.let { "Last seen ${lastSeen(it.toLong(), now)}" } ?: "Not seen since it was paired"
    }

    /**
     * What a device is: its model as it reports it, then its system ("Pixel 9 · Android"); without
     * a model, the drawing's name or its kind ([fallback]).
     */
    fun what(d: PairedDevice, fallback: String): String =
        listOfNotNull(d.model?.takeIf { it.isNotBlank() } ?: fallback, Format.platform(d.platform)).joinToString(" · ")

    /** "today at 19:12", "yesterday at 08:03", "on Tue at 21:00", "on 12 Nov". */
    fun lastSeen(time: Long, now: Long): String {
        val since = FaceLogic.since(time, now)
        val hm = Format.hm(time)
        return when {
            since.contains(':') -> "today at $hm"
            Format.relative(time, now) == "yesterday" -> "yesterday at $hm"
            since.length == 3 -> "on $since at $hm"
            else -> "on $since"
        }
    }

    /**
     * The finding line under "Your devices", built from state: who is awake, who is asleep, what
     * is being sent. "Everything is connected" when nothing stands out.
     */
    fun finding(devices: List<PairedDevice>, sending: Pair<String, String>?, hubRunning: Boolean, unreadHere: Int = 0, selfWordLower: String = "phone"): String {
        if (!hubRunning) return "AxiHub is not running on this $selfWordLower"
        if (devices.isEmpty()) return "Add your computer to begin"
        if (sending != null) return "Sending ${sending.first} to ${sending.second}"
        val awake = devices.filter { it.state == ConnectionState.ONLINE }
        val asleep = devices.filter { it.state == ConnectionState.OFFLINE }
        val parts = mutableListOf<String>()
        val computers = awake.filter { it.deviceType == DeviceType.DESKTOP || it.deviceType == DeviceType.LAPTOP }
        when {
            awake.isEmpty() -> parts += if (devices.size == 1) "${devices[0].name} is asleep" else "Your devices are asleep"
            asleep.isEmpty() && awake.size == devices.size && unreadHere == 0 -> return "Everything is connected"
            else -> parts += (computers.firstOrNull() ?: awake.first()).name + " is awake"
        }
        if (awake.isNotEmpty()) asleep.take(2).forEach { parts += "${it.name} is asleep" }
        if (unreadHere > 0) parts += "$unreadHere new on this $selfWordLower"
        return parts.joinToString(" · ")
    }

    /** "Sent 21:33 · 0.4 MB", "Received 20:40 · 6.8 MB", the progress, or why it failed. */
    fun transferLine(t: Transfer, peerName: String): String {
        val incoming = t.direction == TransferDirection.INCOMING
        val time = Format.hm(t.startedAt.toLong())
        return when (t.state) {
            TransferState.DONE -> "${if (incoming) "Received" else "Sent"} $time · ${Transfers.size(t.bytesTotal.toLong())}"
            TransferState.TRANSFERRING -> "${Transfers.progressLine(t)} · ${(Transfers.fraction(t) * 100).toInt()}%"
            TransferState.OFFERED -> if (incoming) "Waiting for you" else "Waiting for $peerName to accept"
            TransferState.FAILED -> {
                val at = (Transfers.fraction(t) * 100).toInt()
                (if (at in 1..99) "Stopped at $at%: " else "Stopped: ") + (t.error ?: "the transfer did not finish")
            }
            TransferState.CANCELLED -> "Cancelled $time"
            TransferState.DECLINED -> if (incoming) "You declined it" else "$peerName declined it"
        }
    }

    /** A one-time code in a notification ("Your code is 482 913"), as digits, or null. */
    fun oneTimeCode(title: String, text: String): String? {
        val all = "$title $text"
        val word = Regex("\\b(code|otp|passcode|verification|pin)\\b", RegexOption.IGNORE_CASE).find(all) ?: return null
        // Not part of a longer number or an amount ("240.00"); a full stop after it is fine.
        val digits = Regex("(?<!\\d)(?<!\\d[.,])(\\d{3}[ -]\\d{3}|\\d{4,8})(?!\\d)(?![.,]\\d)")
        // The number after the word wins ("card ending 2291 ... your code is 482 913").
        val m = digits.find(all, word.range.first) ?: digits.find(all) ?: return null
        return m.value.filter { it.isDigit() }
    }
}
