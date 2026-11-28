package dev.axihub.screen

/**
 * Turns what a keyboard does to a hidden text field into [ScreenInput.Text] events (pure).
 *
 * The viewer's keyboard types into an invisible field; the field is only a way to receive what
 * the soft keyboard (or a hardware keyboard) commits, never the truth about the other device's
 * text. Each change is compared with the committed text seen last, without the IME's
 * composition (the word being swiped or suggested is not sent until it is committed), and
 * becomes backspaces for what was removed and the text that was added. An IME that replaces a
 * committed word (autocorrect) thus sends backspaces over the old word and the new one. "\n"
 * travels alone, as the contract wants ("\n" alone is the Enter action).
 *
 * The field always starts with [sentinel], an invisible character, so a backspace with nothing
 * typed still changes the field (deleting the sentinel) and is seen. The cursor is assumed to stay
 * at the end of the field (the field is invisible, and the composable keeps it there). After a
 * line break, a broken sentinel, or once [maxLength] characters have piled up between words, the
 * field is reset to the sentinel.
 */
class TypingBuffer(val sentinel: String = SENTINEL, private val maxLength: Int = MAX_LENGTH) {
    /** The events to send, and whether the field must be set back to [committed] (the sentinel). */
    data class Update(val events: List<String>, val reset: Boolean)

    /** The committed text seen last, sentinel included. */
    var committed: String = sentinel
        private set

    /**
     * The field now holds [text], with the IME's composition at [compositionStart] until
     * [compositionEnd] (exclusive), or none.
     */
    fun update(text: String, compositionStart: Int? = null, compositionEnd: Int? = null): Update {
        val composing = compositionStart != null && compositionEnd != null && compositionEnd > compositionStart
        val raw = if (composing) {
            val s = compositionStart.coerceIn(0, text.length)
            text.removeRange(s, compositionEnd.coerceIn(s, text.length))
        } else {
            text
        }
        // A hardware keyboard's Enter may arrive as \r.
        val now = raw.replace("\r\n", "\n").replace('\r', '\n')
        val p = commonPrefix(committed, now)
        // One backspace per character as the other side counts them (a surrogate pair is one).
        val events = encode(committed.codePointCount(p, committed.length), now.substring(p))
        committed = now
        val reset = !now.startsWith(sentinel) ||
            (!composing && (now.endsWith('\n') || events.contains(ENTER) || (now.length > maxLength && now.last().isWhitespace())))
        if (reset) committed = sentinel
        return Update(events, reset)
    }

    companion object {
        /** A zero-width space: deletable, invisible, never a space an IME could turn into ". ". */
        const val SENTINEL = "​"
        const val MAX_LENGTH = 64
        const val ENTER = "\n"

        fun commonPrefix(a: String, b: String): Int {
            val n = minOf(a.length, b.length)
            var i = 0
            while (i < n && a[i] == b[i]) i++
            // Never split a surrogate pair.
            if (i in 1 until n && Character.isHighSurrogate(a[i - 1])) i--
            return i
        }

        /** [deletes] backspaces and [inserted], as contract `text` events with every "\n" on its own. */
        fun encode(deletes: Int, inserted: String): List<String> {
            val out = ArrayList<String>(2)
            val parts = inserted.split('\n')
            val first = TextEdit.BACKSPACE.repeat(deletes.coerceAtLeast(0)) + parts[0]
            if (first.isNotEmpty()) out += first
            for (part in parts.drop(1)) {
                out += ENTER
                if (part.isNotEmpty()) out += part
            }
            return out
        }
    }
}
