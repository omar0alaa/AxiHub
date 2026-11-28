package dev.axihub.screen

import android.view.SurfaceHolder
import android.view.SurfaceView
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.PointerEventType
import androidx.compose.ui.input.pointer.PointerId
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import kotlin.math.roundToInt

/**
 * Another device's screen: the [player]'s picture letterboxed in the space given (black bars,
 * the video's own aspect; the video is already upright, so a turned source simply arrives with
 * the other aspect), and, with [control], touches turned into [ScreenInput] (each finger a
 * pointer 0..9, coordinates 0..1 of the video, `t_ms` from the input event's time, moves batched
 * per input frame; a drag that leaves the picture is held at its edge; a mouse wheel becomes a
 * scroll). When [control] goes off (the source stopped accepting touch) or the view leaves, the
 * fingers still down are cancelled and forgotten, so none stays down on either side.
 * Deliberately plain: the Tabletop UI places and frames it.
 */
@Composable
fun ScreenView(
    player: ScreenPlayer,
    modifier: Modifier = Modifier,
    control: Boolean = true,
    onInput: (List<ScreenInput>) -> Unit = {},
) {
    val size by player.videoSize.collectAsState()
    val send by rememberUpdatedState(onInput)
    // Fingers down now: Compose's pointer -> the contract's pointer number, and where each was last.
    val fingers = remember { HashMap<PointerId, Int>() }
    val lastAt = remember { HashMap<Int, Pt>() }
    DisposableEffect(control) {
        onDispose {
            if (fingers.isNotEmpty()) {
                send(fingers.values.map { id -> lastAt[id].let { p -> ScreenInput.Touch(TouchAction.CANCEL, id, p?.x ?: 0f, p?.y ?: 0f) } })
                fingers.clear()
                lastAt.clear()
            }
        }
    }
    BoxWithConstraints(modifier.background(Color.Black)) {
        val density = LocalDensity.current
        val boxW = constraints.maxWidth.toFloat()
        val boxH = constraints.maxHeight.toFloat()
        val picture = VideoGeometry.fit(size ?: PxSize(9, 16), boxW, boxH)
        val currentPicture by rememberUpdatedState(picture)
        with(density) {
            AndroidView(
                factory = { context ->
                    SurfaceView(context).apply {
                        holder.addCallback(object : SurfaceHolder.Callback {
                            override fun surfaceCreated(holder: SurfaceHolder) = player.attach(holder.surface)
                            override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) = Unit
                            override fun surfaceDestroyed(holder: SurfaceHolder) = player.attach(null)
                        })
                    }
                },
                modifier = Modifier
                    .offset { IntOffset(picture.left.roundToInt(), picture.top.roundToInt()) }
                    .size(picture.width.toDp(), picture.height.toDp())
                    .semantics { contentDescription = "Shared screen" },
            )
        }
        if (control) {
            Box(
                Modifier
                    .fillMaxSize()
                    .pointerInput(Unit) {
                        val ids = fingers
                        awaitPointerEventScope {
                            while (true) {
                                val event = awaitPointerEvent()
                                val out = ArrayList<ScreenInput>(event.changes.size)
                                val area = currentPicture
                                if (event.type == PointerEventType.Scroll) {
                                    for (c in event.changes) {
                                        val p = VideoGeometry.viewToVideo(c.position.x, c.position.y, area)
                                        out += ScreenInput.Scroll(p.x, p.y, c.scrollDelta.x, c.scrollDelta.y)
                                        c.consume()
                                    }
                                } else {
                                    for (c in event.changes) {
                                        val p = VideoGeometry.viewToVideo(c.position.x, c.position.y, area)
                                        when {
                                            c.pressed && !c.previousPressed -> {
                                                // A finger landing on a bar does not count; one already down is held at the edge.
                                                if (!area.contains(c.position.x, c.position.y)) continue
                                                val id = (0 until MAX_POINTERS).firstOrNull { it !in ids.values } ?: continue
                                                ids[c.id] = id
                                                lastAt[id] = p
                                                out += ScreenInput.Touch(TouchAction.DOWN, id, p.x, p.y, c.uptimeMillis)
                                            }
                                            !c.pressed && c.previousPressed -> {
                                                val id = ids.remove(c.id) ?: continue
                                                lastAt.remove(id)
                                                out += ScreenInput.Touch(TouchAction.UP, id, p.x, p.y, c.uptimeMillis)
                                            }
                                            c.pressed && c.position != c.previousPosition -> {
                                                val id = ids[c.id] ?: continue
                                                lastAt[id] = p
                                                out += ScreenInput.Touch(TouchAction.MOVE, id, p.x, p.y, c.uptimeMillis)
                                            }
                                        }
                                        c.consume()
                                    }
                                }
                                if (out.isNotEmpty()) send(out)
                            }
                        }
                    },
            )
        }
    }
}

/** At most this many fingers are sent (the source accepts ten). */
const val MAX_POINTERS = 10

/**
 * The minimal overlay: back, home and recents, as the classic Android glyphs. Place it over or
 * beside a [ScreenView]; [onKey] usually sends `ScreenInput.Key`.
 */
@Composable
fun ScreenNavButtons(onKey: (ScreenKey) -> Unit, modifier: Modifier = Modifier, tint: Color = Color.White) {
    Row(modifier, verticalAlignment = Alignment.CenterVertically) {
        for (key in listOf(ScreenKey.BACK, ScreenKey.HOME, ScreenKey.RECENTS)) {
            Box(
                Modifier
                    .padding(horizontal = 8.dp)
                    .size(48.dp)
                    .clip(CircleShape)
                    .clickable { onKey(key) }
                    .semantics { contentDescription = key.name.lowercase().replaceFirstChar { it.uppercase() } },
                contentAlignment = Alignment.Center,
            ) {
                Canvas(Modifier.size(18.dp)) {
                    val stroke = Stroke(width = 2.dp.toPx())
                    val w = size.width
                    val h = size.height
                    when (key) {
                        ScreenKey.BACK -> drawPath(
                            Path().apply { moveTo(w * 0.8f, 0f); lineTo(w * 0.8f, h); lineTo(w * 0.1f, h / 2); close() },
                            tint, style = stroke,
                        )
                        ScreenKey.HOME -> drawCircle(tint, radius = w / 2 - stroke.width / 2, center = Offset(w / 2, h / 2), style = stroke)
                        else -> drawRect(tint, topLeft = Offset(w * 0.1f, h * 0.1f), size = androidx.compose.ui.geometry.Size(w * 0.8f, h * 0.8f), style = stroke)
                    }
                }
            }
        }
    }
}

/** Sends a key through the same path as touches. */
fun keyInput(key: ScreenKey): List<ScreenInput> = listOf(ScreenInput.Key(key))

/** Releases the player when the view leaves composition (for callers that own the player in the view). */
@Composable
fun rememberScreenPlayer(sessionId: String?, requestKeyframe: () -> Unit, log: (String) -> Unit = {}): ScreenPlayer {
    val player = remember(sessionId) { ScreenPlayer(sessionId, requestKeyframe, log) }
    DisposableEffect(player) { onDispose { player.release() } }
    return player
}
