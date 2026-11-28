package dev.axihub.ui.device

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.RoundRect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.unit.dp
import dev.axihub.ui.theme.Physical
import dev.axihub.ui.theme.Tt
import dev.axihub.ui.theme.TtColors
import kotlin.math.cos
import kotlin.math.sin

/** The glass's size in dp, handed to the face. */
data class Glass(val w: Float, val h: Float)

/**
 * A device drawn as the object it is (DESIGN.md section 3), composed from its millimetre spec
 * and fitted into the space it is given, standing on the bottom edge. Parts take their colours
 * from the tokens; in dark every part gets a 1 dp rim light so a black laptop keeps its
 * silhouette on a dark desk.
 *
 * [lift] raises the body (dp) and spreads its contact shadow, so it looks raised, not moved;
 * [rock] tilts it around a point at 85% of its height (ringing). A [ghost] is a device found but
 * not paired: outlines only, no face, no shadow; [ghostHot] turns the outline accent.
 * [face] is drawn inside the glass, which is dark in both themes: glass is glass.
 */
@Composable
fun DeviceObject(
    spec: ModelSpec,
    modifier: Modifier = Modifier,
    ghost: Boolean = false,
    ghostHot: Boolean = false,
    shadow: Boolean = true,
    lift: () -> Float = { 0f },
    rock: () -> Float = { 0f },
    asleep: Boolean = false,
    offline: Boolean = asleep,
    glassTint: Color? = null,
    /** The faint reflection on the glass; off over a live screen, which is the device's own picture. */
    glare: Boolean = true,
    face: (@Composable (Glass) -> Unit)? = null,
) {
    val c = Tt.colors
    BoxWithConstraints(modifier, contentAlignment = Alignment.BottomCenter) {
        val g = remember(spec, maxWidth, maxHeight) { Models.fit(spec, maxWidth.value, maxHeight.value) }
        Box(
            Modifier
                .size(g.w.dp, g.h.dp)
                .drawBehind { if (shadow && !ghost) drawShadow(spec, c, lift()) },
        ) {
            Box(
                Modifier
                    .matchParentSize()
                    .graphicsLayer {
                        translationY = -lift() * density
                        rotationZ = rock()
                        transformOrigin = TransformOrigin(0.5f, 0.85f)
                    },
            ) {
                Canvas(Modifier.matchParentSize()) { drawParts(g, c, ghost, ghostHot, offline) }
                val sc = g.screen
                val glassShape = RoundedCornerShape(g.screenR.dp)
                Box(
                    Modifier
                        .offset(sc.x.dp, sc.y.dp)
                        .size(sc.w.dp, sc.h.dp)
                        .clip(glassShape)
                        .then(if (ghost) Modifier else Modifier.background(glassTint ?: c.glass)),
                ) {
                    if (!ghost) {
                        face?.invoke(Glass(sc.w, sc.h))
                        if (glare) Canvas(Modifier.fillMaxSize()) { drawGlare(asleep) }
                    }
                }
                Canvas(Modifier.matchParentSize()) {
                    if (ghost) {
                        val s = density
                        val corner = g.screenR * s
                        drawRoundRect(
                            if (ghostHot) c.accent else c.ink3, Offset(sc.x * s, sc.y * s), Size(sc.w * s, sc.h * s),
                            CornerRadius(corner), style = Stroke(1f * s),
                        )
                    } else {
                        drawPunch(g)
                    }
                }
            }
        }
    }
}

// ---- Shadows (DESIGN.md 3.5) ----

private fun DrawScope.drawShadow(spec: ModelSpec, c: TtColors, liftDp: Float) {
    val w = size.width
    val cw = w * (if (spec.kind == Kind.DESKTOP) 0.98f else 0.92f)
    val ch = (cw * 0.07f).coerceIn(6f * density, 26f * density)
    val spread = 1f + 0.012f * liftDp
    val fade = (1f - 0.03f * liftDp).coerceIn(0.2f, 1f)
    val center = Offset(w / 2f, size.height)
    ellipse(center, cw * 1.35f * spread, ch * 3.2f * spread, c.ambient.copy(alpha = c.ambient.alpha * fade))
    ellipse(center, cw * spread, ch * spread, c.contact.copy(alpha = c.contact.alpha * fade))
}

/** A radial falloff squashed into an ellipse: the only gradient-like thing besides the glass's reflection. */
private fun DrawScope.ellipse(center: Offset, w: Float, h: Float, color: Color) {
    if (w <= 0f || h <= 0f) return
    val r = w / 2f
    scale(1f, h / w, pivot = center) {
        drawCircle(Brush.radialGradient(listOf(color, color.copy(alpha = 0f)), center, r), r, center)
    }
}

// ---- Parts (devices.js create) ----

private fun DrawScope.drawParts(g: Geometry, c: TtColors, ghost: Boolean, hot: Boolean, offline: Boolean) {
    val m = g.spec
    val s = g.s * density
    val b = Models.box(m)
    val fx = b.frameX
    val top = b.frameY
    val fw = m.frameW
    val fh = m.frameH
    val outline = if (hot) c.accent else c.ink3
    val rim = c.rim

    fun color(body: Body) = when (body) {
        Body.GRAPHITE -> c.graphite
        Body.CARBON -> c.carbon
        Body.ALU -> c.alu
    }

    fun part(x: Float, y: Float, w: Float, h: Float, r: RadiiMm, fill: Color, edge: Color? = null, edgeW: Float = 1f, ghostFill: Color? = null) {
        val rr = RoundRect(
            x * s, y * s, (x + w) * s, (y + h) * s,
            CornerRadius(r.tl * s), CornerRadius(r.tr * s), CornerRadius(r.br * s), CornerRadius(r.bl * s),
        )
        val path = Path().apply { addRoundRect(rr) }
        if (ghost) {
            if (ghostFill != null) drawPath(path, ghostFill)
            drawPath(path, outline, style = Stroke(1.5f * density))
            return
        }
        drawPath(path, fill)
        if (edge != null) {
            val inset = edgeW * density / 2f
            val inner = RoundRect(
                rr.left + inset, rr.top + inset, rr.right - inset, rr.bottom - inset,
                CornerRadius((r.tl * s - inset).coerceAtLeast(0f)), CornerRadius((r.tr * s - inset).coerceAtLeast(0f)),
                CornerRadius((r.br * s - inset).coerceAtLeast(0f)), CornerRadius((r.bl * s - inset).coerceAtLeast(0f)),
            )
            drawPath(Path().apply { addRoundRect(inner) }, edge, style = Stroke(edgeW * density))
        }
        if (rim.alpha > 0f) drawPath(path, rim, style = Stroke(1f * density))
    }

    val bodyColor = color(m.body)
    when (m.kind) {
        Kind.DESKTOP -> {
            val t = m.tower!!
            val st = m.stand!!
            val footY = b.h - st.footH
            val tx = fw + t.gap
            val ty = b.h - t.h
            part(tx, ty, t.w, t.h, RadiiMm(3.2f), bodyColor, edge = Color.White.copy(alpha = 0.06f))
            if (!ghost) {
                // The power light, and the vent's slats.
                drawCircle(Physical.towerLed.copy(alpha = if (offline) 0.12f else 0.85f), 3f * s, Offset((tx + t.w / 2f) * s, (ty + 19f) * s))
                val vx = (tx + 22f) * s
                val vw = (t.w - 44f) * s
                var vy = (ty + t.h - 120f) * s
                val vEnd = vy + 84f * s
                val step = 5f * density
                while (vy < vEnd) {
                    drawRect(Color.White.copy(alpha = 0.07f), Offset(vx, vy), Size(vw, 1f * density))
                    vy += step
                }
            }
            part(fw / 2f - st.neckW / 2f, fh - 6f, st.neckW, footY - fh + 6f, RadiiMm(2f), c.alu, edge = null)
            part(fw / 2f - st.footW / 2f, footY, st.footW, st.footH, RadiiMm(2f, 2f, 5f, 5f), c.alu)
            if (!ghost) {
                // The aluminium catches the light along its top.
                drawRect(c.aluHi, Offset((fw / 2f - st.neckW / 2f) * s, (fh - 6f) * s), Size(st.neckW * s, 1f * density))
                drawRect(c.aluHi, Offset((fw / 2f - st.footW / 2f + 2f) * s, footY * s), Size((st.footW - 4f) * s, 1f * density))
            }
            part(0f, 0f, fw, fh, RadiiMm(m.corner), bodyColor, edge = Color.White.copy(alpha = 0.06f), ghostFill = c.wall)
            if (!ghost) {
                drawRoundRect(Color.White.copy(alpha = 0.14f), Offset((fw / 2f - 9f) * s, (fh - 11f) * s), Size(18f * s, 2.2f * s), CornerRadius(s))
            }
        }
        Kind.LAPTOP -> {
            val bs = m.base!!
            val bx = (b.w - bs.w) / 2f
            val by = b.h - bs.h
            m.commbar?.let { (cw, ch) -> part(fx + fw / 2f - cw / 2f, 0f, cw, ch + 3f, RadiiMm(2.4f, 2.4f, 0f, 0f), bodyColor) }
            part(fx, top, fw, fh, RadiiMm(m.corner, m.corner, 1f, 1f), bodyColor, edge = Color.White.copy(alpha = 0.06f), ghostFill = c.wall)
            part(bx, by, bs.w, bs.h, RadiiMm(1.6f, 1.6f, 5f, 5f), color(m.baseBody))
            if (!ghost) {
                drawRect(Color.White.copy(alpha = 0.10f), Offset(bx * s, by * s), Size(bs.w * s, 1f * density))
                val deck = if (m.baseBody == Body.ALU) 0.14f else 0.28f
                drawRoundRect(Color.Black.copy(alpha = deck), Offset((bx + 3f) * s, by * s), Size((bs.w - 6f) * s, bs.top * s), CornerRadius(s))
                drawRoundRect(Color.Black.copy(alpha = 0.25f), Offset((b.w / 2f - 30f) * s, (b.h - 3.2f) * s), Size(60f * s, 2.2f * s), CornerRadius(2f * s))
                if (m.trackpoint) {
                    drawOval(Physical.trackPoint, Offset((b.w / 2f - 2.4f) * s, (by + bs.top / 2f - 1.4f) * s), Size(4.8f * s, 2.8f * s))
                }
                if (m.logo) drawRoundRect(Color.White.copy(alpha = 0.10f), Offset((fx + 14f) * s, (top + fh - 10f) * s), Size(26f * s, 3f * s), CornerRadius(s))
            }
        }
        Kind.PHONE, Kind.TABLET -> {
            for (bt in m.buttons) {
                val fill = if (bt.slider) c.graphiteHi else bodyColor
                when (bt.side) {
                    'l' -> part(0f, top + bt.at, 1.4f, bt.len, RadiiMm(0.6f), fill)
                    'r' -> part(fx + fw - 0.4f, top + bt.at, 1.4f, bt.len, RadiiMm(0.6f), fill)
                    't' -> part(fx + bt.at, 0f, bt.len, 1.6f, RadiiMm(0.6f), fill)
                }
            }
            part(fx, top, fw, fh, RadiiMm(m.corner), bodyColor, edge = c.graphiteHi, edgeW = 1.5f, ghostFill = c.wall)
        }
    }
    m.cam?.let { cam ->
        if (!ghost) {
            val center = Offset((fx + fw / 2f) * s, (top + cam.y) * s)
            drawCircle(Physical.camera, cam.d / 2f * s, center)
            drawCircle(Color.White.copy(alpha = 0.10f), cam.d / 2f * s, center, style = Stroke(1f * density))
        }
    }
}

/** Corner radii in mm: top left, top right, bottom right, bottom left. */
private data class RadiiMm(val tl: Float, val tr: Float, val br: Float, val bl: Float) {
    constructor(all: Float) : this(all, all, all, all)
}

/** The punch-hole camera stays drawn over the face, as on the real phone. */
private fun DrawScope.drawPunch(g: Geometry) {
    val p = g.spec.punch ?: return
    val s = g.s * density
    val center = Offset((g.screen.x + g.screen.w / 2f) * density, (g.screen.y + (p.y - g.spec.bezel.t) * g.s) * density)
    drawCircle(Physical.punch, p.d / 2f * s, center)
    drawCircle(Color(0xFF1C1D20), p.d / 2f * s, center, style = Stroke(1f * density))
}

/**
 * The faint diagonal reflection on dark glass (the one gradient-like thing the design allows):
 * a band at 118 degrees between 38% and 52% of the glass, stronger when the device is asleep.
 */
private fun DrawScope.drawGlare(asleep: Boolean) {
    val angle = Math.toRadians(118.0)
    val dx = sin(angle).toFloat()
    val dy = -cos(angle).toFloat()
    val len = kotlin.math.abs(size.width * dx) + kotlin.math.abs(size.height * dy)
    val cx = size.width / 2f
    val cy = size.height / 2f
    val start = Offset(cx - dx * len / 2f, cy - dy * len / 2f)
    val end = Offset(cx + dx * len / 2f, cy + dy * len / 2f)
    val (a, from, to) = if (asleep) Triple(0.09f, 0.36f, 0.54f) else Triple(0.05f * 0.55f, 0.38f, 0.52f)
    val clear = Color.White.copy(alpha = 0f)
    val lit = Color.White.copy(alpha = a)
    drawRect(
        Brush.linearGradient(
            0f to clear, from to clear, from to lit, to to lit, to to clear, 1f to clear,
            start = start, end = end,
        ),
    )
    // The glass's own edge.
    drawRect(Color.Black, style = Stroke(1f * density))
}
