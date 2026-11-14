package dev.axihub.ui.components

import android.graphics.BitmapFactory
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.axihub.sync.History
import dev.axihub.ui.theme.Axi
import dev.axihub.ui.theme.AxiIcons
import dev.axihub.ui.theme.tabular
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/**
 * The views inside a device page: text tabs on a hairline, the open one underlined in the
 * accent (as desktop/src/ui/PageTabs.tsx). A count after a label is muted figures, not a badge.
 * Scrolls sideways when the labels do not fit.
 */
@Composable
fun <T> PageTabs(tabs: List<T>, selected: T, label: (T) -> String, count: (T) -> Int?, onSelect: (T) -> Unit, modifier: Modifier = Modifier) {
    val c = Axi.colors
    Box(modifier.fillMaxWidth().padding(top = 20.dp)) {
        Box(Modifier.matchParentSize().drawBehind {
            drawLine(c.line, Offset(0f, size.height - 0.5.dp.toPx()), Offset(size.width, size.height - 0.5.dp.toPx()), 1.dp.toPx())
        })
        Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(24.dp)) {
            for (tab in tabs) {
                val on = tab == selected
                Row(
                    Modifier
                        .heightIn(min = 48.dp)
                        .selectable(selected = on, role = Role.Tab, onClick = { onSelect(tab) })
                        .drawBehind {
                            if (on) drawRoundRect(c.accent, topLeft = Offset(0f, size.height - 2.dp.toPx()), size = size.copy(height = 2.dp.toPx()), cornerRadius = CornerRadius(2.dp.toPx()))
                        }
                        .padding(top = 8.dp, bottom = 12.dp),
                    verticalAlignment = Alignment.Bottom,
                ) {
                    Text(label(tab), style = if (on) Axi.type.title.copy(fontSize = Axi.type.bodyMedium.fontSize) else Axi.type.bodyMedium, color = if (on) c.ink else c.inkMuted)
                    count(tab)?.takeIf { it > 0 }?.let {
                        Spacer(Modifier.width(6.dp))
                        Text("$it", style = Axi.type.bodySmall.tabular(), color = c.inkFaint)
                    }
                }
            }
        }
    }
}

/**
 * The lilac band that marks simulated data while the debug demo runs (the Lilac Mock Rule),
 * across the top of the page.
 */
@Composable
fun MockStrip(onTurnOff: () -> Unit, modifier: Modifier = Modifier) {
    val c = Axi.colors
    Row(
        modifier
            .fillMaxWidth()
            .background(c.mockBg)
            .drawBehind { drawLine(c.mockLine, Offset(0f, size.height), Offset(size.width, size.height), 1.dp.toPx()) }
            .padding(start = 16.dp, end = 4.dp, top = 4.dp, bottom = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(AxiIcons.Flask, contentDescription = null, tint = c.mockInk, modifier = Modifier.size(16.dp))
        Spacer(Modifier.width(8.dp))
        Text(
            "Demo data: everyday sync is simulated here. Nothing is sent.",
            style = Axi.type.bodySmall, color = c.mockInk, modifier = Modifier.weight(1f), maxLines = 2,
        )
        Text(
            "Turn off", style = Axi.type.bodySmall.copy(fontWeight = androidx.compose.ui.text.font.FontWeight(620)), color = c.mockInk,
            modifier = Modifier.heightIn(min = 40.dp).clickable(role = Role.Button, onClick = onTurnOff).padding(horizontal = 12.dp, vertical = 10.dp),
        )
    }
}

/** A text button in the accent ink, for "See all" and similar, at a 48dp touch height. */
@Composable
fun TextLink(text: String, onClick: () -> Unit, modifier: Modifier = Modifier, enabled: Boolean = true) {
    Text(
        text,
        style = Axi.type.bodySmall.copy(fontWeight = androidx.compose.ui.text.font.FontWeight(560)),
        color = if (enabled) Axi.colors.accentInk else Axi.colors.inkFaint,
        modifier = modifier
            .heightIn(min = 40.dp)
            .clickable(enabled = enabled, role = Role.Button, onClick = onClick)
            .padding(horizontal = 4.dp, vertical = 10.dp),
    )
}

/** A thin progress track: sunk, filled in the accent. */
@Composable
fun ProgressTrack(fraction: Float, modifier: Modifier = Modifier, color: androidx.compose.ui.graphics.Color = Axi.colors.accent) {
    val c = Axi.colors
    Box(
        modifier.fillMaxWidth().height(6.dp).background(c.groundSunk, CircleShape).drawBehind {
            drawRoundRect(color, size = size.copy(width = size.width * fraction.coerceIn(0f, 1f)), cornerRadius = CornerRadius(size.height / 2))
        },
    )
}

/**
 * An app's icon at [size]: the PNG the hub cached ([loadPath] gives its path), or a monogram on
 * sunk ground until it arrives (or when there is none).
 */
@Composable
fun AppGlyph(name: String, iconHash: String?, loadPath: (suspend (String) -> String?)?, size: Dp = 32.dp, bitmap: ImageBitmap? = null) {
    var image by remember(iconHash, bitmap) { mutableStateOf(bitmap) }
    LaunchedEffect(iconHash) {
        if (image == null && iconHash != null && loadPath != null) {
            val path = loadPath(iconHash)
            if (path != null) image = withContext(Dispatchers.IO) { runCatching { BitmapFactory.decodeFile(path)?.asImageBitmap() }.getOrNull() }
        }
    }
    val img = image
    if (img != null) {
        Image(img, contentDescription = null, modifier = Modifier.size(size).clip(Axi.md))
    } else {
        Box(Modifier.size(size).background(Axi.colors.groundSunk, Axi.md), contentAlignment = Alignment.Center) {
            Text(History.monogram(name), style = Axi.type.label.copy(fontWeight = androidx.compose.ui.text.font.FontWeight(620)), color = Axi.colors.inkMuted)
        }
    }
}

/** A segmented control: a sunk track, the chosen option a paper chip with a 1dp shadow. */
@Composable
fun <T> Segmented(options: List<T>, selected: T, label: (T) -> String, onSelect: (T) -> Unit, enabled: Boolean = true, modifier: Modifier = Modifier) {
    val c = Axi.colors
    Row(modifier.background(c.groundSunk, Axi.md).padding(3.dp)) {
        for (o in options) {
            val on = o == selected
            Box(
                Modifier
                    .heightIn(min = 40.dp)
                    .then(if (on) Modifier.shadow(1.dp, Axi.sm).background(c.surface, Axi.sm) else Modifier)
                    .selectable(selected = on, enabled = enabled, role = Role.RadioButton, onClick = { onSelect(o) })
                    .padding(horizontal = 14.dp, vertical = 9.dp),
                contentAlignment = Alignment.Center,
            ) {
                Text(label(o), style = Axi.type.bodySmall.copy(fontWeight = androidx.compose.ui.text.font.FontWeight(if (on) 620 else 520)), color = if (!enabled) c.inkFaint else if (on) c.ink else c.inkMuted, maxLines = 1)
            }
        }
    }
}

/** A search field: paper, strong hairline, a search icon, a clear button once there is text. */
@Composable
fun SearchField(value: String, onChange: (String) -> Unit, placeholder: String, modifier: Modifier = Modifier) {
    val c = Axi.colors
    var focused by remember { mutableStateOf(false) }
    Row(
        modifier
            .heightIn(min = 44.dp)
            .background(c.surface, Axi.md)
            .border(if (focused) 2.dp else 1.dp, if (focused) c.brass else c.lineStrong, Axi.md)
            .padding(start = 12.dp, end = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(AxiIcons.Search, contentDescription = null, tint = c.inkMuted, modifier = Modifier.size(18.dp))
        Spacer(Modifier.width(8.dp))
        Box(Modifier.weight(1f).padding(vertical = 10.dp)) {
            if (value.isEmpty()) Text(placeholder, style = Axi.type.body, color = c.inkFaint, maxLines = 1, overflow = TextOverflow.Ellipsis)
            BasicTextField(
                value = value, onValueChange = onChange, singleLine = true,
                textStyle = Axi.type.body.copy(color = c.ink),
                cursorBrush = SolidColor(c.ink),
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
                modifier = Modifier.fillMaxWidth().semantics { contentDescription = placeholder }
                    .onFocusChanged { focused = it.isFocused },
            )
        }
        if (value.isNotEmpty()) AxiIconButton(AxiIcons.Close, "Clear the search", onClick = { onChange("") }, tint = c.inkMuted)
    }
}

/** A small label in faint ink above a group of rows ("Today", "Yesterday"). */
@Composable
fun GroupLabel(text: String, modifier: Modifier = Modifier) {
    Text(text, style = Axi.type.label.copy(fontWeight = androidx.compose.ui.text.font.FontWeight(620)), color = Axi.colors.inkMuted, modifier = modifier.padding(top = 20.dp, bottom = 4.dp))
}

/** A short status line with a leading dot-free icon, for availability notes inside sections. */
@Composable
fun StateNote(text: String, modifier: Modifier = Modifier, icon: androidx.compose.ui.graphics.vector.ImageVector? = null) {
    Row(modifier.fillMaxWidth().padding(vertical = 12.dp), verticalAlignment = Alignment.Top) {
        if (icon != null) {
            Icon(icon, contentDescription = null, tint = Axi.colors.inkMuted, modifier = Modifier.padding(top = 2.dp).size(16.dp))
            Spacer(Modifier.width(8.dp))
        }
        Text(text, style = Axi.type.bodySmall, color = Axi.colors.inkMuted, modifier = Modifier.weight(1f))
    }
}
