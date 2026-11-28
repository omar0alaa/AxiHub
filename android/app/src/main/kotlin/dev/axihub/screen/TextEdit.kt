package dev.axihub.screen

/**
 * What typing [ScreenInput.Text] into a field does to its text (pure). The accessibility service
 * cannot type keys into other apps; it replaces the focused field's text (`ACTION_SET_TEXT`) and
 * moves the cursor (`ACTION_SET_SELECTION`), so the edit is computed here.
 */
object TextEdit {
    data class Result(val text: String, val cursor: Int)

    /** Deletes one character before the cursor (or the selection). */
    const val BACKSPACE = "\b"
    /** Alone, presses the field's Enter action instead of inserting a line break into single-line fields. */
    const val ENTER = "\n"

    /**
     * [current] with [typed] put in place of the selection [selStart]..[selEnd] (a cursor when
     * equal; -1 when the field reports none: the end). [showingHint]: the field shows its hint,
     * which is not its text. "\b" characters delete backwards.
     */
    fun apply(current: CharSequence?, selStart: Int, selEnd: Int, typed: String, showingHint: Boolean = false): Result {
        val text = if (showingHint || current == null) "" else current.toString()
        var a = if (selStart < 0) text.length else selStart.coerceIn(0, text.length)
        var b = if (selEnd < 0) a else selEnd.coerceIn(0, text.length)
        if (a > b) a = b.also { b = a }
        val sb = StringBuilder(text)
        sb.delete(a, b)
        var cursor = a
        // A backspace right away, with text selected, only removes the selection (done above).
        var selectionTakesBackspace = b > a
        for (part in typed.split(BACKSPACE).withIndex()) {
            if (part.index > 0) {
                if (selectionTakesBackspace) {
                    selectionTakesBackspace = false
                } else if (cursor > 0) {
                    // Do not split a surrogate pair.
                    val step = if (cursor >= 2 && Character.isLowSurrogate(sb[cursor - 1]) && Character.isHighSurrogate(sb[cursor - 2])) 2 else 1
                    sb.delete(cursor - step, cursor)
                    cursor -= step
                }
            }
            if (part.value.isNotEmpty()) selectionTakesBackspace = false
            sb.insert(cursor, part.value)
            cursor += part.value.length
        }
        return Result(sb.toString(), cursor)
    }
}

/**
 * What this session typed into the focused password field (pure).
 *
 * A password field reports masked text (bullets) or nothing, so its content cannot be read back
 * and edited like other fields; setting a field replaces all of it. To let a password be typed
 * a character at a time, the service keeps what it typed into that field here, applies each
 * `Text` (characters, "\b") to it and sets the whole result. It starts again from empty when the
 * focused field changes, when the field's reported length differs from what was typed (someone
 * typed or cleared it on the device), and when the session ends. Its content is never logged;
 * [toString] shows only the length.
 */
class SecretShadow {
    private var field: String? = null
    private val typed = StringBuilder()

    /** Characters held now. */
    val length get() = typed.length

    /**
     * The text the field [fieldKey] should hold after [input]. [reportedLength] is the length the
     * field reports (masked or not), or null when it reports nothing. Call [commit] once the
     * field took it.
     */
    fun next(fieldKey: String, reportedLength: Int?, input: String): String {
        sync(fieldKey, reportedLength)
        return TextEdit.apply(typed, -1, -1, input).text
    }

    /** The field [fieldKey] now holds [text]. */
    fun commit(fieldKey: String, text: String) {
        if (field != fieldKey) return
        wipe()
        typed.append(text)
    }

    /** Typing went to another (not secret) field: the password is no longer being typed. */
    fun focusSeen(fieldKey: String) {
        if (field != null && field != fieldKey) reset()
    }

    fun reset() {
        wipe()
        field = null
    }

    private fun sync(fieldKey: String, reportedLength: Int?) {
        if (field != fieldKey) {
            reset()
            field = fieldKey
        } else if (reportedLength != null && reportedLength != typed.length) {
            wipe()
        }
    }

    /** Overwrites the characters before dropping them. */
    private fun wipe() {
        for (i in typed.indices) typed.setCharAt(i, '\u0000')
        typed.setLength(0)
    }

    override fun toString() = "SecretShadow(${typed.length} chars)"
}
