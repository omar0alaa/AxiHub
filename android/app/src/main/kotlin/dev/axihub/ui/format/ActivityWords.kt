package dev.axihub.ui.format

import dev.axihub.core.ActivityEntry
import dev.axihub.sync.Transfers

/**
 * The core's activity record in sentences (spec/phase3.md 7.4), pure and tested: what happened
 * between this device and the others. [Sentence.lead] carries one `*bold*` part (a person, a
 * device, a file); never content (the core does not record any).
 */
object ActivityWords {
    enum class Glyph { DEVICE, CLIPBOARD, FILE, LINK, RING, MESSAGE, CALL, SCREEN }

    data class Sentence(val lead: String, val detail: String?, val glyph: Glyph, val problem: Boolean = false)

    fun sentence(e: ActivityEntry, device: String?, selfKind: String): Sentence {
        val d = e.detail
        val dev = device ?: "another device"
        val name = d["name"]?.takeIf { it.isNotBlank() } ?: d["contact_name"] ?: d["number"] ?: d["address"] ?: "someone"
        val sim = d["sim"]?.takeIf { it.isNotBlank() }?.let { "From SIM ${it.toIntOrNull()?.plus(1) ?: it}" }
        val seconds = d["seconds"]?.toLongOrNull()
        return when (e.kind) {
            "paired" -> Sentence("Paired with *$dev*", if (d["method"] == "token") "With a scanned code" else "By comparing codes", Glyph.DEVICE)
            "unpaired" -> Sentence("Unpaired *$dev*", null, Glyph.DEVICE)
            "connected" -> Sentence("*$dev* connected", null, Glyph.DEVICE)
            "disconnected" -> Sentence("*$dev* went away", seconds?.let { "After ${length(it)} connected" }, Glyph.DEVICE)
            "clipboard_sent" -> Sentence("Sent your copy to *$dev*", clip(d), Glyph.CLIPBOARD)
            "clipboard_received" -> Sentence("*$dev* sent its copy here", clip(d), Glyph.CLIPBOARD)
            "files_sent" -> Sentence("Sent ${files(d)} to $dev", d["bytes"]?.toLongOrNull()?.let { Transfers.size(it) }, Glyph.FILE)
            "files_received" -> Sentence("Received ${files(d)} from $dev", d["bytes"]?.toLongOrNull()?.let { Transfers.size(it) }, Glyph.FILE)
            "files_failed" -> Sentence("${files(d).replaceFirstChar { it.uppercase() }} with $dev didn't finish", null, Glyph.FILE, problem = true)
            "link_sent" -> Sentence("Sent a link to *$dev*", null, Glyph.LINK)
            "link_received" -> Sentence("*$dev* sent a link", null, Glyph.LINK)
            "ring_sent" -> Sentence("Rang *$dev*", null, Glyph.RING)
            "ring_received" -> Sentence("*$dev* rang this $selfKind", null, Glyph.RING)
            "sms_sent" -> Sentence("Texted *$name* through $dev", sim, Glyph.MESSAGE)
            "sms_failed" -> Sentence("A text to *$name* wasn't sent", "Through $dev", Glyph.MESSAGE, problem = true)
            "call_incoming" -> Sentence("*$name* called $dev", sim, Glyph.CALL)
            "call_missed" -> Sentence("Missed a call from *$name*", "It rang on $dev", Glyph.CALL, problem = true)
            "call_answered" -> Sentence("Answered *$name*", listOfNotNull(seconds?.let { length(it) }, "on $dev").joinToString(", "), Glyph.CALL)
            "call_outgoing" -> Sentence("Called *$name* through $dev", seconds?.let { length(it) }, Glyph.CALL)
            "screen_viewed" -> Sentence("Showed *$dev*'s screen", seconds?.let { "For ${length(it)}" }, Glyph.SCREEN)
            "screen_shared" -> Sentence("Shared this $selfKind's screen with *$dev*", seconds?.let { "For ${length(it)}" }, Glyph.SCREEN)
            else -> Sentence(e.kind.replace('_', ' ').replaceFirstChar { it.uppercase() } + (device?.let { " · *$it*" } ?: ""), null, Glyph.DEVICE)
        }
    }

    /** "6 minutes", "2 min 31 s", "1 h 5 min", "40 s". */
    fun length(seconds: Long): String {
        val s = seconds.coerceAtLeast(0)
        return when {
            s < 60 -> "$s s"
            s < 3600 -> if (s % 60 == 0L) "${s / 60} ${if (s / 60 == 1L) "minute" else "minutes"}" else "${s / 60} min ${s % 60} s"
            else -> "${s / 3600} h ${(s % 3600) / 60} min"
        }
    }

    private fun clip(d: Map<String, String>): String? {
        val size = d["size"]?.toLongOrNull()?.let { Transfers.size(it) }
        val kind = if (d["kind"] == "image") "An image" else "Text"
        return listOfNotNull(kind, size).joinToString(", ")
    }

    private fun files(d: Map<String, String>): String {
        val n = d["count"]?.toIntOrNull() ?: 1
        val first = d["first_name"]?.takeIf { it.isNotBlank() }
        return when {
            n == 1 && first != null -> "*$first*"
            first != null -> "*$n files*"
            else -> "*${if (n == 1) "a file" else "$n files"}*"
        }
    }
}
