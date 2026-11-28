package dev.axihub.ui.components

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.disabled
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.axihub.ui.theme.LocalReducedMotion
import dev.axihub.ui.theme.Springs
import dev.axihub.ui.theme.Tt
import dev.axihub.ui.theme.motion

/** Press feedback: the thing scales to [to] while pressed (120 ms), and back. */
@Composable
fun Modifier.pressScale(interaction: MutableInteractionSource, to: Float = 0.97f): Modifier {
    val pressed by interaction.collectIsPressedAsState()
    val reduced = LocalReducedMotion.current
    val s by animateFloatAsState(if (pressed && !reduced) to else 1f, tween(Springs.PRESS_MS), label = "press")
    return graphicsLayer { scaleX = s; scaleY = s }
}

enum class ButtonKind { PRIMARY, SECONDARY, QUIET, DANGER, INK, DANGER_SOLID }
enum class ButtonSize(val height: Dp) { SMALL(40.dp), NORMAL(48.dp), BIG(56.dp) }

/**
 * The pill button (spec/android.md section 5): 48 dp (56 "big" in setup and prompts, 40 inside
 * cards within a 48 dp row). Primary is the accent; secondary is paper (paper-2 when it lies on
 * paper, [onPaper]); quiet is accent text. Press scales to 0.97; disabled is 45% opacity.
 */
@Composable
fun TtButton(
    text: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    kind: ButtonKind = ButtonKind.SECONDARY,
    size: ButtonSize = ButtonSize.NORMAL,
    icon: ImageVector? = null,
    enabled: Boolean = true,
    busy: Boolean = false,
    onPaper: Boolean = false,
    disabledReason: String? = null,
) {
    val c = Tt.colors
    val interaction = remember { MutableInteractionSource() }
    val (bg, fg) = when (kind) {
        ButtonKind.PRIMARY -> c.accent to c.onAccent
        ButtonKind.SECONDARY -> (if (onPaper) c.paper2 else c.paper) to c.ink
        ButtonKind.QUIET -> Color.Transparent to c.accentInk
        ButtonKind.DANGER -> c.dangerSoft to c.danger
        ButtonKind.INK -> c.ink to c.inkInv
        // Decline and Hang up (spec/phase3.md 3): the one solid red in the app.
        ButtonKind.DANGER_SOLID -> c.danger to c.inkInv
    }
    val active = enabled && !busy
    Row(
        modifier
            .heightIn(min = size.height)
            .alpha(if (enabled) 1f else 0.45f)
            .pressScale(interaction)
            .clip(Tt.pill)
            .background(bg)
            .clickable(interaction, indication = null, enabled = active, role = Role.Button, onClick = onClick)
            .semantics { if (!enabled && disabledReason != null) contentDescription = "$text. $disabledReason" }
            .padding(horizontal = if (kind == ButtonKind.QUIET) 14.dp else if (size == ButtonSize.SMALL) 16.dp else 22.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.Center,
    ) {
        if (busy) {
            CircularProgressIndicator(Modifier.size(18.dp), color = fg, strokeWidth = 2.dp)
            Spacer(Modifier.width(8.dp))
        } else if (icon != null) {
            Icon(icon, null, tint = fg, modifier = Modifier.size(if (size == ButtonSize.SMALL) 18.dp else 20.dp))
            Spacer(Modifier.width(8.dp))
        }
        Text(text, style = if (size == ButtonSize.BIG) Tt.type.buttonLarge else Tt.type.button, color = fg, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

/** A 48 dp round icon button: press scales to 0.92 with a paper-3 fill while pressed. */
@Composable
fun TtIconButton(
    icon: ImageVector,
    label: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    tint: Color = Tt.colors.ink,
    background: Color = Color.Transparent,
    enabled: Boolean = true,
    size: Dp = 48.dp,
    iconSize: Dp = 22.dp,
) {
    val c = Tt.colors
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    Box(
        modifier
            .size(size)
            .pressScale(interaction, 0.92f)
            .clip(CircleShape)
            .background(if (pressed) c.paper3 else background)
            .clickable(interaction, indication = null, enabled = enabled, role = Role.Button, onClick = onClick)
            .semantics { contentDescription = label }
            .alpha(if (enabled) 1f else 0.38f),
        contentAlignment = Alignment.Center,
    ) { Icon(icon, null, tint = tint, modifier = Modifier.size(iconSize)) }
}

/**
 * The switch: Material 3 geometry (52 x 32, thumb 20 off and 24 on), accent track when on, the
 * thumb travelling with a slight overshoot. Draws only; the row it sits in takes the touch.
 */
@Composable
fun TtSwitch(checked: Boolean, modifier: Modifier = Modifier, enabled: Boolean = true) {
    val c = Tt.colors
    val travel by animateDpAsState(if (checked) 24.dp else 6.dp, motion(Springs.bouncy()), label = "switch-x")
    val thumb by animateDpAsState(if (checked) 24.dp else 20.dp, motion(Springs.snappy()), label = "switch-size")
    val track by animateColorAsState(if (checked) c.accent else c.paper3, tween(200), label = "switch-track")
    val knob by animateColorAsState(if (checked) c.onAccent else c.ink3, tween(200), label = "switch-knob")
    Box(
        modifier
            .size(52.dp, 32.dp)
            .alpha(if (enabled) 1f else 0.45f)
            .clip(Tt.pill)
            .background(track)
            .clearAndSetSemantics { },
    ) {
        Box(
            Modifier
                .offset(x = travel, y = (32.dp - thumb) / 2)
                .size(thumb)
                .clip(CircleShape)
                .background(knob),
        )
    }
}

/**
 * The segmented control: a paper-3 pill track, 40 dp options of equal width (at least 64 dp),
 * the selected one paper with a 1 dp shadow that slides there (snappy). A radio group for
 * TalkBack. Fills the width it is given when that is fixed ([fill]), else sizes to its labels.
 */
@Composable
fun <T> Segmented(
    options: List<T>,
    selected: T,
    label: (T) -> String,
    onSelect: (T) -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    fill: Boolean = false,
) {
    val c = Tt.colors
    val index = options.indexOf(selected).coerceAtLeast(0)
    val pos by animateFloatAsState(index.toFloat(), motion(Springs.snappy()), label = "seg-thumb")
    androidx.compose.ui.layout.Layout(
        modifier = modifier
            .clip(Tt.pill)
            .background(c.paper3)
            .padding(3.dp)
            .alpha(if (enabled) 1f else 0.5f)
            .selectableGroup(),
        content = {
            Box(Modifier.shadow(1.dp, Tt.pill).background(c.paper, Tt.pill))
            options.forEachIndexed { i, o ->
                val on = i == index
                Box(
                    Modifier
                        .clip(Tt.pill)
                        .selectable(on, enabled = enabled, role = Role.RadioButton, onClick = { onSelect(o) })
                        .padding(horizontal = 12.dp),
                    contentAlignment = Alignment.Center,
                ) {
                    Text(label(o), style = Tt.type.bodyStrong.copy(fontWeight = androidx.compose.ui.text.font.FontWeight(560)), color = if (on) c.ink else c.ink2, maxLines = 1)
                }
            }
        },
    ) { measurables, constraints ->
        val n = options.size.coerceAtLeast(1)
        val h = 40.dp.roundToPx()
        val items = measurables.drop(1)
        val natural = maxOf(items.maxOfOrNull { it.maxIntrinsicWidth(h) } ?: 0, 64.dp.roundToPx())
        val each = when {
            fill && constraints.hasBoundedWidth -> constraints.maxWidth / n
            constraints.hasBoundedWidth && natural * n > constraints.maxWidth -> constraints.maxWidth / n
            else -> natural
        }
        val thumb = measurables[0].measure(androidx.compose.ui.unit.Constraints.fixed(each, h))
        val placed = items.map { it.measure(androidx.compose.ui.unit.Constraints.fixed(each, h)) }
        layout(each * n, h) {
            thumb.place((pos * each).toInt(), 0)
            placed.forEachIndexed { i, p -> p.place(i * each, 0) }
        }
    }
}

/** A filter chip: 40 dp tall within a 48 dp row, paper, ink when selected. */
@Composable
fun TtChip(
    text: String,
    selected: Boolean,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    count: Int? = null,
    leading: (@Composable () -> Unit)? = null,
) {
    val c = Tt.colors
    val interaction = remember { MutableInteractionSource() }
    val bg by animateColorAsState(if (selected) c.ink else c.paper, tween(160), label = "chip")
    val fg = if (selected) c.inkInv else c.ink
    Box(modifier.heightIn(min = 48.dp), contentAlignment = Alignment.Center) {
        Row(
            Modifier
                .heightIn(min = 40.dp)
                .pressScale(interaction)
                .clip(Tt.pill)
                .background(bg)
                .selectable(selected, interactionSource = interaction, indication = null, role = Role.Tab, onClick = onClick)
                .padding(start = if (leading != null) 7.dp else 16.dp, end = 14.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            if (leading != null) {
                leading()
                Spacer(Modifier.width(8.dp))
            }
            Text(text, style = Tt.type.bodyStrong.copy(fontWeight = androidx.compose.ui.text.font.FontWeight(560)), color = fg, maxLines = 1)
            if (count != null) {
                Spacer(Modifier.width(6.dp))
                Text("$count", style = Tt.type.bodyStrong.copy(fontFeatureSettings = "tnum"), color = fg.copy(alpha = 0.6f))
            }
        }
    }
}

/** The 8 dp "awake" dot. Green only means awake and connected; it always comes with words. */
@Composable
fun StateDot(kind: DotKind, modifier: Modifier = Modifier) {
    val c = Tt.colors
    val m = modifier.size(8.dp).clip(CircleShape)
    when (kind) {
        DotKind.LIVE -> Box(m.background(c.live))
        DotKind.CONNECTING -> Box(m.border(1.5.dp, c.live, CircleShape))
        DotKind.OFF -> Box(m.border(1.5.dp, c.ink3, CircleShape))
    }
}

enum class DotKind { LIVE, CONNECTING, OFF }

/** A row that toggles a switch: title, explanation, and the switch; the whole row is the target. */
@Composable
fun SwitchRow(
    title: String,
    sub: String?,
    checked: Boolean,
    onChange: (Boolean) -> Unit,
    enabled: Boolean = true,
    modifier: Modifier = Modifier,
    leading: (@Composable () -> Unit)? = null,
) {
    Row(
        modifier
            .heightIn(min = 64.dp)
            .toggleable(checked, enabled = enabled, role = Role.Switch, onValueChange = onChange)
            .semantics { if (!enabled) disabled() }
            .padding(horizontal = 16.dp, vertical = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (leading != null) {
            leading()
            Spacer(Modifier.width(14.dp))
        }
        RowText(title, sub, Modifier.weight(1f), wrap = true)
        Spacer(Modifier.width(14.dp))
        TtSwitch(checked, enabled = enabled)
    }
}

/** A bordered thing that is not a button: used for the dashed footprint card on narrow lists. */
@Composable
fun Outline(modifier: Modifier = Modifier, shape: Shape = Tt.r18, content: @Composable RowScope.() -> Unit) {
    Row(modifier.border(BorderStroke(1.5.dp, Tt.colors.ink3), shape).padding(16.dp), verticalAlignment = Alignment.CenterVertically, content = content)
}
