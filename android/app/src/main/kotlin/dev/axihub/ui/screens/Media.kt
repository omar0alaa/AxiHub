package dev.axihub.ui.screens

import android.graphics.BitmapFactory
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.axihub.core.MediaAction
import dev.axihub.core.MediaPlayback
import dev.axihub.core.MediaSession
import dev.axihub.core.PairedDevice
import dev.axihub.hub.HubState
import dev.axihub.sync.MediaWords
import dev.axihub.sync.PhoneBusy
import dev.axihub.sync.PhoneState
import dev.axihub.sync.SyncState
import dev.axihub.ui.LocalEnv
import dev.axihub.ui.rememberNow
import dev.axihub.ui.components.Paper
import dev.axihub.ui.components.SectionHeading
import dev.axihub.ui.components.TtIconButton
import dev.axihub.ui.components.TtSlider
import dev.axihub.ui.theme.Tt
import dev.axihub.ui.theme.TtIcons
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/** Media pictures, decoded once per hash for the whole app. */
private val artCache = mutableStateMapOf<String, ImageBitmap?>()

/** A session's picture from the file the core fetched, or null until it arrives. */
@Composable
fun mediaArt(ps: PhoneState, hash: String?): ImageBitmap? {
    if (hash == null) return null
    val path = ps.art[hash] ?: return null
    val bmp by produceState(artCache[hash], hash, path) {
        if (!artCache.containsKey(hash)) {
            val loaded = withContext(Dispatchers.IO) { runCatching { BitmapFactory.decodeFile(path)?.asImageBitmap() }.getOrNull() }
            artCache[hash] = loaded
            value = loaded
        }
    }
    return bmp
}

/** The picture of a session at [size], or a paper-3 square with a note until it arrives. */
@Composable
fun ArtTile(art: ImageBitmap?, size: Dp, radius: Dp, modifier: Modifier = Modifier) {
    Box(modifier.size(size).clip(androidx.compose.foundation.shape.RoundedCornerShape(radius)).background(Tt.colors.paper3), contentAlignment = Alignment.Center) {
        if (art != null) Image(art, null, Modifier.size(size), contentScale = ContentScale.Crop)
        else Icon(TtIcons.Note, null, tint = Tt.colors.ink3, modifier = Modifier.size(size * 0.4f))
    }
}

/**
 * What plays on a device (spec/phase3.md 4.1 and 4.4), only while it reports something: the
 * current session large (picture, title, artist and album, the app), the seek bar (the position
 * advances by itself while playing; letting go seeks), Previous, Play or Pause (64 dp, accent) and
 * Next where the player accepts them, the media volume, and the other sessions under a hairline.
 * A device that reports media but plays nothing gets a slim "Nothing playing" card with the volume.
 */
@Composable
fun PlayingSection(d: PairedDevice, hub: HubState, ss: SyncState, ps: PhoneState) {
    val env = LocalEnv.current
    val state = ps.media[d.id] ?: return
    val sessions = state.sessions
    var chosen by rememberSaveable(d.id) { mutableStateOf<String?>(null) }
    val current = sessions.firstOrNull { it.id == chosen } ?: sessions.firstOrNull()
    val busy = ps.isBusy(PhoneBusy.media(d.id))
    Column(Modifier.padding(top = 28.dp)) {
        if (current == null) {
            SectionHeading("Nothing playing", meta = "on ${d.name}")
            state.volume?.let { v -> Paper { VolumeRow(d.id, v.level.toInt(), v.max.toInt(), v.muted) } }
            return@Column
        }
        SectionHeading("Playing on ${d.name}")
        Paper(padding = 16.dp) {
            val now = rememberNow(if (current.state == MediaPlayback.PLAYING) 1_000 else 15_000)
            Row(verticalAlignment = Alignment.CenterVertically) {
                ArtTile(mediaArt(ps, current.art), 64.dp, 10.dp)
                Spacer(Modifier.width(14.dp))
                Column(Modifier.weight(1f)) {
                    Text(current.title.ifBlank { current.appName }, style = Tt.type.title.copy(fontSize = 17.sp, fontWeight = FontWeight(650)), color = Tt.colors.ink, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    val sub = MediaWords.subtitle(current)
                    if (sub.isNotEmpty()) Text(sub, style = Tt.type.body, color = Tt.colors.ink2, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    Text(current.appName, style = Tt.type.meta, color = Tt.colors.ink2, maxLines = 1)
                }
            }
            val duration = current.durationMs?.toLong()
            val position = MediaWords.position(current, now)
            if (duration != null && duration > 0 && position != null) {
                Row(Modifier.fillMaxWidth().padding(top = 12.dp), verticalAlignment = Alignment.CenterVertically) {
                    Text(MediaWords.clock(position), style = Tt.type.meta.copy(fontFeatureSettings = "tnum"), color = Tt.colors.ink2, modifier = Modifier.widthIn(min = 38.dp))
                    Spacer(Modifier.width(10.dp))
                    val canSeek = MediaAction.SEEK in current.actions
                    TtSlider(
                        position.toFloat() / duration, { f -> env.phone.mediaCommand(d.id, current.id, MediaAction.SEEK, (f * duration).toLong()) },
                        label = "Position", valueText = "${MediaWords.clock(position)} of ${MediaWords.clock(duration)}",
                        modifier = Modifier.weight(1f), enabled = canSeek,
                    )
                    Spacer(Modifier.width(10.dp))
                    Text(MediaWords.clock(duration), style = Tt.type.meta.copy(fontFeatureSettings = "tnum"), color = Tt.colors.ink2)
                }
            }
            Controls(d.id, current, busy)
            state.volume?.let { v -> VolumeRow(d.id, v.level.toInt(), v.max.toInt(), v.muted, Modifier.padding(top = 4.dp)) }
            val others = sessions.filter { it.id != current.id }
            if (others.isNotEmpty()) {
                Box(Modifier.fillMaxWidth().padding(top = 12.dp).height(1.dp).background(Tt.colors.paperLine))
                for (s in others) OtherSession(s, ps, onChoose = { chosen = s.id }, onToggle = { env.phone.mediaCommand(d.id, s.id, MediaAction.TOGGLE) })
            }
        }
    }
}

@Composable
private fun Controls(source: String, s: MediaSession, busy: Boolean) {
    val env = LocalEnv.current
    val c = Tt.colors
    val playing = s.state == MediaPlayback.PLAYING || s.state == MediaPlayback.BUFFERING
    Row(Modifier.fillMaxWidth().padding(top = 8.dp), horizontalArrangement = Arrangement.spacedBy(16.dp, Alignment.CenterHorizontally), verticalAlignment = Alignment.CenterVertically) {
        if (MediaAction.PREVIOUS in s.actions) TtIconButton(TtIcons.Prev, "Previous", { env.phone.mediaCommand(source, s.id, MediaAction.PREVIOUS) })
        else Spacer(Modifier.size(48.dp))
        val toggle = when {
            MediaAction.TOGGLE in s.actions -> MediaAction.TOGGLE
            playing && MediaAction.PAUSE in s.actions -> MediaAction.PAUSE
            !playing && MediaAction.PLAY in s.actions -> MediaAction.PLAY
            else -> null
        }
        TtIconButton(
            if (playing) TtIcons.Pause else TtIcons.Play, if (playing) "Pause" else "Play",
            { toggle?.let { env.phone.mediaCommand(source, s.id, it) } },
            size = 64.dp, iconSize = 26.dp, tint = c.onAccent, background = c.accent, enabled = toggle != null && !busy,
        )
        if (MediaAction.NEXT in s.actions) TtIconButton(TtIcons.Next, "Next", { env.phone.mediaCommand(source, s.id, MediaAction.NEXT) })
        else Spacer(Modifier.size(48.dp))
    }
}

@Composable
private fun VolumeRow(source: String, level: Int, max: Int, muted: Boolean, modifier: Modifier = Modifier) {
    val env = LocalEnv.current
    Row(modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        Icon(if (muted) TtIcons.VolumeOff else TtIcons.Volume, null, tint = Tt.colors.ink2, modifier = Modifier.size(20.dp))
        Spacer(Modifier.width(12.dp))
        val f = if (max > 0) level.toFloat() / max else 0f
        TtSlider(
            f, { v -> env.phone.setVolume(source, Math.round(v * max)) },
            label = "Volume", valueText = "${(f * 100).toInt()}%", fill = Tt.colors.ink2, modifier = Modifier.weight(1f), enabled = max > 0,
        )
    }
}

@Composable
private fun OtherSession(s: MediaSession, ps: PhoneState, onChoose: () -> Unit, onToggle: () -> Unit) {
    val playing = s.state == MediaPlayback.PLAYING
    Row(
        Modifier.fillMaxWidth().heightIn(min = 56.dp).clickable(role = Role.Button, onClickLabel = "Show it", onClick = onChoose).padding(top = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        ArtTile(mediaArt(ps, s.art), 32.dp, 6.dp)
        Spacer(Modifier.width(12.dp))
        Column(Modifier.weight(1f)) {
            Text(s.title.ifBlank { s.appName }, style = Tt.type.bodyStrong, color = Tt.colors.ink, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(listOf(s.artist, s.appName).filter { it.isNotBlank() }.joinToString(" · ") + " · " + MediaWords.stateWord(s), style = Tt.type.meta, color = Tt.colors.ink2, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        if (MediaAction.TOGGLE in s.actions || MediaAction.PLAY in s.actions) {
            TtIconButton(if (playing) TtIcons.Pause else TtIcons.Play, if (playing) "Pause ${s.title}" else "Play ${s.title}", onToggle, iconSize = 18.dp)
        }
    }
}

/**
 * Under the device beside a paper (spec/phase3.md 4.3): the current session's picture, title over
 * artist, and Play or Pause. Only while something plays.
 */
@Composable
fun NowPlayingStrip(d: PairedDevice, ps: PhoneState) {
    val env = LocalEnv.current
    val s = ps.sessionsOf(d.id).firstOrNull() ?: return
    val playing = s.state == MediaPlayback.PLAYING || s.state == MediaPlayback.BUFFERING
    Row(
        Modifier.fillMaxWidth().clip(Tt.r14).background(Tt.colors.paper).padding(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        ArtTile(mediaArt(ps, s.art), 40.dp, 8.dp, Modifier.clearAndSetSemantics { })
        Spacer(Modifier.width(10.dp))
        Column(Modifier.weight(1f)) {
            Text(s.title.ifBlank { s.appName }, style = Tt.type.bodyStrong.copy(fontWeight = FontWeight(620)), color = Tt.colors.ink, maxLines = 1, overflow = TextOverflow.Ellipsis)
            if (s.artist.isNotBlank()) Text(s.artist, style = Tt.type.meta, color = Tt.colors.ink2, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        val toggle = if (MediaAction.TOGGLE in s.actions) MediaAction.TOGGLE else if (playing) MediaAction.PAUSE else MediaAction.PLAY
        TtIconButton(if (playing) TtIcons.Pause else TtIcons.Play, if (playing) "Pause" else "Play", { env.phone.mediaCommand(d.id, s.id, toggle) }, size = 40.dp, iconSize = 18.dp, enabled = toggle in s.actions)
    }
}
