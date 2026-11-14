package dev.axihub.ui.screens

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import dev.axihub.core.PairingDirection
import dev.axihub.hub.Busy
import dev.axihub.hub.HubController
import dev.axihub.hub.HubState
import dev.axihub.hub.SessionEntry
import dev.axihub.ui.components.DeviceIcon
import dev.axihub.ui.components.LocalWidePage
import dev.axihub.ui.components.PairingCodeText
import dev.axihub.ui.format.Format
import dev.axihub.ui.rememberNow
import dev.axihub.ui.theme.Axi
import dev.axihub.ui.theme.tabular

/**
 * The question for the user, over any page: an incoming request (with its code, or for a
 * token, "X used this device's pairing code"), or the compare step of a pairing this device
 * started. Explicit accept and decline; dismissing it does not answer.
 */
@Composable
fun PairingPrompt(entry: SessionEntry, state: HubState, controller: HubController) {
    val s = entry.session
    val now = rememberNow(1_000)
    val (title, text) = Format.pairingRequestText(s)
    val busy = state.isBusy(Busy.answer(s.sessionId))
    Dialog(onDismissRequest = {}, properties = DialogProperties(dismissOnBackPress = false, dismissOnClickOutside = false)) {
        Column(
            Modifier
                .widthIn(max = 460.dp)
                .fillMaxWidth()
                .background(Axi.colors.surface, Axi.lg)
                .border(1.dp, Axi.colors.line, Axi.lg)
                .verticalScroll(rememberScrollState())
                .padding(24.dp)
                .semantics { paneTitle = title },
        ) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                DeviceIcon(s.peer.deviceType, size = 28.dp)
                Spacer(Modifier.width(12.dp))
                Column {
                    Text(title, style = Axi.type.heading, color = Axi.colors.ink)
                    Text(
                        if (s.direction == PairingDirection.INCOMING) "${Format.deviceType(s.peer.deviceType)} asking to pair" else "You started this pairing",
                        style = Axi.type.bodySmall, color = Axi.colors.inkMuted,
                    )
                }
            }
            Spacer(Modifier.height(20.dp))
            val code = s.code
            if (code != null) {
                Text("Does ${s.peer.name} show the same code?", style = Axi.type.title, color = Axi.colors.ink)
                Spacer(Modifier.height(12.dp))
                PairingCodeText(code)
                Spacer(Modifier.height(12.dp))
                Text("Only pair if the six digits match exactly. If they don't, someone else may be trying to pair.", style = Axi.type.bodySmall, color = Axi.colors.inkMuted)
            } else {
                Text(text, style = Axi.type.body, color = Axi.colors.ink)
                Spacer(Modifier.height(8.dp))
                Text("Accept only if you just showed or sent this device's code to ${s.peer.name}.", style = Axi.type.bodySmall, color = Axi.colors.inkMuted)
            }
            Spacer(Modifier.height(20.dp))
            androidx.compose.runtime.CompositionLocalProvider(LocalWidePage provides false) {
                AnswerButtons(
                    accept = if (code != null) "Codes match, pair" else "Pair",
                    decline = if (code != null) "They don't match" else "Decline",
                    busy = busy,
                    onAccept = { controller.answer(s.sessionId, true) },
                    onDecline = { controller.answer(s.sessionId, false) },
                )
            }
            Spacer(Modifier.height(12.dp))
            Text(
                "Expires in ${Format.countdown(s.expiresAt.toLong() - now)}",
                style = Axi.type.label.tabular(), color = Axi.colors.inkMuted,
            )
        }
    }
}
