package dev.axihub.ui.screens

import androidx.compose.animation.core.Animatable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.axihub.core.PeerInfo
import dev.axihub.hub.HubState
import dev.axihub.hub.SessionEntry
import dev.axihub.sync.SyncState
import dev.axihub.ui.Env
import dev.axihub.ui.LocalForm
import dev.axihub.ui.components.ProgressLine
import dev.axihub.ui.device.BandItem
import dev.axihub.ui.device.DeskBand
import dev.axihub.ui.device.FaceLogic
import dev.axihub.ui.device.FaceMode
import dev.axihub.ui.device.FaceRole
import dev.axihub.ui.device.Models
import dev.axihub.ui.format.Format
import dev.axihub.ui.theme.LocalReducedMotion
import dev.axihub.ui.theme.Springs
import dev.axihub.ui.theme.Tt
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** The device that was just paired: it drops onto the home desk once (bouncy, from 46 dp above). */
object Arrivals {
    var justPaired by mutableStateOf<String?>(null)
}

/**
 * The six digits at 64 sp (80 on the tablet), tabular, in two groups of three; each settles
 * into place after the one before (bouncy, 55 ms apart). TalkBack reads them one by one.
 */
@Composable
fun PairingDigits(code: String, modifier: Modifier = Modifier) {
    val digits = code.filter { it.isDigit() }
    val tablet = LocalForm.current.tablet
    val reduced = LocalReducedMotion.current
    val style = Tt.type.code.copy(fontSize = if (tablet) 80.sp else 64.sp)
    val anims = remember(digits) { digits.map { Animatable(if (reduced) 1f else 0f) } }
    LaunchedEffect(digits, reduced) {
        if (reduced) return@LaunchedEffect
        coroutineScope {
            anims.forEachIndexed { i, a ->
                launch {
                    delay(120L + i * 55L)
                    a.animateTo(1f, Springs.bouncy())
                }
            }
        }
    }
    val groupGap = with(LocalDensity.current) { (style.fontSize * 0.35f).toDp() }
    Row(
        modifier.semantics(mergeDescendants = true) { contentDescription = "Code " + digits.toList().joinToString(" ") },
        horizontalArrangement = Arrangement.Center,
    ) {
        digits.forEachIndexed { i, ch ->
            if (i == 3 && digits.length == 6) Spacer(Modifier.width(groupGap))
            val a = anims[i]
            Text(
                ch.toString(), style = style, color = Tt.colors.ink,
                modifier = Modifier.clearAndSetSemantics { }.graphicsLayer {
                    alpha = a.value.coerceIn(0f, 1f)
                    translationY = (1f - a.value) * 18.dp.toPx()
                },
            )
        }
    }
}

/** "Expires in 1:54" and a line that drains over the session's life. */
@Composable
fun ExpiryLine(entry: SessionEntry?, expiresAt: Long, now: Long, modifier: Modifier = Modifier) {
    val total = (expiresAt - (entry?.firstSeen ?: (expiresAt - 120_000))).coerceAtLeast(1).toFloat()
    val left = (expiresAt - now).coerceAtLeast(0)
    Row(modifier.fillMaxWidth().widthIn(max = 420.dp), verticalAlignment = Alignment.CenterVertically) {
        Text(
            if (left > 0) "Expires in ${Format.countdown(left)}" else "Expired",
            style = Tt.type.meta.copy(fontFeatureSettings = "tnum"), color = Tt.colors.ink2,
        )
        Spacer(Modifier.width(12.dp))
        ProgressLine(left / total, Modifier.weight(1f), color = Tt.colors.ink2, track = Tt.colors.paper3)
    }
}

/** This device and the other (as an outline until paired) on a small desk with its front edge. */
@Composable
fun PairBand(
    env: Env,
    hub: HubState,
    ss: SyncState,
    peer: PeerInfo,
    ghost: Boolean,
    height: Dp,
    objH: Dp,
    horizon: Dp,
    arrive: Boolean = false,
    maxWidth: Dp = Dp.Unspecified,
) {
    val selfData = FaceLogic.forSelf(env.selfWord, ss, hub.self?.id, hub.self?.status)
    val peerSpec = Models.select(peer.deviceType, null, peer.name)
    // Once paired, the new device's face carries what it has told this one already.
    val paired = hub.pairedDevice(peer.id)
    val peerData = when {
        ghost -> null
        paired != null -> FaceLogic.forPaired(paired, ss, System.currentTimeMillis())
        else -> dev.axihub.ui.device.FaceData(FaceRole.COMPUTER)
    }
    DeskBand(
        listOf(
            BandItem("self", env.selfModel(hub.self?.id), selfData, FaceMode.Idle, tag = env.selfWord, label = env.selfWord),
            BandItem(peer.id, paired?.let { env.model(it) } ?: peerSpec, peerData, FaceMode.Idle, tag = peer.name, ghost = ghost, arrive = arrive, label = peer.name),
        ),
        height = height, objectHeight = objH, horizon = horizon, pad = 40.dp, gap = 72.dp, centerTags = true, edge = true, maxWidth = maxWidth,
    )
}
