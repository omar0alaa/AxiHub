package dev.axihub.ui.screens

import android.app.Activity
import androidx.compose.animation.core.Animatable
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.axihub.core.CallAction
import dev.axihub.core.CallInfo
import dev.axihub.core.PairedDevice
import dev.axihub.hub.HubState
import dev.axihub.screen.ScreenControl
import dev.axihub.screen.ScreenRole
import dev.axihub.screen.ScreenSource
import dev.axihub.screen.ScreenState
import dev.axihub.sync.CallWords
import dev.axihub.sync.PhoneBusy
import dev.axihub.sync.PhoneController
import dev.axihub.sync.PhoneState
import dev.axihub.ui.LocalEnv
import dev.axihub.ui.LocalForm
import dev.axihub.ui.rememberNow
import dev.axihub.ui.rememberObjectMotion
import dev.axihub.ui.components.ButtonKind
import dev.axihub.ui.components.TtButton
import dev.axihub.ui.device.DeviceObject
import dev.axihub.ui.device.Face
import dev.axihub.ui.device.FaceData
import dev.axihub.ui.device.FaceMode
import dev.axihub.ui.device.FaceRole
import dev.axihub.ui.format.Format
import dev.axihub.ui.theme.LocalReducedMotion
import dev.axihub.ui.theme.Springs
import dev.axihub.ui.theme.Tt
import dev.axihub.ui.theme.TtIcons

/**
 * Another device's phone ringing, or a call in progress on it (spec/phase3.md 3.4): a heads-up
 * surface at the top, over any page, 560 dp wide (the width less 8 dp on a phone). The phone
 * drawn and rocking (it is really ringing), who calls and through which SIM, Decline, Silence and
 * Answer on phone; this device never carries a call's sound, and says so. In a call: the length,
 * Mute and Hang up. It drops in from 30 dp above (bouncy).
 */
@Composable
fun CallSurface(hub: HubState, ps: PhoneState) {
    val ringing = PhoneController.ringingCall(ps)
    val active = if (ringing == null) PhoneController.activeCall(ps) else null
    val (source, call) = ringing ?: active ?: return
    val device = hub.pairedDevice(source) ?: return
    val form = LocalForm.current
    val reduced = LocalReducedMotion.current
    val drop = remember(call.id) { Animatable(if (reduced) 0f else 1f) }
    LaunchedEffect(call.id) { if (!reduced) drop.animateTo(0f, Springs.bouncy()) }
    Box(Modifier.fillMaxSize(), contentAlignment = Alignment.TopCenter) {
        Column(
            Modifier
                .windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Top + WindowInsetsSides.Horizontal))
                .padding(top = 8.dp, start = 8.dp, end = 8.dp)
                .then(if (form.tablet) Modifier.width(560.dp) else Modifier.fillMaxWidth())
                .graphicsLayer { translationY = -30.dp.toPx() * drop.value; alpha = 1f - drop.value }
                .shadow(24.dp, Tt.r22, ambientColor = Tt.colors.popShadow, spotColor = Tt.colors.popShadow)
                .clip(Tt.r22)
                .background(Tt.colors.paper)
                .padding(start = 18.dp, end = 18.dp, top = 16.dp, bottom = 16.dp)
                .semantics { paneTitle = if (ringing != null) "Incoming call" else "Call in progress"; liveRegion = LiveRegionMode.Assertive },
        ) {
            if (ringing != null) Incoming(device, source, call, ps) else InCall(device, source, call, ps)
        }
    }
}

@Composable
private fun CallerHead(device: PairedDevice, call: CallInfo, top: String, ringing: Boolean, line: String) {
    val env = LocalEnv.current
    val c = Tt.colors
    val motion = rememberObjectMotion("call-${device.id}", ringing, false)
    Row(verticalAlignment = Alignment.CenterVertically) {
        Box(Modifier.size(40.dp, 72.dp).clearAndSetSemantics { }, contentAlignment = Alignment.BottomCenter) {
            val who = CallWords.who(call.number, call.contactName)
            DeviceObject(env.model(device), Modifier.size(40.dp, 72.dp), shadow = false, rock = { motion.rock.value }) { glass ->
                Face(FaceData(FaceRole.DEVICE), if (ringing) FaceMode.Call(who) else FaceMode.InCall(who, call.connectedAt?.toLong()), glass)
            }
        }
        Spacer(Modifier.width(16.dp))
        Column(Modifier.weight(1f)) {
            Text(top, style = Tt.type.meta, color = c.ink2, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(
                CallWords.who(call.number, call.contactName),
                style = Tt.type.head.copy(fontSize = 24.sp, fontWeight = FontWeight(700)), color = c.ink, maxLines = 1, overflow = TextOverflow.Ellipsis,
            )
            Text(line, style = Tt.type.body.copy(fontFeatureSettings = "tnum"), color = c.ink2, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
    }
}

@Composable
private fun Incoming(device: PairedDevice, source: String, call: CallInfo, ps: PhoneState) {
    val env = LocalEnv.current
    val silenced = "$source|${call.id}" in ps.silenced
    val sim = CallWords.simName(ps.sims[source].orEmpty(), call.sim)
    val busy = ps.isBusy(PhoneBusy.call(source))
    CallerHead(
        device, call,
        listOfNotNull("Incoming call", device.name, sim).joinToString(" · "),
        ringing = !silenced,
        line = CallWords.numberLine(call.number, call.contactName),
    )
    @Composable
    fun Answer(modifier: Modifier) =
        TtButton("Answer on phone", { env.phone.callAction(source, call.id, CallAction.ANSWER) }, modifier, kind = ButtonKind.PRIMARY, icon = TtIcons.Phone, enabled = !busy)
    // A phone's width does not fit three labelled buttons: Answer gets its own row there.
    val oneRow = LocalForm.current.tablet
    Row(Modifier.fillMaxWidth().padding(top = 14.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        TtButton("Decline", { env.phone.callAction(source, call.id, CallAction.DECLINE) }, Modifier.weight(1f), kind = ButtonKind.DANGER_SOLID, icon = TtIcons.HangUp, enabled = !busy)
        TtButton(if (silenced) "Silenced" else "Silence", { env.phone.callAction(source, call.id, CallAction.SILENCE) }, Modifier.weight(1f), onPaper = true, icon = TtIcons.BellOff, enabled = !silenced && !busy)
        if (oneRow) Answer(Modifier.weight(1.35f))
    }
    if (!oneRow) Answer(Modifier.fillMaxWidth().padding(top = 8.dp))
    Text(
        "This ${env.selfKind} can't carry a call's sound. Answering puts the call on ${device.name}.",
        style = Tt.type.meta, color = Tt.colors.ink2, modifier = Modifier.padding(top = 10.dp),
    )
}

@Composable
private fun InCall(device: PairedDevice, source: String, call: CallInfo, ps: PhoneState) {
    val env = LocalEnv.current
    val now = rememberNow(1_000)
    val length = call.connectedAt?.let { CallWords.duration((now - it.toLong()) / 1000) }
    val muted = call.muted == true
    val busy = ps.isBusy(PhoneBusy.call(source))
    CallerHead(
        device, call, "On a call · ${device.name}", ringing = false,
        line = listOfNotNull(length, if (muted) "Muted" else null, "Sound on the phone").joinToString(" · "),
    )
    Row(Modifier.fillMaxWidth().padding(top = 14.dp), horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.End)) {
        if (call.muted != null) {
            TtButton(
                if (muted) "Unmute" else "Mute", { env.phone.callAction(source, call.id, if (muted) CallAction.UNMUTE else CallAction.MUTE) },
                kind = if (muted) ButtonKind.INK else ButtonKind.SECONDARY, onPaper = true, icon = if (muted) TtIcons.MicOff else TtIcons.Mic, enabled = !busy,
            )
        }
        TtButton("Hang up", { env.phone.callAction(source, call.id, CallAction.HANG_UP) }, kind = ButtonKind.DANGER_SOLID, icon = TtIcons.HangUp, enabled = !busy)
    }
}

/** While a call needs the user, the app may show over the lock screen; afterwards it may not. */
@Composable
fun CallLockScreen(ps: PhoneState) {
    val context = LocalContext.current
    val needed = PhoneController.ringingCall(ps) != null || PhoneController.activeCall(ps) != null
    DisposableEffect(needed) {
        if (!needed) (context as? Activity)?.let { it.setShowWhenLocked(false); it.setTurnScreenOn(false) }
        onDispose { }
    }
}

// ---- Being viewed ----

/** Whether another device is looking at this screen now (the bar shows). */
@Composable
fun viewedNow(): Boolean {
    val s by ScreenSource.session.collectAsStateWithLifecycle()
    return s?.let { it.role == ScreenRole.SOURCE && it.state == ScreenState.LIVE } == true
}

/**
 * This screen is being viewed (spec/phase3.md 6.8): a bar at the top of every page, ink with
 * inverse text, an eye, "MatePad tablet is looking at this screen", since when and whether it can
 * tap, and Stop. The app moves down under it; it is never an overlay over content. The capture
 * service's notice and Android's own status-bar chip say the same outside the app.
 */
@Composable
fun BeingViewedBar(hub: HubState) {
    val s by ScreenSource.session.collectAsStateWithLifecycle()
    val session = s?.takeIf { it.role == ScreenRole.SOURCE && it.state == ScreenState.LIVE } ?: return
    BeingViewedBarContent(hub.pairedDevice(session.peer)?.name ?: "Another device", session.startedAt, session.control == ScreenControl.TOUCH) {
        ScreenSource.stopHere(it)
    }
}

@Composable
fun BeingViewedBarContent(viewer: String, since: Long, canTap: Boolean, onStop: (android.content.Context) -> Unit) {
    val c = Tt.colors
    val context = LocalContext.current
    Row(
        Modifier
            .fillMaxWidth()
            .background(Tt.colors.wall)
            .windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Top + WindowInsetsSides.Horizontal))
            .padding(start = 8.dp, end = 8.dp, top = 6.dp)
            .clip(Tt.r18)
            .background(c.ink)
            .padding(start = 16.dp, end = 10.dp, top = 10.dp, bottom = 10.dp)
            .semantics(mergeDescendants = true) { liveRegion = LiveRegionMode.Polite },
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(TtIcons.Eye, null, tint = c.inkInv, modifier = Modifier.size(22.dp))
        Spacer(Modifier.width(14.dp))
        Column(Modifier.weight(1f)) {
            Text(
                buildAnnotatedString { withStyle(SpanStyle(fontWeight = FontWeight(650))) { append("$viewer is looking at this screen") } },
                style = Tt.type.body, color = c.inkInv, maxLines = 2, overflow = TextOverflow.Ellipsis,
            )
            Text(
                "Since ${Format.hm(since)} · " + if (canTap) "it can tap here too" else "it can only look",
                style = Tt.type.meta, color = c.inkInv.copy(alpha = 0.72f), maxLines = 1, overflow = TextOverflow.Ellipsis,
            )
        }
        Spacer(Modifier.width(10.dp))
        TtButton("Stop", { onStop(context) }, kind = ButtonKind.SECONDARY)
    }
}
