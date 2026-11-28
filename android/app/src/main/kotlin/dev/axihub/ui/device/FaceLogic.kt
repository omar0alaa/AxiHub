package dev.axihub.ui.device

import dev.axihub.core.ClipboardContent
import dev.axihub.core.ClipboardKind
import dev.axihub.core.ConnectionState
import dev.axihub.core.NetworkKind
import dev.axihub.core.PairedDevice
import dev.axihub.core.PathKind
import dev.axihub.core.Transfer
import dev.axihub.core.TransferState
import dev.axihub.sync.Links
import dev.axihub.sync.SyncState
import dev.axihub.sync.Transfers
import java.util.Calendar
import java.util.Locale

/** The face's layout steps (DESIGN.md 4.2). */
enum class Density { XS, S, M, L }

/**
 * The density of a face from its glass size in dp. Portrait glass steps on its width
 * (64 / 150 / 300), landscape glass on its height (spec/android.md: 52 / 120 / 230).
 * [quiet]: small landscape glass (and the very smallest) uses one quieter 9 sp size, with no app
 * tiles (the band's `xs-landscape` step, spec/android.md section 3).
 */
data class FaceDensity(val step: Density, val portrait: Boolean) {
    val quiet: Boolean get() = step == Density.XS || (step == Density.S && !portrait)
}

/** How the device is reached, as its face says it (data from its status and path). */
sealed interface FaceLink {
    data object None : FaceLink
    data class Network(val label: String, val kind: NetworkKind) : FaceLink
    data class Relay(val latencyMs: Int?) : FaceLink
}

/** An unread item on a face: a notification (its app's tile), or a text ([initials]: a round avatar, spec/phase3.md 8.2). */
data class FaceNote(val appId: String, val appName: String, val title: String, val text: String, val icon: String?, val isText: Boolean = false, val initials: String? = null)

/** What plays on a device, as one quiet line (spec/phase3.md 8.1): never the artwork, never controls. */
data class FaceMedia(val title: String, val artist: String, val paused: Boolean)

enum class ClipKind { TEXT, LINK, IMAGE }

data class FaceClip(val kind: ClipKind, val short: String)

/** What the face is of: another device with a battery, a computer seen from here, or this device. */
enum class FaceRole { DEVICE, COMPUTER, SELF }

/**
 * Everything a face may show, and nothing else (DESIGN.md 4.1): battery, network or relay,
 * unread notifications, the last thing copied on it, and when it was last seen. Never a clock,
 * a wallpaper or app icons in a grid.
 */
data class FaceData(
    val role: FaceRole,
    /** "This phone", "This tablet": the self face's word. */
    val selfWord: String = "",
    val battery: Int? = null,
    val charging: Boolean = false,
    val link: FaceLink = FaceLink.None,
    val unread: List<FaceNote> = emptyList(),
    val clip: FaceClip? = null,
    /** "19:12", "Tue", "12 Nov": when an asleep device was last seen. */
    val asleepSince: String? = null,
    val media: FaceMedia? = null,
) {
    val low: Boolean get() = battery != null && battery <= 15
    val unreadCount: Int get() = unread.size
}

/** The face states (DESIGN.md 4.3) that an Android device can show. */
sealed interface FaceMode {
    data object Idle : FaceMode
    data object Connecting : FaceMode
    data object Asleep : FaceMode
    /** A file is being sent and this device can take it ([over]: it is the one being pointed at). */
    data class Drop(val over: Boolean = false) : FaceMode
    data class Refuse(val reason: String) : FaceMode
    data class Receiving(val progress: Float, val file: String) : FaceMode
    /** For 2.6 s after a transfer completes. [received]: this device was the receiver. */
    data class Sent(val file: String, val received: Boolean = false) : FaceMode
    data object Ringing : FaceMode
    /** Its phone line rings (spec/phase3.md 8.3): the handset, "Incoming call", the name. */
    data class Call(val name: String) : FaceMode
    /** A call in progress: the handset in green, the duration from [since], the name. */
    data class InCall(val name: String, val since: Long?) : FaceMode
    /** A screen request waiting for Allow on this device. */
    data object Consent : FaceMode
}

object FaceLogic {
    /** How long a face says "Sent" after a transfer completes. */
    const val SENT_MS = 2_600L

    /** The face's density from its glass in dp (rounded so it does not flicker mid-flight). */
    fun density(wDp: Float, hDp: Float): FaceDensity {
        val portrait = hDp > wDp * 1.15f
        val v = if (portrait) wDp else hDp
        // Landscape steps as the reference drawing (devices.js): 70 / 120 / 230.
        val steps = if (portrait) floatArrayOf(64f, 150f, 300f) else floatArrayOf(70f, 120f, 230f)
        val step = when {
            v < steps[0] -> Density.XS
            v < steps[1] -> Density.S
            v < steps[2] -> Density.M
            else -> Density.L
        }
        return FaceDensity(step, portrait)
    }

    /** The base size at which an XS face's battery ("64%") fits a glass [w] dp wide. */
    fun xsFit(w: Float, battery: Int): Float {
        val digits = battery.toString().length
        val ems = digits * 0.58f * 1.6f + 0.62f
        return ((w - 8f) / ems).coerceIn(6.5f, 11f)
    }

    /** Large faces scale their type with the glass, so a laptop's face is not a postage stamp. */
    fun largeBaseSp(wDp: Float, hDp: Float, portrait: Boolean): Float =
        (if (portrait) wDp / 20f else hDp / 17f).coerceIn(15f, 24f)

    // ---- Data ----

    fun forPaired(d: PairedDevice, ss: SyncState, now: Long): FaceData {
        val status = d.status?.takeIf { "status" !in d.disabledCapabilities }
        val battery = status?.batteryPercent?.toInt()?.coerceIn(0, 100)
        val link = when {
            d.path == PathKind.RELAY -> FaceLink.Relay(d.rttMs?.toInt())
            // The network's own name when the device reports it (docs/10 wifi_name), else its kind.
            status?.network != null && status.network != NetworkKind.NO_NETWORK -> FaceLink.Network(status.wifiName?.takeIf { it.isNotBlank() } ?: networkLabel(status.network!!), status.network!!)
            else -> FaceLink.None
        }
        val unread = ss.activeFor(d.id).map { FaceNote(it.appId, it.appName, it.title.ifBlank { it.appName }, it.text, it.icon) }
        val clip = ss.lastClipboard?.takeIf { it.origin == d.id }?.let(::clip)
        return FaceData(
            role = if (battery == null) FaceRole.COMPUTER else FaceRole.DEVICE,
            battery = battery,
            charging = status?.charging == true,
            link = link,
            unread = unread,
            clip = clip,
            asleepSince = d.lastSeen?.toLong()?.let { since(it, now) },
        )
    }

    /**
     * This device's own face. With its battery known (it is a phone or a tablet), the same glance
     * as any device: battery, network, its unread notifications, the last thing copied here, as
     * the Android prototype draws "This phone". Without it, the mark and "This phone".
     */
    fun forSelf(selfWord: String, ss: SyncState, selfId: String?, status: dev.axihub.core.DeviceStatus? = null): FaceData {
        val clip = ss.lastClipboard?.takeIf { it.origin.isEmpty() || it.origin == selfId }?.let(::clip)
        val battery = status?.batteryPercent?.toInt()?.coerceIn(0, 100)
            ?: return FaceData(role = FaceRole.SELF, selfWord = selfWord, clip = clip)
        val net = status.network?.takeIf { it != NetworkKind.NO_NETWORK }
        return FaceData(
            role = FaceRole.DEVICE,
            selfWord = selfWord,
            battery = battery,
            charging = status.charging == true,
            link = net?.let { FaceLink.Network(networkLabel(it), it) } ?: FaceLink.None,
            unread = selfId?.let { id -> ss.activeFor(id).map { FaceNote(it.appId, it.appName, it.title.ifBlank { it.appName }, it.text, it.icon) } }.orEmpty(),
            clip = clip,
        )
    }

    /**
     * Phase 3 on a face (spec/phase3.md 8): unread texts first, as round initials, counted with
     * the notifications ("4 new"); what plays, as one line.
     */
    fun withPhone(data: FaceData, ps: dev.axihub.sync.PhoneState, deviceId: String): FaceData {
        val texts = ps.unreadThreads(deviceId).map { t ->
            val name = dev.axihub.sync.Texts.threadName(t)
            FaceNote("sms", "Message", name, t.last.body, null, isText = true, initials = dev.axihub.sync.Texts.initials(t.contactName))
        }
        val playing = ps.sessionsOf(deviceId).firstOrNull()?.let {
            FaceMedia(it.title.ifBlank { it.appName }, it.artist, it.state != dev.axihub.core.MediaPlayback.PLAYING)
        }
        // The messaging app's and the dialler's notifications are covered by Messages and Calls.
        val hidden = dev.axihub.sync.Covered.hidden(ps.apps[deviceId])
        val others = if (hidden.isEmpty()) data.unread else data.unread.filter { it.appId !in hidden }
        return data.copy(unread = texts + others, media = playing)
    }

    /** A call on a device's line, before anything else on its face: ringing, or in progress. */
    fun callMode(ps: dev.axihub.sync.PhoneState, deviceId: String): FaceMode? {
        val calls = ps.callsOf(deviceId)
        calls.firstOrNull { it.state == dev.axihub.core.CallState.RINGING }?.let { return FaceMode.Call(dev.axihub.sync.CallWords.who(it.number, it.contactName)) }
        calls.firstOrNull { it.state != dev.axihub.core.CallState.RINGING }?.let { return FaceMode.InCall(dev.axihub.sync.CallWords.who(it.number, it.contactName), it.connectedAt?.toLong()) }
        return null
    }

    fun clip(c: ClipboardContent): FaceClip = when (c.kind) {
        ClipboardKind.IMAGE -> FaceClip(ClipKind.IMAGE, "Image · ${Transfers.size(c.size.toLong())}")
        ClipboardKind.TEXT -> {
            val text = c.text.orEmpty().trim()
            val url = Links.asUrl(text)
            FaceClip(if (url != null) ClipKind.LINK else ClipKind.TEXT, short(if (url != null) url.substringAfter("://") else text))
        }
    }

    /** The first line, at most 48 characters: a chip, not the content. */
    fun short(text: String, max: Int = 48): String {
        val line = text.lineSequence().firstOrNull { it.isNotBlank() }?.trim().orEmpty()
        return if (line.length <= max) line else line.take(max - 1).trimEnd() + "…"
    }

    /** A file name kept recognisable: "IMG_…175502.jpg". */
    fun shortFile(name: String, max: Int = 22): String {
        val n = name.substringAfterLast('/')
        if (n.length <= max) return n
        val dot = n.lastIndexOf('.').takeIf { it > 0 && n.length - it <= 6 } ?: n.length
        val ext = n.substring(dot)
        val stem = n.substring(0, dot)
        val keep = max - ext.length - 1
        val head = (keep + 1) / 2
        val tail = keep - head
        return stem.take(head) + "…" + stem.takeLast(tail) + ext
    }

    fun networkLabel(kind: NetworkKind): String = when (kind) {
        NetworkKind.WIFI -> "Wi-Fi"
        NetworkKind.ETHERNET -> "Ethernet"
        NetworkKind.CELLULAR -> "Mobile data"
        NetworkKind.NO_NETWORK -> "No network"
    }

    /** "19:12" today, "Tue" within a week, else "12 Nov". */
    fun since(time: Long, now: Long): String {
        val c = Calendar.getInstance().apply { timeInMillis = time }
        val n = Calendar.getInstance().apply { timeInMillis = now }
        val sameDay = c.get(Calendar.YEAR) == n.get(Calendar.YEAR) && c.get(Calendar.DAY_OF_YEAR) == n.get(Calendar.DAY_OF_YEAR)
        if (sameDay) return String.format(Locale.ROOT, "%02d:%02d", c.get(Calendar.HOUR_OF_DAY), c.get(Calendar.MINUTE))
        if (now - time < 6 * 86_400_000L) return listOf("Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat")[c.get(Calendar.DAY_OF_WEEK) - 1]
        val months = listOf("Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec")
        return "${c.get(Calendar.DAY_OF_MONTH)} ${months[c.get(Calendar.MONTH)]}"
    }

    // ---- Mode ----

    /**
     * The face's state, most urgent first: ringing, a transfer running, a transfer that just
     * completed ([sentFile], held for [SENT_MS] by the caller), then the connection.
     */
    fun mode(state: ConnectionState, hubRunning: Boolean, ringing: Boolean, running: Transfer?, sentFile: String?, sentReceived: Boolean = false): FaceMode = when {
        ringing -> FaceMode.Ringing
        running != null -> FaceMode.Receiving(Transfers.fraction(running), shortFile(Transfers.what(running)))
        sentFile != null -> FaceMode.Sent(shortFile(sentFile), sentReceived)
        !hubRunning || state == ConnectionState.OFFLINE -> FaceMode.Asleep
        state == ConnectionState.CONNECTING -> FaceMode.Connecting
        else -> FaceMode.Idle
    }

    /** The transfer a face shows: the newest one running with that device. */
    fun runningWith(ss: SyncState, peer: String): Transfer? =
        ss.transfersWith(peer).filter { it.state == TransferState.TRANSFERRING }.maxByOrNull { it.startedAt }

    // ---- Words for TalkBack (faces are merged into their object's node) ----

    fun describe(data: FaceData, mode: FaceMode): String {
        val parts = mutableListOf<String>()
        when (mode) {
            FaceMode.Ringing -> parts += "ringing"
            is FaceMode.Receiving -> parts += "receiving ${mode.file}, ${(mode.progress * 100).toInt()} percent"
            is FaceMode.Sent -> parts += if (mode.received) "received ${mode.file}" else "sent ${mode.file}"
            FaceMode.Asleep -> parts += "asleep" + (data.asleepSince?.let { " since $it" } ?: "")
            FaceMode.Connecting -> parts += "connecting"
            is FaceMode.Drop -> parts += "can receive"
            is FaceMode.Refuse -> parts += mode.reason.lowercase()
            is FaceMode.Call -> parts += "incoming call from ${mode.name}"
            is FaceMode.InCall -> parts += "on a call with ${mode.name}"
            FaceMode.Consent -> parts += "waiting for you to allow its screen"
            FaceMode.Idle -> Unit
        }
        if (data.battery != null) {
            parts += "battery ${data.battery} percent" + (if (mode == FaceMode.Asleep) " when last seen" else if (data.charging) ", charging" else "")
        }
        when (val l = data.link) {
            is FaceLink.Network -> if (mode != FaceMode.Asleep) parts += "on ${l.label}"
            is FaceLink.Relay -> if (mode != FaceMode.Asleep) parts += "through the relay"
            FaceLink.None -> Unit
        }
        if (data.unreadCount > 0) {
            parts += "${data.unreadCount} new" + when {
                data.unread.all { it.isText } -> if (data.unreadCount == 1) " text" else " texts"
                data.unread.none { it.isText } -> if (data.unreadCount == 1) " notification" else " notifications"
                else -> ""
            }
        }
        data.media?.let { parts += (if (it.paused) "paused: " else "playing ") + it.title }
        data.clip?.let {
            parts += "last copied " + when (it.kind) {
                ClipKind.LINK -> "a link"
                ClipKind.IMAGE -> "an image"
                ClipKind.TEXT -> "text"
            }
        }
        return parts.joinToString(", ").replaceFirstChar { it.uppercase() }
    }
}
