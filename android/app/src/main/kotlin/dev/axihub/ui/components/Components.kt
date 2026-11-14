package dev.axihub.ui.components

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.selection.toggleable
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.axihub.core.DeviceType
import dev.axihub.ui.theme.Axi
import dev.axihub.ui.theme.AxiIcons

/** Whether the page column is wide enough for label/value rows side by side (desktop: 560px). */
val LocalWidePage = compositionLocalOf { false }

/** Whether the page sits beside the rail (tablet) rather than alone (phone). */
val LocalExpanded = compositionLocalOf { false }

// ---- Buttons: plain and solid, 8dp radius, at least 48dp to touch ----

enum class ButtonKind { PRIMARY, DEFAULT, DANGER, DANGER_QUIET, GHOST }

@Composable
fun AxiButton(
    text: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    kind: ButtonKind = ButtonKind.DEFAULT,
    icon: ImageVector? = null,
    enabled: Boolean = true,
    busy: Boolean = false,
    large: Boolean = false,
    small: Boolean = false,
) {
    val c = Axi.colors
    val height = if (large) 52.dp else if (small) 36.dp else 44.dp
    val padding = PaddingValues(horizontal = if (large) 20.dp else if (small) 12.dp else 16.dp)
    val content: @Composable RowScope.() -> Unit = {
        if (busy) {
            CircularProgressIndicator(Modifier.size(16.dp), strokeWidth = 2.dp, color = LocalContentColorOr())
            Spacer(Modifier.width(8.dp))
        } else if (icon != null) {
            Icon(icon, contentDescription = null, modifier = Modifier.size(if (small) 16.dp else 18.dp))
            Spacer(Modifier.width(if (small) 6.dp else 8.dp))
        }
        Text(text, style = if (large) Axi.type.button.copy(fontSize = 16.sp) else if (small) Axi.type.button.copy(fontSize = 13.5.sp) else Axi.type.button, maxLines = 2)
    }
    val m = modifier.heightIn(min = height)
    when (kind) {
        ButtonKind.PRIMARY -> Button(
            onClick = onClick, modifier = m, enabled = enabled && !busy, shape = Axi.md, contentPadding = padding,
            colors = ButtonDefaults.buttonColors(
                containerColor = c.accent, contentColor = c.inkOnAccent,
                disabledContainerColor = c.accent.copy(alpha = 0.5f), disabledContentColor = c.inkOnAccent.copy(alpha = 0.8f),
            ),
            content = content,
        )
        ButtonKind.DANGER -> Button(
            onClick = onClick, modifier = m, enabled = enabled && !busy, shape = Axi.md, contentPadding = padding,
            colors = ButtonDefaults.buttonColors(containerColor = c.danger, contentColor = if (c.isDark) c.inkOnAccent else Color.White),
            content = content,
        )
        ButtonKind.DEFAULT, ButtonKind.DANGER_QUIET -> OutlinedButton(
            onClick = onClick, modifier = m, enabled = enabled && !busy, shape = Axi.md, contentPadding = padding,
            border = BorderStroke(1.dp, if (enabled) c.lineStrong else c.line),
            colors = ButtonDefaults.outlinedButtonColors(
                containerColor = c.surface,
                contentColor = if (kind == ButtonKind.DANGER_QUIET) c.danger else c.ink,
                disabledContentColor = c.ink.copy(alpha = 0.45f),
                disabledContainerColor = c.surface,
            ),
            content = content,
        )
        ButtonKind.GHOST -> TextButton(
            onClick = onClick, modifier = m, enabled = enabled && !busy, shape = Axi.md, contentPadding = padding,
            colors = ButtonDefaults.textButtonColors(contentColor = c.ink),
            content = content,
        )
    }
}

@Composable
private fun LocalContentColorOr(): Color = androidx.compose.material3.LocalContentColor.current

@Composable
fun AxiIconButton(icon: ImageVector, label: String, onClick: () -> Unit, modifier: Modifier = Modifier, tint: Color = Axi.colors.ink) {
    IconButton(onClick = onClick, modifier = modifier) {
        Icon(icon, contentDescription = label, tint = tint, modifier = Modifier.size(22.dp))
    }
}

// ---- Structure: ruled sections and label/value rows, never cards ----

@Composable
fun Hairline(modifier: Modifier = Modifier, color: Color = Axi.colors.line) {
    Box(modifier.fillMaxWidth().height(1.dp).background(color))
}

/** A section: a title over a hairline, then its rows. */
@Composable
fun Section(
    title: String,
    modifier: Modifier = Modifier,
    trailing: (@Composable () -> Unit)? = null,
    description: String? = null,
    content: @Composable ColumnScope.() -> Unit,
) {
    Column(modifier.fillMaxWidth().padding(top = 32.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
            Text(title, style = Axi.type.title, color = Axi.colors.ink, modifier = Modifier.weight(1f).semantics { heading() })
            trailing?.invoke()
        }
        if (description != null) {
            Text(description, style = Axi.type.bodySmall, color = Axi.colors.inkMuted, modifier = Modifier.padding(top = 4.dp).widthIn(max = 560.dp))
        }
        Spacer(Modifier.height(12.dp))
        Hairline()
        content()
    }
}

/** A label/value row, closed by a hairline. Stacks label over value on narrow pages. */
@Composable
fun Fact(label: String, detail: String? = null, value: @Composable () -> Unit) {
    val wide = LocalWidePage.current
    Column(Modifier.fillMaxWidth()) {
        if (wide) {
            Row(Modifier.fillMaxWidth().padding(vertical = 14.dp)) {
                Text(label, style = Axi.type.body, color = Axi.colors.inkMuted, modifier = Modifier.width(160.dp))
                Column(Modifier.weight(1f)) {
                    ProvideValueStyle(value)
                    if (detail != null) Text(detail, style = Axi.type.bodySmall, color = Axi.colors.inkMuted, modifier = Modifier.padding(top = 2.dp))
                }
            }
        } else {
            Column(Modifier.fillMaxWidth().padding(vertical = 12.dp)) {
                Text(label, style = Axi.type.bodySmall, color = Axi.colors.inkMuted)
                Spacer(Modifier.height(2.dp))
                ProvideValueStyle(value)
                if (detail != null) Text(detail, style = Axi.type.bodySmall, color = Axi.colors.inkMuted, modifier = Modifier.padding(top = 2.dp))
            }
        }
        Hairline()
    }
}

@Composable
private fun ProvideValueStyle(content: @Composable () -> Unit) {
    CompositionLocalProvider(
        androidx.compose.material3.LocalContentColor provides Axi.colors.ink,
        androidx.compose.material3.LocalTextStyle provides Axi.type.bodyMedium,
    ) { content() }
}

/** A value text in a fact row; muted for "not known". */
@Composable
fun FactText(text: String, muted: Boolean = false) {
    Text(
        text,
        style = if (muted) Axi.type.body else Axi.type.bodyMedium,
        color = if (muted) Axi.colors.inkFaint else Axi.colors.ink,
    )
}

/** A short paragraph under a section title. */
@Composable
fun Note(text: String, modifier: Modifier = Modifier, color: Color = Axi.colors.inkMuted) {
    Text(text, style = Axi.type.bodySmall, color = color, modifier = modifier.padding(vertical = 12.dp).widthIn(max = 600.dp))
}

/** Page title. */
@Composable
fun PageTitle(text: String, modifier: Modifier = Modifier) {
    Text(text, style = Axi.type.headline, color = Axi.colors.ink, modifier = modifier.semantics { heading() })
}

// ---- Controls ----

@Composable
fun AxiSwitch(checked: Boolean, onCheckedChange: ((Boolean) -> Unit)?, enabled: Boolean = true, modifier: Modifier = Modifier) {
    val c = Axi.colors
    Switch(
        checked = checked, onCheckedChange = onCheckedChange, enabled = enabled, modifier = modifier,
        colors = SwitchDefaults.colors(
            checkedThumbColor = c.inkOnAccent, checkedTrackColor = c.accent, checkedBorderColor = c.accent,
            uncheckedThumbColor = c.inkMuted, uncheckedTrackColor = c.groundSunk, uncheckedBorderColor = c.lineStrong,
        ),
    )
}

/** A row with a title, a description and a switch; the whole row toggles it. */
@Composable
fun SwitchRow(title: String, description: String?, checked: Boolean, enabled: Boolean = true, onChange: (Boolean) -> Unit) {
    Column(Modifier.fillMaxWidth()) {
        Row(
            Modifier
                .fillMaxWidth()
                .heightIn(min = 56.dp)
                .toggleable(value = checked, enabled = enabled, role = Role.Switch, onValueChange = onChange)
                .padding(vertical = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Column(Modifier.weight(1f).padding(end = 16.dp)) {
                Text(title, style = Axi.type.bodyMedium, color = Axi.colors.ink)
                if (description != null) Text(description, style = Axi.type.bodySmall, color = Axi.colors.inkMuted)
            }
            // The row carries the semantics and the touch; the switch only shows the state.
            AxiSwitch(checked = checked, onCheckedChange = null, enabled = enabled, modifier = Modifier.clearAndSetSemantics { })
        }
        Hairline()
    }
}

/** A copyable well for machine text (pairing codes, IDs, paths). */
@Composable
fun Well(text: String, copyLabel: String, modifier: Modifier = Modifier, onCopied: () -> Unit = {}) {
    val context = LocalContext.current
    Row(
        modifier.fillMaxWidth().background(Axi.colors.groundSunk, Axi.md).padding(start = 12.dp, top = 4.dp, bottom = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(text, style = Axi.type.mono, color = Axi.colors.ink, modifier = Modifier.weight(1f).padding(vertical = 8.dp))
        AxiIconButton(AxiIcons.Copy, "Copy $copyLabel", onClick = {
            copyText(context, copyLabel, text)
            onCopied()
        })
    }
}

/** Copies plain text. Android 13 and later confirm a copy themselves. */
fun copyText(context: Context, label: String, text: String) {
    context.getSystemService(ClipboardManager::class.java)?.setPrimaryClip(ClipData.newPlainText(label, text))
}

/** The six-digit code, compared rather than read: the biggest type in the app. */
@Composable
fun PairingCodeText(code: String, modifier: Modifier = Modifier, small: Boolean = false) {
    val digits = code.filter { it.isDigit() }
    val spoken = digits.toList().joinToString(" ")
    Text(
        dev.axihub.ui.format.Format.pairingCode(code).replace(" ", "  "),
        style = if (small) Axi.type.code.copy(fontSize = 32.sp) else Axi.type.code,
        color = Axi.colors.ink,
        modifier = modifier.semantics { contentDescription = "Code $spoken" },
    )
}

@Composable
fun DeviceIcon(type: DeviceType, modifier: Modifier = Modifier, size: Dp = 24.dp, tint: Color = Axi.colors.inkMuted) {
    Icon(AxiIcons.device(type), contentDescription = null, tint = tint, modifier = modifier.size(size))
}

/** The AxiHub mark: four peer nodes in a rhombus, one lit while the hub runs. */
@Composable
fun BrandMark(modifier: Modifier = Modifier, size: Dp = 24.dp, color: Color = Axi.colors.railInk, lit: Boolean = true) {
    val lamp = Axi.colors.liveOnRail
    Canvas(modifier.size(size)) {
        val u = this.size.width / 32f
        fun p(x: Float, y: Float) = Offset(x * u, y * u)
        val stroke = Stroke(width = 1.6f * u, cap = StrokeCap.Round)
        val lineColor = color.copy(alpha = 0.9f)
        val pts = listOf(p(16f, 5f), p(27f, 16f), p(16f, 27f), p(5f, 16f))
        for (i in pts.indices) drawLine(lineColor, pts[i], pts[(i + 1) % 4], stroke.width, StrokeCap.Round)
        drawLine(lineColor, pts[0], pts[2], stroke.width, StrokeCap.Round)
        drawLine(lineColor, pts[1], pts[3], stroke.width, StrokeCap.Round)
        drawCircle(color, 3.2f * u, pts[0])
        drawCircle(color, 3.2f * u, pts[3])
        drawCircle(color, 3.2f * u, pts[2])
        drawCircle(if (lit) lamp else color.copy(alpha = 0.35f), 3.4f * u, pts[1])
    }
}

/** A plain block for trouble: tinted, with a title, text and optional actions. */
@Composable
fun Banner(
    title: String,
    text: String,
    modifier: Modifier = Modifier,
    tone: BannerTone = BannerTone.WARNING,
    actions: (@Composable RowScope.() -> Unit)? = null,
) {
    val c = Axi.colors
    val (bg, fg) = when (tone) {
        BannerTone.DANGER -> c.dangerSoft to c.danger
        BannerTone.WARNING -> c.warnSoft to c.warn
        BannerTone.INFO -> c.accentSoft to c.accentInk
    }
    Column(modifier.fillMaxWidth().background(bg, Axi.md).padding(16.dp)) {
        Row(verticalAlignment = Alignment.Top) {
            Icon(AxiIcons.Alert, contentDescription = null, tint = fg, modifier = Modifier.padding(top = 2.dp).size(18.dp))
            Spacer(Modifier.width(10.dp))
            Column(Modifier.weight(1f)) {
                Text(title, style = Axi.type.bodyMedium.copy(fontWeight = FontWeight(620)), color = c.ink)
                Text(text, style = Axi.type.bodySmall, color = c.ink.copy(alpha = 0.85f))
            }
        }
        if (actions != null) {
            Row(Modifier.padding(top = 12.dp, start = 28.dp), horizontalArrangement = Arrangement.spacedBy(8.dp), content = actions)
        }
    }
}

enum class BannerTone { DANGER, WARNING, INFO }

/** A featured block: marked by a 2dp accent rule along its top, never a box. */
@Composable
fun Featured(modifier: Modifier = Modifier, content: @Composable ColumnScope.() -> Unit) {
    Column(modifier.fillMaxWidth()) {
        Box(Modifier.fillMaxWidth().height(2.dp).background(Axi.colors.accent))
        Column(Modifier.padding(top = 20.dp), content = content)
    }
}
