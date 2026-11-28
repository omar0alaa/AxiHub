package dev.axihub.ui.screens

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.axihub.core.DeviceType
import dev.axihub.core.PairedDevice
import dev.axihub.core.ScreenControl
import dev.axihub.core.ScreenSession
import dev.axihub.core.ScreenState
import dev.axihub.hub.HubState
import dev.axihub.screen.PxSize
import dev.axihub.screen.ScreenKey
import dev.axihub.screen.ScreenKeyboard
import dev.axihub.screen.ScreenPacketSink
import dev.axihub.screen.ScreenView
import dev.axihub.screen.keyInput
import dev.axihub.screen.rememberScreenKeyboardState
import dev.axihub.screen.rememberScreenPlayer
import dev.axihub.sync.PhoneState
import dev.axihub.sync.SyncState
import dev.axihub.ui.LocalEnv
import dev.axihub.ui.LocalForm
import dev.axihub.ui.SystemBarIcons
import dev.axihub.ui.faceOf
import dev.axihub.ui.online
import dev.axihub.ui.rememberNow
import dev.axihub.ui.components.ButtonKind
import dev.axihub.ui.components.RoundKey
import dev.axihub.ui.components.TtAppBar
import dev.axihub.ui.components.TtButton
import dev.axihub.ui.components.WaitingLine
import dev.axihub.ui.device.DeviceObject
import dev.axihub.ui.device.Face
import dev.axihub.ui.device.FaceMode
import dev.axihub.ui.device.Models
import dev.axihub.ui.theme.Tt
import dev.axihub.ui.theme.TtIcons

/**
 * Renders only: what stands in for the live picture (a JVM has no video decoder). Null in the
 * app, where the picture is [ScreenView] fed by the session's player.
 */
val LocalScreenPreview = compositionLocalOf<(@Composable () -> Unit)?> { null }

/** Where a viewer session is, for the page (pure). */
enum class ViewStep { WAITING, LIVE, DECLINED, NO_ANSWER, BUSY, STOPPED }

object ViewerWords {
    fun step(s: ScreenSession?): ViewStep = when (s?.state) {
        null, ScreenState.REQUESTING, ScreenState.AWAITING_CONSENT, ScreenState.STARTING -> ViewStep.WAITING
        ScreenState.LIVE -> ViewStep.LIVE
        ScreenState.ENDED -> {
            val e = s.error.orEmpty().lowercase()
            when {
                "declin" in e || "said no" in e || "cancel" in e -> ViewStep.DECLINED
                "no answer" in e -> ViewStep.NO_ANSWER
                "busy" in e || "another device is viewing" in e -> ViewStep.BUSY
                else -> ViewStep.STOPPED
            }
        }
    }

    /** Title and line for a request that ended without a picture (spec/phase3.md 6.5). */
    fun ended(step: ViewStep, device: String, error: String?): Pair<String, String> = when (step) {
        ViewStep.DECLINED -> "$device said no" to "Someone chose Cancel on the ${kind(device)}, so nothing was shared."
        ViewStep.NO_ANSWER -> "No one answered on $device" to "The request waited a minute. Have it at hand, then ask again."
        ViewStep.BUSY -> "Another device is already looking at it" to "One device at a time can see $device's screen. Stop it there, then ask again."
        else -> "The screen stopped" to (error?.let { reason(it, device) } ?: "$device stopped sharing.")
    }

    private fun kind(device: String) = if (device.contains("tablet", ignoreCase = true)) "tablet" else "phone"

    private fun reason(error: String, device: String): String = when {
        "stopped on" in error || "stopped sharing" in error -> "$device stopped sharing."
        "locked" in error -> "$device's screen was locked."
        "connection" in error -> "The connection to $device was lost."
        else -> error.replaceFirstChar { it.uppercase() }.trimEnd('.') + "."
    }
}

/**
 * Another device's screen, seen here (spec/phase3.md 6.7, basic view): the device stands on the
 * desk with its live picture in the glass, and beside it (under it, for a tablet seen from a
 * phone) the controls: "Touch it like the phone", the phone's buttons, the keyboard. While the
 * request waits, the device's face says "Waiting for Allow" and the card counts the minute down;
 * declined, unanswered, busy and stopped say so with Ask again. Leaving the page stops it.
 */
@Composable
fun ScreenViewerScreen(d: PairedDevice, hub: HubState, ss: SyncState, ps: PhoneState) {
    val env = LocalEnv.current
    val form = LocalForm.current
    val c = Tt.colors
    val preview = LocalScreenPreview.current
    val keyboard = rememberScreenKeyboardState()
    var attempt by remember { mutableIntStateOf(0) }
    var sessionId by remember { mutableStateOf<String?>(null) }
    val currentId by rememberUpdatedState(sessionId)
    val player = if (preview == null) rememberScreenPlayer(null, requestKeyframe = { currentId?.let(env.phone::requestKeyframe) }) else null
    val session = ps.viewing[d.id]?.takeIf { sessionId == null || it.id == sessionId }
    val step = ViewerWords.step(session)
    val online = d.online(hub, ss)
    SystemBarIcons(lightIcons = c.isDark)

    LaunchedEffect(d.id, attempt) {
        if (!online && attempt == 0) return@LaunchedEffect
        val sink: ScreenPacketSink = player ?: object : ScreenPacketSink {
            override fun video(sessionId: String, config: Boolean, key: Boolean, ptsUs: Long, data: ByteArray) = Unit
            override fun audio(sessionId: String, ptsUs: Long, data: ByteArray) = Unit
            override fun ended(sessionId: String) = Unit
        }
        sessionId = env.phone.startScreen(d.id, sink)?.id
    }
    // The session's size before the first frame, so the picture has its shape at once.
    LaunchedEffect(session?.width, session?.height) {
        if (session != null && session.width > 0 && session.height > 0) player?.expect(PxSize(session.width, session.height))
    }
    DisposableEffect(d.id) {
        onDispose {
            currentId?.let(env.phone::stopScreen)
            env.phone.forgetScreen(d.id)
        }
    }
    val stopAndLeave = { sessionId?.let(env.phone::stopScreen); env.back() }
    val live = step == ViewStep.LIVE
    val touch = live && session?.control == ScreenControl.TOUCH

    Column(Modifier.fillMaxSize().background(c.wall)) {
        TtAppBar(
            title = if (!form.tablet) d.name else if (live) "${d.name}'s screen" else "See ${d.name}'s screen", h1 = true, onBack = stopAndLeave, background = c.wall,
            actions = {
                if (live && form.tablet) {
                    Row(Modifier.padding(end = 8.dp).heightIn(min = 40.dp), verticalAlignment = Alignment.CenterVertically) {
                        Icon(if (touch) TtIcons.Hand else TtIcons.Eye, null, tint = c.ink2, modifier = Modifier.size(18.dp))
                        Spacer(Modifier.width(6.dp))
                        Text(if (touch) "Basic view · touch only" else "Basic view · view only", style = Tt.type.meta.copy(fontWeight = FontWeight(560)), color = c.ink2, maxLines = 1)
                    }
                }
                if (live) TtButton("Stop", stopAndLeave, icon = TtIcons.Close, modifier = Modifier.padding(end = 8.dp))
            },
        )
        val landscapeDevice = d.deviceType != DeviceType.PHONE
        val sideBySide = form.tablet || !landscapeDevice
        BoxWithConstraints(Modifier.weight(1f).fillMaxWidth()) {
            val deskH = 46.dp
            val boxW = maxWidth
            val boxH = maxHeight
            // The desk the device stands on, across the bottom.
            Canvas(Modifier.fillMaxSize()) {
                val top = size.height - deskH.toPx()
                drawRect(c.desk, Offset(0f, top), Size(size.width, deskH.toPx()))
                drawRect(c.deskLip, Offset(0f, top), Size(size.width, 1.dp.toPx()))
            }
            if (sideBySide) {
                Row(Modifier.fillMaxSize().padding(bottom = deskH / 2), horizontalArrangement = Arrangement.spacedBy(64.dp, Alignment.CenterHorizontally), verticalAlignment = Alignment.CenterVertically) {
                    StandingDevice(d, hub, ss, ps, session, step, player, touch, preview, keyboard, maxH = boxH - deskH / 2 - 16.dp, maxW = if (landscapeDevice) boxW * 0.55f else boxW * 0.4f)
                    Box(Modifier.width(380.dp)) { ViewerCard(d, session, step, touch, keyboard, onCancel = stopAndLeave, onAgain = { sessionId = null; attempt++ }) }
                }
            } else {
                Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(16.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                    StandingDevice(d, hub, ss, ps, session, step, player, touch, preview, keyboard, maxH = 260.dp, maxW = boxW - 32.dp)
                    Spacer(Modifier.height(28.dp))
                    ViewerCard(d, session, step, touch, keyboard, onCancel = stopAndLeave, onAgain = { sessionId = null; attempt++ })
                }
            }
        }
    }
}

/** The device with its live picture in the glass (or its face while there is none). */
@Composable
private fun StandingDevice(
    d: PairedDevice, hub: HubState, ss: SyncState, ps: PhoneState, session: ScreenSession?, step: ViewStep,
    player: dev.axihub.screen.ScreenPlayer?, touch: Boolean, preview: (@Composable () -> Unit)?, keyboard: dev.axihub.screen.ScreenKeyboardState, maxH: Dp, maxW: Dp,
) {
    val env = LocalEnv.current
    val now = rememberNow()
    val spec = env.model(d)
    val g = remember(spec, maxW, maxH) { Models.fit(spec, maxW.value, maxH.value) }
    val (data, mode) = faceOf(d, hub, ss, now)
    Box(Modifier.size(g.w.dp, g.h.dp).clearAndSetSemantics { }) {
        DeviceObject(spec, Modifier.size(g.w.dp, g.h.dp), glare = step != ViewStep.LIVE) { glass ->
            when {
                step == ViewStep.LIVE && preview != null -> preview()
                step == ViewStep.LIVE && player != null -> ScreenView(
                    player, Modifier.fillMaxSize(), control = touch,
                    onInput = { events -> session?.id?.let { env.phone.screenInput(it, events) } },
                )
                step == ViewStep.WAITING -> Face(data, FaceMode.Consent, glass)
                else -> Face(data, if (mode == FaceMode.Consent) FaceMode.Idle else mode, glass)
            }
        }
    }
    // Typing goes to the field tapped on the other device; the keyboard key in the card shows it.
    if (touch && session != null) {
        ScreenKeyboard(keyboard, onInput = { env.phone.screenInput(session.id, it) })
    }
}

/** The card beside the device: waiting for Allow, the controls while live, or why it ended. */
@Composable
private fun ViewerCard(d: PairedDevice, session: ScreenSession?, step: ViewStep, touch: Boolean, keyboard: dev.axihub.screen.ScreenKeyboardState, onCancel: () -> Unit, onAgain: () -> Unit) {
    val env = LocalEnv.current
    val c = Tt.colors
    Column(
        Modifier.fillMaxWidth().widthIn(max = 420.dp).clip(Tt.r18).background(c.paper).padding(20.dp)
            .semantics(mergeDescendants = false) { if (step != ViewStep.LIVE) liveRegion = LiveRegionMode.Polite },
    ) {
        when (step) {
            ViewStep.WAITING -> {
                Text("Allow it on ${d.name}", style = Tt.type.head, color = c.ink, modifier = Modifier.semantics { heading() })
                Text(
                    buildAnnotatedString {
                        append("On the ${dev.axihub.ui.format.Words.kindWord(d.deviceType)}, choose ")
                        withStyle(SpanStyle(fontWeight = FontWeight(650))) { append("Entire screen") }
                        append(", then ")
                        withStyle(SpanStyle(fontWeight = FontWeight(650))) { append("Start") }
                        append(". Nothing is shared until you do.")
                    },
                    style = Tt.type.body, color = c.ink2, modifier = Modifier.padding(top = 8.dp),
                )
                val now = rememberNow(1_000)
                val started = session?.startedAt?.toLong() ?: now
                WaitingLine(if (session?.state == ScreenState.STARTING) "Starting" else "Waiting for you", (60_000 - (now - started)).coerceAtLeast(0), 60_000, Modifier.padding(top = 16.dp))
                TtButton("Cancel", onCancel, modifier = Modifier.padding(top = 18.dp), onPaper = true)
            }
            ViewStep.LIVE -> {
                Row(verticalAlignment = Alignment.Top) {
                    Icon(if (touch) TtIcons.Hand else TtIcons.Eye, null, tint = c.ink, modifier = Modifier.padding(top = 2.dp).size(20.dp))
                    Spacer(Modifier.width(12.dp))
                    Text(
                        buildAnnotatedString {
                            if (touch) {
                                withStyle(SpanStyle(fontWeight = FontWeight(650), color = c.ink)) { append("Touch it like the ${dev.axihub.ui.format.Words.kindWord(d.deviceType)}.") }
                                append(" Swipe to scroll; typing goes into the field you tap.")
                            } else {
                                withStyle(SpanStyle(fontWeight = FontWeight(650), color = c.ink)) { append("View only.") }
                                append(" To tap from here, turn on control in AxiHub on ${d.name}, once.")
                            }
                        },
                        style = Tt.type.body, color = c.ink2,
                    )
                }
                Text("The ${dev.axihub.ui.format.Words.kindWord(d.deviceType)}'s buttons", style = Tt.type.meta.copy(fontWeight = FontWeight(600)), color = c.ink2, modifier = Modifier.padding(top = 16.dp, bottom = 10.dp))
                val send: (ScreenKey) -> Unit = { k -> session?.id?.let { env.phone.screenInput(it, keyInput(k)) } }
                Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    RoundKey("Back", { send(ScreenKey.BACK) }, enabled = touch) { Icon(TtIcons.KeyBack, null, tint = c.ink, modifier = Modifier.size(20.dp)) }
                    RoundKey("Home", { send(ScreenKey.HOME) }, enabled = touch) { Icon(TtIcons.KeyHome, null, tint = c.ink, modifier = Modifier.size(20.dp)) }
                    RoundKey("Recent apps", { send(ScreenKey.RECENTS) }, enabled = touch) { Icon(TtIcons.KeyRecents, null, tint = c.ink, modifier = Modifier.size(20.dp)) }
                }
                Row(Modifier.padding(top = 12.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    RoundKey("Volume down", { send(ScreenKey.VOLUME_DOWN) }, enabled = touch) { Icon(TtIcons.VolumeDown, null, tint = c.ink, modifier = Modifier.size(20.dp)) }
                    RoundKey("Volume up", { send(ScreenKey.VOLUME_UP) }, enabled = touch) { Icon(TtIcons.VolumeUp, null, tint = c.ink, modifier = Modifier.size(20.dp)) }
                    RoundKey("Keyboard: type on ${d.name}", { keyboard.toggle() }, enabled = touch) { Icon(TtIcons.Keyboard, null, tint = c.ink, modifier = Modifier.size(20.dp)) }
                }
                Text("Protected apps, such as banking and video, show black here.", style = Tt.type.body, color = c.ink2, modifier = Modifier.padding(top = 16.dp))
            }
            else -> {
                val (title, line) = ViewerWords.ended(step, d.name, session?.error)
                Text(title, style = Tt.type.head, color = c.ink, modifier = Modifier.semantics { heading() })
                Text(line, style = Tt.type.body, color = c.ink2, modifier = Modifier.padding(top = 8.dp))
                TtButton("Ask again", onAgain, kind = ButtonKind.PRIMARY, modifier = Modifier.padding(top = 18.dp))
            }
        }
    }
}
