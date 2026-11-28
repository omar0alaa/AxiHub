package dev.axihub.ui.components

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.axihub.ui.theme.LocalReducedMotion
import dev.axihub.ui.theme.Tt
import dev.axihub.ui.theme.TtIcons

/** Paper: cards, lists, sheets. No shadow at rest; separated from the desk by tone. */
@Composable
fun Paper(modifier: Modifier = Modifier, padding: Dp = 16.dp, content: @Composable ColumnScope.() -> Unit) {
    Column(modifier.fillMaxWidth().clip(Tt.r18).background(Tt.colors.paper).padding(padding), content = content)
}

/** A list on paper: rows separated by the one hairline the design allows. */
@Composable
fun PaperList(modifier: Modifier = Modifier, rows: List<@Composable () -> Unit>) {
    Column(modifier.fillMaxWidth().clip(Tt.r18).background(Tt.colors.paper).padding(vertical = 4.dp)) {
        rows.forEachIndexed { i, row ->
            if (i > 0) Box(Modifier.fillMaxWidth().height(1.dp).background(Tt.colors.paperLine))
            row()
        }
    }
}

/** Title over a meta line, for list rows. */
@Composable
fun RowText(title: String, sub: String?, modifier: Modifier = Modifier, wrap: Boolean = false, subColor: Color = Tt.colors.ink2, titleStyle: TextStyle = Tt.type.bodyStrong) {
    Column(modifier) {
        Text(title, style = titleStyle, color = Tt.colors.ink, maxLines = if (wrap) 3 else 1, overflow = TextOverflow.Ellipsis)
        if (!sub.isNullOrEmpty()) {
            Text(sub, style = Tt.type.meta.copy(fontFeatureSettings = "tnum"), color = subColor, maxLines = if (wrap) 4 else 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(top = 2.dp))
        }
    }
}

/** A 40 dp icon well on sunk paper at the start of a row. */
@Composable
fun IconWell(icon: ImageVector, modifier: Modifier = Modifier, tint: Color = Tt.colors.ink2, size: Dp = 40.dp, round: Boolean = false) {
    Box(
        modifier.size(size).clip(if (round) CircleShape else Tt.r12).background(Tt.colors.paper2),
        contentAlignment = Alignment.Center,
    ) { Icon(icon, null, tint = tint, modifier = Modifier.size(20.dp)) }
}

/** A list row: optional leading well, title and meta, optional trailing; tappable when [onClick] is set. */
@Composable
fun ListRow(
    title: String,
    sub: String? = null,
    modifier: Modifier = Modifier,
    icon: ImageVector? = null,
    iconTint: Color = Tt.colors.ink2,
    leading: (@Composable () -> Unit)? = null,
    onClick: (() -> Unit)? = null,
    chevron: Boolean = onClick != null,
    wrap: Boolean = false,
    subColor: Color = Tt.colors.ink2,
    trailing: (@Composable RowScope.() -> Unit)? = null,
) {
    val c = Tt.colors
    val interaction = remember { MutableInteractionSource() }
    Row(
        modifier
            .fillMaxWidth()
            .heightIn(min = 64.dp)
            .then(if (onClick != null) Modifier.clickable(interaction, indication = androidx.compose.material3.ripple(color = c.ink), role = Role.Button, onClick = onClick) else Modifier)
            .padding(horizontal = 16.dp, vertical = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        when {
            leading != null -> { leading(); Spacer(Modifier.width(14.dp)) }
            icon != null -> { IconWell(icon, tint = iconTint); Spacer(Modifier.width(14.dp)) }
        }
        RowText(title, sub, Modifier.weight(1f), wrap = wrap, subColor = subColor)
        if (trailing != null) {
            Spacer(Modifier.width(12.dp))
            trailing()
        }
        if (chevron) {
            Spacer(Modifier.width(8.dp))
            Icon(TtIcons.Chev, null, tint = c.ink2, modifier = Modifier.size(20.dp))
        }
    }
}

/** A section heading (h2): title 650, an optional meta beside it, an optional link at the end. */
@Composable
fun SectionHeading(title: String, modifier: Modifier = Modifier, meta: String? = null, trailing: (@Composable () -> Unit)? = null) {
    Row(modifier.fillMaxWidth().heightIn(min = 40.dp).padding(bottom = 8.dp), verticalAlignment = Alignment.CenterVertically) {
        Text(title, style = Tt.type.title, color = Tt.colors.ink, modifier = Modifier.semantics { heading() }, maxLines = 1, overflow = TextOverflow.Ellipsis)
        Spacer(Modifier.width(10.dp))
        Text(
            meta.orEmpty(), style = Tt.type.meta.copy(fontWeight = FontWeight(500), fontFeatureSettings = "tnum"), color = Tt.colors.ink2,
            maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f),
        )
        trailing?.invoke()
    }
}

/** A section: heading then content, 24 dp above. */
@Composable
fun Section(title: String, modifier: Modifier = Modifier, meta: String? = null, trailing: (@Composable () -> Unit)? = null, content: @Composable ColumnScope.() -> Unit) {
    Column(modifier.fillMaxWidth().padding(top = 24.dp)) {
        SectionHeading(title, meta = meta, trailing = trailing)
        content()
    }
}

/** A state note (asleep, away): paper-3, an icon and one sentence whose first words are bold. */
@Composable
fun StateNote(icon: ImageVector, lead: String, rest: String, modifier: Modifier = Modifier) {
    val c = Tt.colors
    Row(
        modifier.fillMaxWidth().clip(Tt.r18).background(c.paper3).padding(horizontal = 16.dp, vertical = 14.dp)
            .semantics(mergeDescendants = true) { },
        verticalAlignment = Alignment.Top,
    ) {
        Icon(icon, null, tint = c.ink, modifier = Modifier.padding(top = 1.dp).size(20.dp))
        Spacer(Modifier.width(12.dp))
        Text(
            buildAnnotatedString {
                withStyle(SpanStyle(fontWeight = FontWeight(650))) { append(lead) }
                if (rest.isNotEmpty()) append(" $rest")
            },
            style = Tt.type.body, color = c.ink,
        )
    }
}

/** A "where" card: the exact setting in the system's own words, with an info icon. */
@Composable
fun WhereCard(text: AnnotatedString, modifier: Modifier = Modifier) {
    val c = Tt.colors
    Row(modifier.fillMaxWidth().clip(Tt.r18).background(c.paper).padding(horizontal = 16.dp, vertical = 14.dp), verticalAlignment = Alignment.Top) {
        Icon(TtIcons.Info, null, tint = c.ink, modifier = Modifier.padding(top = 1.dp).size(20.dp))
        Spacer(Modifier.width(12.dp))
        Text(text, style = Tt.type.body, color = c.ink)
    }
}

/** Builds "In **Battery**, set AxiHub to **Don't optimise**." from `*bold*` markers. */
fun boldMarked(text: String): AnnotatedString = buildAnnotatedString {
    var bold = false
    for (part in text.split('*')) {
        if (bold) withStyle(SpanStyle(fontWeight = FontWeight(650))) { append(part) } else append(part)
        bold = !bold
    }
}

/**
 * The top app bar: 64 dp under the status bar, a 48 dp back button, the title (title style or
 * an h1 at head size), actions at the end. [compactTitle] fades the title in (home's large title
 * scrolled away); [lifted] tints it to the desk once content scrolls under it.
 */
@Composable
fun TtAppBar(
    modifier: Modifier = Modifier,
    title: String? = null,
    onBack: (() -> Unit)? = null,
    backIcon: ImageVector = TtIcons.Back,
    backLabel: String = "Back",
    h1: Boolean = false,
    showTitle: Boolean = true,
    background: Color = Tt.colors.wall,
    brand: Boolean = false,
    contentColor: Color = Tt.colors.ink,
    actions: @Composable RowScope.() -> Unit = {},
) {
    val reduced = LocalReducedMotion.current
    val titleAlpha by animateFloatAsState(if (showTitle) 1f else 0f, tween(if (reduced) 0 else 180), label = "bar-title")
    Row(
        modifier
            .fillMaxWidth()
            .background(background)
            .windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Top + WindowInsetsSides.Horizontal))
            .height(64.dp)
            .padding(horizontal = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (onBack != null) {
            TtIconButton(backIcon, backLabel, onBack, tint = contentColor)
        } else if (brand) {
            Row(Modifier.padding(start = 16.dp, end = 12.dp), verticalAlignment = Alignment.CenterVertically) {
                Icon(TtIcons.Hub, null, tint = contentColor, modifier = Modifier.size(22.dp))
                Spacer(Modifier.width(10.dp))
                Text("AxiHub", style = Tt.type.bodyStrong.copy(fontWeight = FontWeight(700), fontSize = Tt.type.bodyLarge.fontSize * 1.06f), color = contentColor)
            }
        }
        if (title != null) {
            Text(
                title,
                style = if (h1) Tt.type.head else Tt.type.title,
                color = contentColor,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier
                    .weight(1f)
                    .padding(horizontal = 8.dp)
                    .graphicsLayer { alpha = titleAlpha; translationY = (1f - titleAlpha) * 6.dp.toPx() }
                    .then(if (h1) Modifier.semantics { heading() } else Modifier),
            )
        } else {
            Spacer(Modifier.weight(1f))
        }
        actions()
    }
}

/** The large title: "Your devices" at display size, with the finding line under it. */
@Composable
fun LargeTitle(title: String, line: String?, modifier: Modifier = Modifier) {
    Column(modifier.fillMaxWidth().padding(top = 4.dp, bottom = 16.dp)) {
        Text(title, style = Tt.type.display, color = Tt.colors.ink, modifier = Modifier.semantics { heading() })
        if (!line.isNullOrEmpty()) Text(line, style = Tt.type.body, color = Tt.colors.ink2, modifier = Modifier.padding(top = 6.dp))
    }
}

/** A filled text field: 12 dp radius, paper-2, the label in meta above the value, a 2 dp focus ring. */
@Composable
fun TtTextField(
    value: String,
    onChange: (String) -> Unit,
    label: String,
    modifier: Modifier = Modifier,
    placeholder: String? = null,
    singleLine: Boolean = true,
    minLines: Int = 1,
    enabled: Boolean = true,
    keyboardType: KeyboardType = KeyboardType.Text,
    capitalization: KeyboardCapitalization = KeyboardCapitalization.Sentences,
    autoCorrect: Boolean = true,
    imeAction: ImeAction = ImeAction.Done,
    onIme: () -> Unit = {},
    onPaper: Boolean = false,
    isError: Boolean = false,
    trailing: (@Composable () -> Unit)? = null,
) {
    val c = Tt.colors
    var focused by remember { mutableStateOf(false) }
    val ring = when {
        isError -> c.danger
        focused -> c.focus
        else -> Color.Transparent
    }
    Row(
        modifier
            .fillMaxWidth()
            .clip(Tt.r12)
            .background(if (onPaper) c.paper2 else c.paper)
            .border(2.dp, ring, Tt.r12)
            .padding(start = 16.dp, end = if (trailing != null) 4.dp else 16.dp, top = 8.dp, bottom = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f)) {
            Text(label, style = Tt.type.meta, color = if (isError) c.danger else c.ink2)
            Box {
                if (value.isEmpty() && placeholder != null) Text(placeholder, style = Tt.type.bodyLarge, color = c.ink3, maxLines = minLines.coerceAtLeast(1))
                BasicTextField(
                    value = value,
                    onValueChange = onChange,
                    enabled = enabled,
                    singleLine = singleLine,
                    minLines = minLines,
                    textStyle = Tt.type.bodyLarge.copy(color = c.ink),
                    cursorBrush = SolidColor(c.accent),
                    keyboardOptions = KeyboardOptions(capitalization = capitalization, autoCorrectEnabled = autoCorrect, keyboardType = keyboardType, imeAction = imeAction),
                    keyboardActions = KeyboardActions(onAny = { onIme() }),
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(top = 2.dp, bottom = 4.dp)
                        .onFocusChanged { focused = it.isFocused }
                        .semantics { contentDescription = label },
                )
            }
        }
        trailing?.invoke()
    }
}

/** The search field: a 52 dp paper pill with a search icon, and a clear button once there is text. */
@Composable
fun SearchField(value: String, onChange: (String) -> Unit, placeholder: String, modifier: Modifier = Modifier) {
    val c = Tt.colors
    var focused by remember { mutableStateOf(false) }
    Row(
        modifier
            .fillMaxWidth()
            .height(52.dp)
            .clip(Tt.pill)
            .background(c.paper)
            .border(2.dp, if (focused) c.focus else Color.Transparent, Tt.pill)
            .padding(start = 16.dp, end = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(TtIcons.Search, null, tint = c.ink, modifier = Modifier.size(20.dp))
        Spacer(Modifier.width(10.dp))
        Box(Modifier.weight(1f)) {
            if (value.isEmpty()) Text(placeholder, style = Tt.type.bodyLarge, color = c.ink2, maxLines = 1, overflow = TextOverflow.Ellipsis)
            BasicTextField(
                value = value, onValueChange = onChange, singleLine = true,
                textStyle = Tt.type.bodyLarge.copy(color = c.ink),
                cursorBrush = SolidColor(c.accent),
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
                modifier = Modifier.fillMaxWidth().onFocusChanged { focused = it.isFocused }.semantics { contentDescription = placeholder },
            )
        }
        if (value.isNotEmpty()) TtIconButton(TtIcons.Close, "Clear the search", { onChange("") }, tint = c.ink2)
    }
}

/** A 4 dp progress line: the accent fill on a track. */
@Composable
fun ProgressLine(fraction: Float, modifier: Modifier = Modifier, color: Color = Tt.colors.accent, track: Color = Tt.colors.paper3) {
    val reduced = LocalReducedMotion.current
    val p by animateFloatAsState(fraction.coerceIn(0f, 1f), tween(if (reduced) 0 else 240), label = "progress")
    Box(
        modifier.fillMaxWidth().height(4.dp).clip(Tt.pill).background(track)
            .drawBehind { drawRoundRect(color, Offset.Zero, Size(size.width * p, size.height), CornerRadius(size.height / 2)) },
    )
}

/** The AxiHub mark: four nodes on a rhombus. */
@Composable
fun BrandMark(modifier: Modifier = Modifier, size: Dp = 24.dp, color: Color = Tt.colors.ink) {
    Icon(TtIcons.Hub, null, tint = color, modifier = modifier.size(size))
}

/** A small round spinner for live searches (the only things that loop, with progress and ringing). */
@Composable
fun SearchSpinner(modifier: Modifier = Modifier, size: Dp = 14.dp, color: Color = Tt.colors.ink2) {
    val reduced = LocalReducedMotion.current
    if (reduced) {
        Canvas(modifier.size(size)) { drawCircle(color, style = Stroke(1.5.dp.toPx())) }
    } else {
        androidx.compose.material3.CircularProgressIndicator(modifier.size(size), color = color, strokeWidth = 1.5.dp, strokeCap = StrokeCap.Round)
    }
}
