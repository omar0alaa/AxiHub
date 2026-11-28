package dev.axihub.ui.device

import androidx.compose.animation.core.Animatable
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.axihub.ui.theme.LocalReducedMotion
import dev.axihub.ui.theme.Springs
import dev.axihub.ui.theme.Tt
import dev.axihub.ui.theme.TtIcons
import kotlin.math.max
import kotlin.math.roundToInt

/** One device standing on a desk band. */
data class BandItem(
    val key: String,
    val spec: ModelSpec,
    val data: FaceData? = null,
    val mode: FaceMode = FaceMode.Idle,
    val tag: String? = null,
    val sub: String? = null,
    val ghost: Boolean = false,
    /** Opens it. Null: not a button. */
    val onClick: (() -> Unit)? = null,
    /** What TalkBack says for the object, face included. */
    val label: String? = null,
    val clickLabel: String? = null,
    val disabled: Boolean = false,
    /** Drops onto the desk when it first appears (a device just paired). */
    val arrive: Boolean = false,
    /** Extra modifier on the object (the shared element of the pick-up). */
    val objectModifier: Modifier = Modifier,
    val lift: () -> Float = { 0f },
    val rock: () -> Float = { 0f },
)

/** The empty place where the next device will stand: the only "add" on home. */
data class Footprint(val label: String, val onClick: (() -> Unit)?, val a11y: String = "Add a device")

/**
 * The desk band (spec/android.md section 3): the wall above a horizon, the desk below, every
 * device standing on it at one shared scale k (pixels per mm = k / sqrt(diagonal)), placards
 * under them, and the footprint at the end of the row. k is the largest value at which the row
 * fits the width (minus [pad] and [gap]s) and the tallest object fits [objectHeight].
 */
@Composable
fun DeskBand(
    items: List<BandItem>,
    height: Dp,
    objectHeight: Dp,
    horizon: Dp,
    modifier: Modifier = Modifier,
    pad: Dp = 16.dp,
    gap: Dp = 12.dp,
    footprint: Footprint? = null,
    /** A self-contained band shows the desk's front edge, so it reads as a desk, not a slab. */
    edge: Boolean = false,
    centerTags: Boolean = false,
    largeTags: Boolean = false,
    /** Hide placards (font scale 1.3 and above), keeping only the one marked [keepTag]. */
    hideTags: Boolean = false,
    keepTag: String? = null,
    maxWidth: Dp = Dp.Unspecified,
    depth: Dp = 10.dp,
) {
    val c = Tt.colors
    BoxWithConstraints(modifier.fillMaxWidth().height(height)) {
        val width = if (maxWidth != Dp.Unspecified) minOf(this.maxWidth, maxWidth) else this.maxWidth
        val units = items.map { Models.measure(it.spec, 1f) }
        val phoneUnit = Models.measure(Models.GENERIC_PHONE, 1f)
        val addUnit = if (footprint != null) phoneUnit.w * 1.7f else 0f
        val gaps = (items.size - 1 + (if (footprint != null) 1 else 0)).coerceAtLeast(0) * gap.value
        val sumW = units.sumOf { it.w.toDouble() }.toFloat() + addUnit
        val maxH = units.maxOfOrNull { it.h } ?: 1f
        val k = minOf((width.value - pad.value * 2 - gaps) / sumW.coerceAtLeast(1f), objectHeight.value / maxH).coerceAtLeast(1f)
        val base = horizon + depth

        // The room: wall, desk, the lip of light along the desk's back edge, its front edge.
        Canvas(Modifier.matchParentSize()) {
            drawRect(c.wall)
            val hz = horizon.toPx()
            drawRect(c.desk, Offset(0f, hz), Size(size.width, size.height - hz))
            drawRect(c.deskLip, Offset(0f, hz), Size(size.width, 1.dp.toPx()))
            if (edge) drawRect(c.deskEdge, Offset(0f, size.height - 14.dp.toPx()), Size(size.width, 14.dp.toPx()))
        }

        val geos = items.map { Models.measure(it.spec, k) }
        val footW = addUnit * k
        val footH = max(22f, footW * 0.36f)
        val rowW = geos.sumOf { it.w.toDouble() }.toFloat() + gaps + (if (footprint != null) footW else 0f)
        var x = (this.maxWidth.value - rowW) / 2f
        // Each placard keeps to its own column: half-way to each neighbour's centre, less a little,
        // so names never run into each other ("This phone Study PC").
        val lefts = FloatArray(items.size)
        run {
            var cx = x
            for (i in items.indices) { lefts[i] = cx; cx += geos[i].w + gap.value }
        }
        val centers = items.indices.map { lefts[it] + geos[it].w / 2f } + listOfNotNull(if (footprint != null) lefts.lastOrNull()?.let { it + geos.last().w + gap.value + footW / 2f } ?: (x + footW / 2f) else null)
        val bandW = this.maxWidth.value
        // The names' natural widths: a short neighbour lends its room to a long name, and only
        // when two do not fit side by side is the space split in proportion (then ellipsised).
        val measurer = rememberTextMeasurer()
        val density = LocalDensity.current.density
        val tagStyle = if (largeTags) Tt.type.bodyStrong else Tt.type.metaStrong
        val widths = (items.map { it.tag.orEmpty() } + listOfNotNull(footprint?.label)).map { s ->
            if (s.isEmpty()) 0f else measurer.measure(s, tagStyle).size.width / density
        }
        val bounds = FloatArray((centers.size - 1).coerceAtLeast(0)) { i ->
            val space = centers[i + 1] - centers[i]
            if ((widths[i] + widths[i + 1]) / 2f + 8f <= space) {
                // Both fit: the boundary is the middle of the free space between them.
                centers[i] + widths[i] / 2f + (space - (widths[i] + widths[i + 1]) / 2f) / 2f
            } else {
                centers[i] + space * widths[i] / (widths[i] + widths[i + 1]).coerceAtLeast(1f)
            }
        }
        items.forEachIndexed { i, item ->
            val g = geos[i]
            val colLeft = if (i == 0) 2f else bounds[i - 1] + 3f
            val colRight = if (i < bounds.size) bounds[i] - 3f else bandW - 2f
            val showTag = !hideTags || item.key == keepTag
            Slot(item, g, Modifier.offset(x.dp, (base.value - g.h).dp), if (showTag) (colLeft - x) to (colRight - x) else null, largeTags)
            x += g.w + gap.value
        }
        if (footprint != null) {
            FootprintShape(
                footprint, footW, footH,
                Modifier.offset(x.dp, (base.value - footH * 0.58f).dp),
                tag = !hideTags, centerTag = centerTags, largeTag = largeTags,
            )
        }
    }
}

@Composable
private fun Slot(item: BandItem, g: Geometry, position: Modifier, column: Pair<Float, Float>?, largeTag: Boolean) {
    val c = Tt.colors
    val reduced = LocalReducedMotion.current
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    // A new device drops onto the desk (bouncy, from 46 dp above, its shadow growing in).
    val drop = remember { Animatable(if (item.arrive && !reduced) 1f else 0f) }
    LaunchedEffect(item.key, item.arrive) {
        if (item.arrive && !reduced) drop.animateTo(0f, Springs.bouncy())
    }
    val click = item.onClick
    Box(
        position
            .size(g.w.dp, g.h.dp)
            .then(
                if (click != null) {
                    Modifier
                        .clickable(interaction, indication = null, enabled = !item.disabled, role = Role.Button, onClickLabel = item.clickLabel, onClick = click)
                } else Modifier,
            )
            .semantics(mergeDescendants = true) {
                if (item.label != null) contentDescription = item.label
            },
    ) {
        DeviceObject(
            spec = item.spec,
            modifier = item.objectModifier.size(g.w.dp, g.h.dp).clearAndSetSemantics { }
                .graphicsLayer {
                    translationY = -46.dp.toPx() * drop.value
                    // A device that cannot take what is offered stands back a little.
                    alpha = (1f - drop.value) * (if (item.disabled) 0.75f else 1f)
                    val s = if (pressed) 0.98f else 1f
                    scaleX = s; scaleY = s
                },
            ghost = item.ghost,
            lift = { item.lift() + if (pressed) 3f else 0f },
            rock = item.rock,
            asleep = item.mode == FaceMode.Asleep,
            face = item.data?.let { data -> { glass -> Face(data, item.mode, glass) } },
        )
        if (column != null && item.tag != null) {
            Placard(item.tag, item.sub, column, largeTag, ink = if (item.disabled) c.ink2 else c.ink)
        }
    }
}

/**
 * The name (and on the tablet a state line) under an object, placed without taking space:
 * centred on the object, kept inside its [column] (slot-local dp), ellipsised to fit it.
 */
@Composable
private fun Placard(tag: String, sub: String?, column: Pair<Float, Float>, large: Boolean, ink: androidx.compose.ui.graphics.Color) {
    val c = Tt.colors
    val t = Tt.type
    Column(
        Modifier
            .clearAndSetSemantics { }
            .placardBelow(10.dp, column),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Text(tag, style = if (large) t.bodyStrong else t.metaStrong, color = ink, maxLines = 1, overflow = TextOverflow.Ellipsis, textAlign = TextAlign.Center)
        if (sub != null) Text(sub, style = t.meta, color = c.ink2, maxLines = 1, overflow = TextOverflow.Ellipsis, textAlign = TextAlign.Center)
    }
}

/** Places a placard under its object, centred on it but clamped into its column [left, right] (dp, slot-local). */
private fun Modifier.placardBelow(gap: Dp, column: Pair<Float, Float>): Modifier = layout { measurable, constraints ->
    val left = column.first.dp.roundToPx()
    val right = column.second.dp.roundToPx()
    val p = measurable.measure(Constraints(maxWidth = (right - left).coerceAtLeast(24.dp.roundToPx())))
    layout(constraints.maxWidth, constraints.maxHeight) {
        val centred = (constraints.maxWidth - p.width) / 2
        val x = centred.coerceIn(left, (right - p.width).coerceAtLeast(left))
        p.place(x, constraints.maxHeight + gap.roundToPx())
    }
}

/** Places a child under its parent's bottom edge without adding to the parent's size. */
private fun Modifier.below(gap: Dp, align: Alignment.Horizontal): Modifier = layout { measurable, constraints ->
    val p = measurable.measure(Constraints())
    layout(constraints.maxWidth, constraints.maxHeight) {
        val x = when (align) {
            Alignment.Start -> 0
            Alignment.End -> constraints.maxWidth - p.width
            else -> (constraints.maxWidth - p.width) / 2
        }
        p.place(x, constraints.maxHeight + gap.roundToPx())
    }
}

@Composable
private fun FootprintShape(fp: Footprint, w: Float, h: Float, position: Modifier, tag: Boolean, centerTag: Boolean, largeTag: Boolean) {
    val c = Tt.colors
    val t = Tt.type
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    // At least 48 x 48 to touch, even when drawn smaller.
    val touchW = max(w, 48f)
    val touchH = max(h, 48f)
    Box(
        position
            .offset(((w - touchW) / 2f).dp, ((h - touchH) / 2f).dp)
            .size(touchW.dp, touchH.dp)
            .then(
                if (fp.onClick != null) Modifier.clickable(interaction, indication = null, role = Role.Button, onClick = fp.onClick)
                else Modifier,
            )
            .semantics(mergeDescendants = true) { contentDescription = fp.a11y; if (fp.onClick != null) role = Role.Button },
        contentAlignment = Alignment.Center,
    ) {
        Box(
            Modifier
                .size(w.dp, h.dp)
                .graphicsLayer { val s = if (pressed) 0.96f else 1f; scaleX = s; scaleY = s }
                .drawBehind {
                    val stroke = 1.5.dp.toPx()
                    drawOval(
                        if (pressed) c.accent else c.ink3,
                        topLeft = Offset(stroke / 2, stroke / 2), size = Size(size.width - stroke, size.height - stroke),
                        style = Stroke(stroke, pathEffect = PathEffect.dashPathEffect(floatArrayOf(4.dp.toPx(), 3.dp.toPx()))),
                    )
                },
            contentAlignment = Alignment.Center,
        ) {
            Icon(TtIcons.Plus, null, tint = c.ink2, modifier = Modifier.size((h * 0.55f).coerceIn(16f, 26f).dp))
            if (tag) {
                Text(
                    fp.label, style = if (largeTag) t.bodyStrong else t.metaStrong, color = c.ink2, maxLines = 1,
                    modifier = Modifier.clearAndSetSemantics { }.below(6.dp, if (centerTag) Alignment.CenterHorizontally else Alignment.End),
                )
            }
        }
    }
}

/** Whether placards fit: at font scale 1.3 and above the band keeps only this device's. */
@Composable
fun bandTagsHidden(): Boolean = LocalDensity.current.fontScale >= 1.3f
