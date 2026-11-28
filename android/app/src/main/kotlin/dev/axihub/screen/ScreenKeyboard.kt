package dev.axihub.screen

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.runtime.Composable
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.platform.SoftwareKeyboardController
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.unit.dp

/** Shows and hides the viewer's keyboard; see [ScreenKeyboard]. */
@Stable
class ScreenKeyboardState {
    internal val focus = FocusRequester()
    internal var controller: SoftwareKeyboardController? = null

    /** True while the hidden field has focus (keys typed go to the other device). */
    var active by mutableStateOf(false)
        internal set

    /** Takes the focus (a hardware keyboard now types to the other device) and shows the soft keyboard. */
    fun show() {
        runCatching { focus.requestFocus() }
        controller?.show()
    }

    fun hide() {
        controller?.hide()
        runCatching { focus.freeFocus() }
    }

    fun toggle() = if (active) hide() else show()
}

@Composable
fun rememberScreenKeyboardState(): ScreenKeyboardState = remember { ScreenKeyboardState() }

/**
 * Typing on the other device: an invisible field that receives what the soft keyboard (or a
 * hardware keyboard) commits and turns it into [ScreenInput.Text] events through
 * [TypingBuffer] (committed text only, never the word still being composed; corrections as
 * backspaces plus new text; "\b" and "\n" as the contract says). Place it anywhere (it takes
 * 1 dp and draws nothing) and call [ScreenKeyboardState.show], from [ScreenKeyboardButton] or
 * your own control. [privateInput] asks the keyboard not to suggest or learn (for passwords).
 */
@Composable
fun ScreenKeyboard(
    state: ScreenKeyboardState,
    onInput: (List<ScreenInput>) -> Unit,
    modifier: Modifier = Modifier,
    privateInput: Boolean = false,
) {
    val buffer = remember { TypingBuffer() }
    val send by rememberUpdatedState(onInput)
    var value by remember { mutableStateOf(atEnd(buffer.committed)) }
    val keyboardController = LocalSoftwareKeyboardController.current
    SideEffect { state.controller = keyboardController }
    BasicTextField(
        value = value,
        onValueChange = { v ->
            val update = buffer.update(v.text, v.composition?.start, v.composition?.end)
            if (update.events.isNotEmpty()) send(update.events.map { ScreenInput.Text(it) })
            value = when {
                update.reset -> atEnd(buffer.committed)
                // The cursor stays at the end: the buffer's diff assumes it.
                v.composition == null && v.selection != TextRange(v.text.length) -> v.copy(selection = TextRange(v.text.length))
                else -> v
            }
        },
        modifier = modifier
            .size(1.dp)
            .alpha(0f)
            .focusRequester(state.focus)
            .onFocusChanged { state.active = it.isFocused }
            .semantics { contentDescription = KEYBOARD_FIELD_DESCRIPTION },
        keyboardOptions = KeyboardOptions(
            keyboardType = if (privateInput) KeyboardType.Password else KeyboardType.Text,
            autoCorrectEnabled = !privateInput,
        ),
        singleLine = false,
    )
}

private fun atEnd(text: String) = TextFieldValue(text, TextRange(text.length))

/**
 * The hidden field's accessibility description. The control service never types into a field
 * of this app with it: on one device (the loopback lab) that would feed the typing back to itself.
 */
const val KEYBOARD_FIELD_DESCRIPTION = "Type on the shared screen"

/** A plain keyboard glyph that shows or hides the viewer's keyboard. */
@Composable
fun ScreenKeyboardButton(state: ScreenKeyboardState, modifier: Modifier = Modifier, tint: Color = Color.White) {
    Box(
        modifier
            .size(48.dp)
            .clip(CircleShape)
            .clickable { state.toggle() }
            .semantics { contentDescription = if (state.active) "Hide keyboard" else "Keyboard" },
        contentAlignment = Alignment.Center,
    ) {
        Canvas(Modifier.size(20.dp)) {
            val stroke = Stroke(width = 1.5.dp.toPx())
            val w = size.width
            val h = size.height
            drawRoundRect(tint, topLeft = Offset(0f, h * 0.2f), size = Size(w, h * 0.6f), cornerRadius = CornerRadius(2.dp.toPx()), style = stroke)
            val r = 1.dp.toPx()
            for (row in 0..1) for (col in 0..3) drawCircle(tint, r, Offset(w * (0.2f + col * 0.2f), h * (0.38f + row * 0.15f)))
            drawLine(tint, Offset(w * 0.3f, h * 0.67f), Offset(w * 0.7f, h * 0.67f), strokeWidth = stroke.width)
        }
    }
}
