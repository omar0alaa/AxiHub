package dev.axihub.ui.components

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.setProgress
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import dev.axihub.ui.theme.Bricolage
import dev.axihub.ui.theme.LocalReducedMotion
import dev.axihub.ui.theme.Springs
import dev.axihub.ui.theme.Tt
import dev.axihub.ui.theme.TtIcons
import dev.axihub.ui.theme.motion
import androidx.compose.ui.semantics.ProgressBarRangeInfo

/**
 * A person (spec/phase3.md 9): a circle on paper-3 with their initials (650, ink-2), or a person
 * glyph when the phone has no name for them. The initials fit the circle at any size: two letters
 * shrink before they clip, and below 22 dp only the first is kept.
 */
@Composable
fun Avatar(initials: String?, size: Dp, modifier: Modifier = Modifier, ground: Color = Tt.colors.paper3, ink: Color = Tt.colors.ink2) {
    Box(modifier.size(size).clip(CircleShape).background(ground).clearAndSetSemantics { }, contentAlignment = Alignment.Center) {
        if (initials.isNullOrEmpty()) {
            Icon(TtIcons.Person, null, tint = ink.copy(alpha = 0.8f), modifier = Modifier.size(size * 0.5f))
        } else {
            val text = if (size < 22.dp) initials.take(1) else initials.take(2)
            // Sized to the circle, not the font scale: two letters take 36% of it, one 42%.
            val fontSize = with(LocalDensity.current) { (size * if (text.length > 1) 0.36f else 0.42f).toSp() }
            Text(text, style = TextStyle(fontFamily = Bricolage.family(650, 14f), fontWeight = FontWeight(650), fontSize = fontSize, color = ink, lineHeight = 1.em, letterSpacing = 0.02.em), maxLines = 1, softWrap = false)
        }
    }
}

/** A count after a label: a pill in the accent, tabular figures (the switcher's, the conversation list's). */
@Composable
fun CountPill(count: Int, modifier: Modifier = Modifier, height: Dp = 22.dp) {
    val c = Tt.colors
    Box(
        modifier.heightIn(min = height).widthIn(min = height).clip(Tt.pill).background(c.accent).padding(horizontal = 6.dp),
        contentAlignment = Alignment.Center,
    ) {
        Text(if (count > 99) "99+" else "$count", style = Tt.type.metaStrong.copy(fontWeight = FontWeight(700), fontFeatureSettings = "tnum"), color = c.onAccent, maxLines = 1)
    }
}

/**
 * The paper switcher (spec/phase3.md 1.2, the tablet's app bar): a segmented control whose
 * options carry a count when something is new; the chosen one is paper with a 1 dp shadow that
 * slides there (snappy). A tab row for TalkBack.
 */
@Composable
fun <T> PaperSwitcher(options: List<T>, selected: T, label: (T) -> String, count: (T) -> Int, onSelect: (T) -> Unit, modifier: Modifier = Modifier) {
    val c = Tt.colors
    val index = options.indexOf(selected).coerceAtLeast(0)
    val pos by animateFloatAsState(index.toFloat(), motion(Springs.snappy()), label = "paper-thumb")
    Layout(
        modifier = modifier.clip(Tt.pill).background(c.paper3).padding(4.dp).selectableGroup(),
        content = {
            Box(Modifier.shadow(1.dp, Tt.pill).background(c.paper, Tt.pill))
            options.forEachIndexed { i, o ->
                val on = i == index
                val n = count(o)
                Row(
                    Modifier
                        .clip(Tt.pill)
                        .selectable(on, role = Role.Tab, onClick = { onSelect(o) })
                        .semantics { contentDescription = label(o) + if (n > 0) ", $n new" else "" }
                        .padding(horizontal = 18.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.Center,
                ) {
                    Text(label(o), style = Tt.type.bodyStrong, color = if (on) c.ink else c.ink2, maxLines = 1)
                    if (n > 0) {
                        Spacer(Modifier.width(8.dp))
                        CountPill(n)
                    }
                }
            }
        },
    ) { measurables, constraints ->
        val h = 40.dp.roundToPx()
        val items = measurables.drop(1).map { it.measure(Constraints(minHeight = h, maxHeight = h)) }
        val widths = items.map { it.width }
        val x = widths.runningFold(0) { a, w -> a + w }
        // The thumb glides between the option it leaves and the one it reaches.
        val lo = pos.toInt().coerceIn(0, widths.lastIndex)
        val hi = (lo + 1).coerceAtMost(widths.lastIndex)
        val f = pos - lo
        val tx = x[lo] + (x[hi] - x[lo]) * f
        val tw = widths[lo] + (widths[hi] - widths[lo]) * f
        val thumb = measurables[0].measure(Constraints.fixed(tw.toInt().coerceAtLeast(1), h))
        layout(x.last(), h) {
            thumb.place(tx.toInt(), 0)
            items.forEachIndexed { i, p -> p.place(x[i], 0) }
        }
    }
}

/**
 * The slider (spec/phase3.md 4.1, 4.4 and 9): a 32 dp hit area, a 4 dp paper-3 track, the
 * played part in [fill], a 16 dp paper knob always shown (no hover on touch). Dragging reports
 * through [onChange] and commits with [onCommit] when the finger lifts. [enabled] false: the bar
 * without a knob, not adjustable.
 */
@Composable
fun TtSlider(
    value: Float,
    onCommit: (Float) -> Unit,
    label: String,
    valueText: String,
    modifier: Modifier = Modifier,
    fill: Color = Tt.colors.accent,
    enabled: Boolean = true,
    onChange: (Float) -> Unit = {},
) {
    val c = Tt.colors
    var dragging by remember { mutableStateOf(false) }
    var dragValue by remember { mutableFloatStateOf(value) }
    val shown = (if (dragging) dragValue else value).coerceIn(0f, 1f)
    BoxWithConstraints(
        modifier
            .fillMaxWidth()
            .height(32.dp)
            .semantics {
                contentDescription = label
                stateDescription = valueText
                progressBarRangeInfo = ProgressBarRangeInfo(shown, 0f..1f)
                if (enabled) setProgress { v -> onCommit(v.coerceIn(0f, 1f)); true }
            }
            .then(
                if (!enabled) Modifier else Modifier
                    .pointerInput(Unit) {
                        detectTapGestures { o -> onCommit((o.x / size.width).coerceIn(0f, 1f)) }
                    }
                    .pointerInput(Unit) {
                        detectDragGestures(
                            onDragStart = { o -> dragging = true; dragValue = (o.x / size.width).coerceIn(0f, 1f); onChange(dragValue) },
                            onDragEnd = { dragging = false; onCommit(dragValue) },
                            onDragCancel = { dragging = false },
                        ) { change, _ -> dragValue = (change.position.x / size.width).coerceIn(0f, 1f); onChange(dragValue) }
                    },
            ),
        contentAlignment = Alignment.CenterStart,
    ) {
        val knob = 16.dp
        Canvas(Modifier.fillMaxWidth().height(4.dp)) {
            val r = CornerRadius(2.dp.toPx())
            drawRoundRect(c.paper3, cornerRadius = r)
            drawRoundRect(fill, size = Size(size.width * shown, size.height), cornerRadius = r)
        }
        if (enabled) {
            val x = (maxWidth - knob) * shown
            Box(
                Modifier.offset(x = x).size(knob).shadow(2.dp, CircleShape).clip(CircleShape).background(c.paper).border(1.dp, c.ink3.copy(alpha = 0.35f), CircleShape),
            )
        }
    }
}

/** A sunk round key: the phone's buttons in the screen viewer, the dial pad. Press scales to .92; disabled is 45%. */
@Composable
fun RoundKey(
    label: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    size: Dp = 64.dp,
    enabled: Boolean = true,
    content: @Composable () -> Unit,
) {
    val interaction = remember { androidx.compose.foundation.interaction.MutableInteractionSource() }
    Box(
        modifier
            .size(size)
            .alpha(if (enabled) 1f else 0.45f)
            .pressScale(interaction, 0.92f)
            .clip(CircleShape)
            .background(Tt.colors.paper2)
            .clickable(interaction, indication = null, enabled = enabled, role = Role.Button, onClickLabel = label, onClick = onClick)
            .semantics { contentDescription = label },
        contentAlignment = Alignment.Center,
    ) { content() }
}
/** The waiting line (spec/phase3.md 6.3): a spinner, words, the seconds left and a draining line. */
@Composable
fun WaitingLine(text: String, remainingMs: Long, totalMs: Long, modifier: Modifier = Modifier) {
    val c = Tt.colors
    val f = (remainingMs.toFloat() / totalMs.coerceAtLeast(1)).coerceIn(0f, 1f)
    Row(modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        SearchSpinner(size = 14.dp)
        Spacer(Modifier.width(10.dp))
        Text(text, style = Tt.type.body, color = c.ink2)
        Spacer(Modifier.width(10.dp))
        Text(dev.axihub.ui.format.Format.countdown(remainingMs), style = Tt.type.body.copy(fontFeatureSettings = "tnum"), color = c.ink2)
        Spacer(Modifier.width(12.dp))
        Canvas(Modifier.weight(1f).height(4.dp)) {
            val r = CornerRadius(2.dp.toPx())
            drawRoundRect(c.paper3, cornerRadius = r)
            drawRoundRect(c.ink2, size = Size(size.width * f, size.height), cornerRadius = r)
        }
    }
}
