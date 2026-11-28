package dev.axihub.ui.device

import androidx.compose.animation.Crossfade
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp
import dev.axihub.ui.theme.Bricolage
import dev.axihub.ui.theme.LocalReducedMotion
import dev.axihub.ui.theme.Physical
import dev.axihub.ui.theme.Springs
import dev.axihub.ui.theme.Tt
import dev.axihub.ui.theme.TtIcons

/**
 * Loads an app's icon for a face or a slip (the PNG the hub cached for a notification), or null
 * while it has not arrived. Provided by the app shell; faces fall back to a coloured monogram.
 */
val LocalAppIcons = staticCompositionLocalOf<@Composable (String?) -> ImageBitmap?> { { null } }

/** One base size per density, in "face pixels"; ems below are multiples of it. */
private class FaceScale(val base: Float, val fontScale: Float) {
    /** Face text follows the user's font size only up to 1.3x, or it clips inside the glass. */
    fun sp(em: Float): TextUnit = (base * em * minOf(fontScale, 1.3f) / fontScale).sp
    fun dp(em: Float): Dp = (base * em * minOf(fontScale, 1.3f)).dp
}

private val LocalFace = staticCompositionLocalOf { FaceScale(12f, 1f) }

private fun faceStyle(size: TextUnit, weight: Int, color: Color, opsz: Float = 14f) = TextStyle(
    fontFamily = Bricolage.family(weight, opsz), fontWeight = FontWeight(weight), fontSize = size, color = color,
    lineHeight = 1.2.em, fontFeatureSettings = "tnum",
)

/**
 * The face: dark glass carrying only what AxiHub knows (DESIGN.md section 4). Its layout comes
 * from the glass size ([FaceLogic.density]); state changes crossfade over 200 ms. Never a clock,
 * a wallpaper or a fake screen.
 */
@OptIn(androidx.compose.animation.ExperimentalAnimationApi::class) // Transition.Crossfade's contentKey
@Composable
fun Face(data: FaceData, mode: FaceMode, glass: Glass) {
    val den = FaceLogic.density(glass.w, glass.h)
    val fontScale = LocalDensity.current.fontScale
    val base = when {
        den.quiet -> 9f
        den.step == Density.XS -> 11f
        den.step == Density.S -> 12f
        den.step == Density.M -> 13f
        else -> FaceLogic.largeBaseSp(glass.w, glass.h, den.portrait)
    }.let { b ->
        // The smallest glass (a phone on the phone's desk band) takes the battery at a size that
        // fits its width, rather than clipping it.
        if (den.step == Density.XS && data.battery != null) minOf(b, FaceLogic.xsFit(glass.w, data.battery)) else b
    }
    val reduced = LocalReducedMotion.current
    val tint = when (mode) {
        FaceMode.Ringing, is FaceMode.Call -> Physical.ringingGlass
        FaceMode.Consent -> Physical.consentGlass
        is FaceMode.Drop -> if (mode.over) Physical.dropTint else Color.Transparent
        else -> Color.Transparent
    }
    CompositionLocalProvider(LocalFace provides FaceScale(base, fontScale)) {
        // Fades between kinds of face; the face that fades out keeps drawing its own mode.
        androidx.compose.animation.core.updateTransition(mode to tint, label = "face").Crossfade(
            animationSpec = tween(if (reduced) 0 else Springs.FACE_FADE_MS),
            contentKey = { it.first::class },
        ) { (m, t) ->
            Box(Modifier.fillMaxSize().background(t)) { FaceContent(data, m, den) }
        }
    }
}

@Composable
private fun FaceContent(data: FaceData, mode: FaceMode, den: FaceDensity) {
    val c = Tt.colors
    val f = LocalFace.current
    val pad = when {
        den.quiet -> Modifier.padding(horizontal = f.dp(0.6f), vertical = f.dp(0.45f))
        den.step == Density.XS -> Modifier.padding(6.dp)
        den.step == Density.S -> Modifier.padding(horizontal = 8.dp, vertical = 10.dp)
        den.step == Density.M -> Modifier.padding(horizontal = 12.dp, vertical = 14.dp)
        den.portrait -> Modifier.padding(start = 22.dp, end = 22.dp, top = 44.dp, bottom = 26.dp)
        else -> Modifier.padding(horizontal = 22.dp, vertical = 26.dp)
    }
    val small = den.step == Density.XS || den.step == Density.S
    val big = !small
    when (mode) {
        FaceMode.Asleep -> Center(pad) {
            FIcon(TtIcons.FMoon, 1.5f, c.faceInk3)
            // The narrowest glass (a phone on the phone's band) keeps the moon alone.
            if (!(den.step == Density.XS && den.portrait)) Word("Asleep", c.faceInk3)
            if (den.step != Density.XS && data.asleepSince != null) Sub("since ${data.asleepSince}", c.faceInk3)
            if (big && data.battery != null) Sub("${data.battery}% when last seen", c.faceInk3)
        }
        is FaceMode.Drop -> Center(pad) {
            FIcon(TtIcons.FDown, 1.7f, c.faceInk)
            Word(if (mode.over) "Release to send" else "Drop to send", c.faceInk)
        }
        is FaceMode.Refuse -> Center(pad) {
            FIcon(TtIcons.FBlock, 1.7f, c.faceInk3)
            Word(mode.reason, c.faceInk3)
        }
        is FaceMode.Receiving -> Center(pad) {
            Row(verticalAlignment = Alignment.Bottom) {
                Text("${(mode.progress * 100).toInt()}", style = faceStyle(f.sp(bigNumber(den)), if (den.step == Density.L) 300 else 400, c.faceInk, 96f), maxLines = 1)
                Text("%", style = faceStyle(f.sp(1.05f), 400, c.faceInk2), modifier = Modifier.padding(bottom = f.dp(0.12f)))
            }
            if (den.step != Density.XS) Sub(mode.file, c.faceInk2, ellipsis = true)
            ProgressLine(mode.progress, Modifier.fillMaxWidth(0.72f))
        }
        is FaceMode.Sent -> Center(pad) {
            FIcon(TtIcons.FCheck, 1.8f, Physical.sentCheck)
            Word(if (mode.received || data.role == FaceRole.SELF) "Received" else "Sent", c.faceInk)
            if (den.step != Density.XS) Sub(mode.file, c.faceInk2, ellipsis = true)
        }
        FaceMode.Ringing -> Center(pad) {
            FIcon(TtIcons.FBell, 2f, Color.White)
            Word("Ringing", c.faceInk)
            if (big) Sub("Loud, even on silent", c.faceInk2)
        }
        is FaceMode.Call -> Center(pad) {
            FIcon(TtIcons.FPhone, 1.8f, Color.White)
            Word(if (small) "Call" else "Incoming call", c.faceInk)
            if (big) Sub(mode.name, c.faceInk2, ellipsis = true)
        }
        is FaceMode.InCall -> Center(pad) {
            FIcon(TtIcons.FPhone, 1.6f, Physical.sentCheck)
            val now = dev.axihub.ui.rememberNow(1_000)
            Word(mode.since?.let { dev.axihub.sync.CallWords.duration((now - it) / 1000) } ?: "On a call", c.faceInk)
            if (!small) Sub(mode.name, c.faceInk2, ellipsis = true)
        }
        FaceMode.Consent -> Center(pad) {
            FIcon(TtIcons.FScreenCheck, 1.6f, c.faceAccent)
            Word("Waiting for Allow", c.faceInk)
            if (big) Sub("Choose Entire screen, then Start", c.faceInk2)
        }
        FaceMode.Idle, FaceMode.Connecting -> Glance(data, mode == FaceMode.Connecting, den, pad)
    }
}

private fun bigNumber(den: FaceDensity) = when (den.step) {
    Density.XS -> 1.6f
    Density.S -> 2.3f
    Density.M -> 3.2f
    Density.L -> 4.4f
}

/** The glance: what an awake device's face shows. */
@Composable
private fun Glance(data: FaceData, connecting: Boolean, den: FaceDensity, pad: Modifier) {
    val c = Tt.colors
    val dim = if (connecting) 0.5f else 1f
    val small = den.step == Density.XS || den.step == Density.S
    when (data.role) {
        FaceRole.SELF -> Center(pad) {
            FIcon(TtIcons.Hub, 1.8f, c.faceInk)
            Word(data.selfWord, c.faceInk)
            if (!small) data.clip?.let { ClipChip(it, Modifier.padding(top = LocalFace.current.dp(0.3f))) }
        }
        FaceRole.COMPUTER -> Center(pad) {
            FIcon(TtIcons.Hub, if (small) 1.5f else 1.8f, c.faceInk)
            Word(if (connecting) "Connecting" else "Awake", c.faceInk)
            if (!small) {
                LinkLine(data.link, center = true)
                data.media?.let { MediaLine(it, center = true) }
                data.clip?.let { ClipChip(it, Modifier.padding(top = LocalFace.current.dp(0.3f))) }
            }
        }
        FaceRole.DEVICE -> when {
            den.step == Density.XS -> Center(pad) {
                Battery(data, den, dim)
                if (data.unreadCount > 0) CountDot(data.unreadCount)
            }
            den.step == Density.S -> Center(pad) {
                Battery(data, den, dim)
                if (data.unreadCount > 0) Stack(data, tiles = false, alpha = dim)
                if (connecting) Status("Connecting")
            }
            den.portrait -> PortraitGlance(data, connecting, den, pad, dim)
            else -> LandscapeGlance(data, connecting, den, pad, dim)
        }
    }
}

@Composable
private fun PortraitGlance(data: FaceData, connecting: Boolean, den: FaceDensity, pad: Modifier, dim: Float) {
    val f = LocalFace.current
    val c = Tt.colors
    val large = den.step == Density.L
    Column(Modifier.fillMaxSize().then(pad)) {
        LinkLine(data.link, center = false)
        Spacer(Modifier.fillMaxHeight(if (large) 0.06f else 0.1f))
        Column(verticalArrangement = Arrangement.spacedBy(f.dp(0.3f))) {
            Battery(data, den, dim)
            if (data.unreadCount > 0) Text("${data.unreadCount} new", style = faceStyle(f.sp(1f), 620, c.faceInk.copy(alpha = dim)))
        }
        val rows = if (large) data.unread.take(3) else data.unread.take(1)
        if (rows.isNotEmpty()) {
            Column(Modifier.padding(top = f.dp(0.9f)).weight(1f, fill = false), verticalArrangement = Arrangement.spacedBy(f.dp(if (large) 1f else 0.7f))) {
                for (n in rows) Note(n, withText = large, alpha = dim)
            }
        }
        Spacer(Modifier.weight(1f))
        data.media?.let { MediaLine(it, center = false, alpha = dim) }
        data.clip?.let { ClipChip(it, Modifier.padding(top = f.dp(0.6f)), alpha = dim) }
        if (connecting) Status("Connecting")
    }
}

@Composable
private fun LandscapeGlance(data: FaceData, connecting: Boolean, den: FaceDensity, pad: Modifier, dim: Float) {
    val f = LocalFace.current
    val c = Tt.colors
    val large = den.step == Density.L
    Row(Modifier.fillMaxSize().then(pad), horizontalArrangement = Arrangement.spacedBy(f.dp(1.2f))) {
        Column(Modifier.fillMaxHeight(), verticalArrangement = Arrangement.spacedBy(f.dp(0.35f))) {
            LinkLine(data.link, center = false)
            Spacer(Modifier.weight(1f))
            Battery(data, den, dim)
            if (data.charging && data.battery != null) Sub("Charging", c.faceInk2)
            if (connecting) Status("Connecting")
        }
        Column(Modifier.weight(1f).fillMaxHeight(), verticalArrangement = Arrangement.spacedBy(f.dp(0.55f), Alignment.Bottom)) {
            if (data.unreadCount > 0) Text("${data.unreadCount} new", style = faceStyle(f.sp(1f), 620, c.faceInk.copy(alpha = dim)))
            for (n in if (large) data.unread.take(3) else data.unread.take(1)) Note(n, withText = large, alpha = dim)
            data.media?.let { MediaLine(it, center = false, alpha = dim) }
            if (large) data.clip?.let { ClipChip(it, alpha = dim) }
        }
    }
}

// ---- Parts ----

@Composable
private fun Center(pad: Modifier, content: @Composable ColumnScope.() -> Unit) {
    val f = LocalFace.current
    Box(Modifier.fillMaxSize().then(pad), contentAlignment = Alignment.Center) {
        Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(f.dp(0.45f)), content = content)
    }
}

@Composable
private fun FIcon(icon: ImageVector, em: Float, tint: Color) {
    Icon(icon, contentDescription = null, tint = tint, modifier = Modifier.size(LocalFace.current.dp(em)))
}

@Composable
private fun Word(text: String, color: Color) {
    val f = LocalFace.current
    Text(text, style = faceStyle(f.sp(1.08f), 620, color), textAlign = TextAlign.Center, maxLines = 2, overflow = TextOverflow.Ellipsis)
}

@Composable
private fun Sub(text: String, color: Color, ellipsis: Boolean = false) {
    val f = LocalFace.current
    Text(
        text, style = faceStyle(f.sp(0.92f), 400, color), textAlign = TextAlign.Center,
        maxLines = if (ellipsis) 1 else 2, overflow = TextOverflow.Ellipsis,
    )
}

@Composable
private fun Status(text: String) {
    val f = LocalFace.current
    Text(text, style = faceStyle(f.sp(1f), 560, Tt.colors.faceInk2), modifier = Modifier.padding(top = f.dp(0.4f)), maxLines = 1)
}

@Composable
private fun Battery(data: FaceData, den: FaceDensity, alpha: Float) {
    val b = data.battery ?: return
    val f = LocalFace.current
    val c = Tt.colors
    val numberColor = (if (data.low) Physical.faceLow else c.faceInk).copy(alpha = alpha)
    Row(verticalAlignment = Alignment.Bottom) {
        Text(
            "$b",
            style = faceStyle(f.sp(bigNumber(den)), if (den.step == Density.L) 300 else 400, numberColor, 96f).copy(letterSpacing = (-0.02).em, lineHeight = 1.em),
            maxLines = 1,
        )
        Text("%", style = faceStyle(f.sp(1.05f), 400, c.faceInk2.copy(alpha = c.faceInk2.alpha * alpha)).copy(lineHeight = 1.em), modifier = Modifier.padding(bottom = f.dp(0.15f)))
        if (data.charging) {
            Icon(
                TtIcons.FBolt, contentDescription = null, tint = c.faceInk.copy(alpha = alpha),
                modifier = Modifier.padding(start = f.dp(0.2f), bottom = f.dp(0.25f)).size(f.dp(if (den.step == Density.L) 0.62f else 0.75f)),
            )
        }
    }
}

@Composable
private fun CountDot(n: Int) {
    val f = LocalFace.current
    val c = Tt.colors
    Box(
        Modifier.heightIn(min = f.dp(1.4f)).widthIn(min = f.dp(1.4f)).background(c.faceInk, RoundedCornerShape(50)).padding(horizontal = f.dp(0.35f)),
        contentAlignment = Alignment.Center,
    ) { Text("$n", style = faceStyle(f.sp(0.92f), 700, c.glass)) }
}

@Composable
private fun Stack(data: FaceData, tiles: Boolean, alpha: Float) {
    val f = LocalFace.current
    val c = Tt.colors
    Row(verticalAlignment = Alignment.CenterVertically) {
        if (tiles) {
            data.unread.take(3).forEachIndexed { i, n ->
                AppTile(n.appId, n.appName, n.icon, f.dp(1.35f), Modifier.offset(x = -f.dp(0.35f) * i), ring = true)
            }
            Spacer(Modifier.width(f.dp(0.4f)))
        }
        Text("${data.unreadCount}", style = faceStyle(f.sp(1f), 620, c.faceInk.copy(alpha = alpha)))
    }
}

@Composable
private fun Note(n: FaceNote, withText: Boolean, alpha: Float) {
    val f = LocalFace.current
    val c = Tt.colors
    Row(horizontalArrangement = Arrangement.spacedBy(f.dp(0.55f)), verticalAlignment = Alignment.Top) {
        if (n.isText) FaceAvatar(n.initials, f.dp(if (withText) 1.5f else 1.35f)) else AppTile(n.appId, n.appName, n.icon, f.dp(if (withText) 1.5f else 1.35f), ring = true)
        Column(verticalArrangement = Arrangement.spacedBy(f.dp(0.15f))) {
            Text(n.title, style = faceStyle(f.sp(1f), 600, c.faceInk.copy(alpha = alpha)), maxLines = 1, overflow = TextOverflow.Ellipsis)
            if (withText && n.text.isNotBlank()) {
                Text(n.text, style = faceStyle(f.sp(1f), 400, c.faceInk2.copy(alpha = c.faceInk2.alpha * alpha)), maxLines = 2, overflow = TextOverflow.Ellipsis)
            }
        }
    }
}

/** A text's round initials on the glass (#3A3B40, face ink, 650): two letters shrink to fit; a tiny one keeps one. */
@Composable
private fun FaceAvatar(initials: String?, size: Dp) {
    val c = Tt.colors
    Box(Modifier.size(size).background(Physical.faceAvatar, RoundedCornerShape(50)), contentAlignment = Alignment.Center) {
        if (initials == null) {
            Icon(TtIcons.Person, null, tint = c.faceInk2, modifier = Modifier.size(size * 0.62f))
        } else {
            val text = if (size < 16.dp) initials.take(1) else initials.take(2)
            val fontSize = with(LocalDensity.current) { (size * if (text.length > 1) 0.38f else 0.46f).toSp() }
            Text(text, style = TextStyle(fontFamily = Bricolage.family(650, 12f), fontWeight = FontWeight(650), fontSize = fontSize, color = c.faceInk, lineHeight = 1.em), maxLines = 1, softWrap = false)
        }
    }
}

/** What plays, as one quiet line (spec/phase3.md 8.1): a note glyph (paused: the pause glyph), the title, " · artist". */
@Composable
private fun MediaLine(m: FaceMedia, center: Boolean, alpha: Float = 1f) {
    val f = LocalFace.current
    val c = Tt.colors
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = if (center) Arrangement.Center else Arrangement.Start, modifier = Modifier.padding(top = f.dp(0.3f))) {
        Icon(if (m.paused) TtIcons.FPause else TtIcons.FNote, null, tint = c.faceInk2.copy(alpha = c.faceInk2.alpha * alpha), modifier = Modifier.size(f.dp(1f)))
        Spacer(Modifier.width(f.dp(0.4f)))
        Text(
            androidx.compose.ui.text.buildAnnotatedString {
                if (m.paused) append("Paused · ")
                pushStyle(androidx.compose.ui.text.SpanStyle(color = c.faceInk.copy(alpha = alpha), fontWeight = FontWeight(560)))
                append(m.title)
                pop()
                if (m.artist.isNotBlank()) append(" · " + m.artist)
            },
            style = faceStyle(f.sp(0.92f), 400, c.faceInk2.copy(alpha = c.faceInk2.alpha * alpha)), maxLines = 1, overflow = TextOverflow.Ellipsis,
        )
    }
}

@Composable
private fun LinkLine(link: FaceLink, center: Boolean) {
    val f = LocalFace.current
    val c = Tt.colors
    val (icon, text) = when (link) {
        FaceLink.None -> return
        is FaceLink.Network -> when (link.kind) {
            dev.axihub.core.NetworkKind.ETHERNET -> TtIcons.FEthernet
            dev.axihub.core.NetworkKind.CELLULAR -> TtIcons.FCell
            else -> TtIcons.FWifi
        } to link.label
        is FaceLink.Relay -> TtIcons.FRelay to ("Via relay" + (link.latencyMs?.let { " · $it ms" } ?: ""))
    }
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = if (center) Arrangement.Center else Arrangement.Start) {
        Icon(icon, null, tint = c.faceInk2, modifier = Modifier.size(f.dp(1.05f)))
        Spacer(Modifier.width(f.dp(0.35f)))
        Text(text, style = faceStyle(f.sp(0.92f), 400, c.faceInk2), maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

@Composable
private fun ClipChip(clip: FaceClip, modifier: Modifier = Modifier, alpha: Float = 1f) {
    val f = LocalFace.current
    val c = Tt.colors
    Row(
        modifier
            .background(Color.White.copy(alpha = 0.08f), RoundedCornerShape(f.dp(0.7f)))
            .padding(horizontal = f.dp(0.7f), vertical = f.dp(0.55f)),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(
            when (clip.kind) {
                ClipKind.IMAGE -> TtIcons.FImage
                ClipKind.LINK -> TtIcons.FLink
                ClipKind.TEXT -> TtIcons.FCopy
            },
            null, tint = c.faceInk2.copy(alpha = c.faceInk2.alpha * alpha), modifier = Modifier.size(f.dp(1.1f)),
        )
        Spacer(Modifier.width(f.dp(0.45f)))
        Text(clip.short, style = faceStyle(f.sp(1f), 400, c.faceInk2.copy(alpha = c.faceInk2.alpha * alpha)), maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

@Composable
private fun ProgressLine(fraction: Float, modifier: Modifier = Modifier) {
    val c = Tt.colors
    val reduced = LocalReducedMotion.current
    val p by animateFloatAsState(fraction.coerceIn(0f, 1f), if (reduced) tween(0) else tween(240), label = "face-progress")
    Box(
        modifier.padding(top = 4.dp).height(4.dp).clip(RoundedCornerShape(2.dp)).background(Color.White.copy(alpha = 0.16f))
            .drawBehind { drawRoundRect(c.faceInk, Offset.Zero, Size(size.width * p, size.height), CornerRadius(2.dp.toPx())) },
    )
}

// ---- App tiles: the notification icon's colour, or a monogram on a known colour ----

private data class TileColors(val bg: Color, val fg: Color)

/** Colours for apps whose icon has not arrived (the prototype's `apps` table); others get a muted hue from their id. */
private val KNOWN = mapOf(
    "com.whatsapp" to TileColors(Color(0xFF25D366), Color(0xFF04331A)),
    "com.google.android.apps.messaging" to TileColors(Color(0xFF3D7BF7), Color.White),
    "com.android.mms" to TileColors(Color(0xFF3D7BF7), Color.White),
    "com.google.android.gm" to TileColors(Color(0xFFEA4335), Color.White),
    "com.google.android.calendar" to TileColors(Color.White, Color(0xFF1A73E8)),
    "org.telegram.messenger" to TileColors(Color(0xFF2AABEE), Color.White),
    "com.slack" to TileColors(Color(0xFF4A154B), Color.White),
    "com.spotify.music" to TileColors(Color(0xFF1ED760), Color(0xFF0B0B0B)),
    "com.github.android" to TileColors(Color(0xFF1F2328), Color.White),
    "com.instagram.android" to TileColors(Color(0xFFC13584), Color.White),
    "com.google.android.youtube" to TileColors(Color(0xFFFF0033), Color.White),
)

private val MUTED = listOf(0xFF5B6B8C, 0xFF6B8C5B, 0xFF8C6B5B, 0xFF7A5B8C, 0xFF5B8C86, 0xFF8C7F5B, 0xFF8C5B6F, 0xFF4F6F7F)

private fun tileColors(appId: String): TileColors =
    KNOWN[appId] ?: TileColors(Color(MUTED[Math.floorMod(appId.hashCode(), MUTED.size)]), Color.White)

fun monogram(name: String): String {
    val words = name.trim().split(Regex("\\s+")).filter { it.isNotEmpty() }
    return when {
        words.isEmpty() -> "?"
        else -> words[0].take(1).uppercase()
    }
}

/**
 * An app's tile: its real icon when the hub has it, else its initial on the app's colour.
 * [ring]: a 1.5 dp glass-coloured ring, so overlapping tiles on a face stay apart.
 */
@Composable
fun AppTile(appId: String, appName: String, icon: String?, size: Dp, modifier: Modifier = Modifier, ring: Boolean = false, radius: Dp = size * 0.28f, bitmap: ImageBitmap? = null) {
    val image = bitmap ?: LocalAppIcons.current(icon)
    val colors = tileColors(appId)
    val shape = RoundedCornerShape(radius)
    val glass = Tt.colors.glass
    Box(
        modifier
            .size(size)
            .then(if (ring) Modifier.border(1.5.dp, glass, shape) else Modifier.border(1.dp, Color.Black.copy(alpha = 0.08f), shape))
            .clip(shape)
            .background(colors.bg),
        contentAlignment = Alignment.Center,
    ) {
        if (image != null) {
            Image(image, contentDescription = null, modifier = Modifier.fillMaxSize())
        } else {
            // Sized to the tile, not to the font scale: the tile does not grow.
            val fontSize = with(LocalDensity.current) { (size * 0.42f).toSp() }
            Text(
                monogram(appName),
                style = TextStyle(fontFamily = Bricolage.family(700, 14f), fontWeight = FontWeight(700), fontSize = fontSize, color = colors.fg, lineHeight = 1.em),
                maxLines = 1,
            )
        }
    }
}
