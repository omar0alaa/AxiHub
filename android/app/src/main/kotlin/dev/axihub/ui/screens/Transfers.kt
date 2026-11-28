package dev.axihub.ui.screens

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import dev.axihub.core.TransferDirection
import dev.axihub.core.TransferState
import dev.axihub.hub.HubState
import dev.axihub.sync.Patches
import dev.axihub.sync.SyncBusy
import dev.axihub.sync.SyncState
import dev.axihub.sync.Transfers
import dev.axihub.sync.isFinal
import dev.axihub.ui.LocalEnv
import dev.axihub.ui.openTransfer
import dev.axihub.ui.components.ButtonKind
import dev.axihub.ui.components.ButtonSize
import dev.axihub.ui.components.IconWell
import dev.axihub.ui.components.Paper
import dev.axihub.ui.components.PaperList
import dev.axihub.ui.components.Section
import dev.axihub.ui.components.TransferRow
import dev.axihub.ui.components.TtButton
import dev.axihub.ui.components.TtDialog
import dev.axihub.ui.components.TtSwitch
import dev.axihub.ui.theme.Tt
import dev.axihub.ui.theme.TtIcons

/**
 * Every transfer, with every device: waiting for you, in progress, then the finished ones
 * (Clear finished forgets them here and in the hub).
 */
@Composable
fun TransfersScreen(hub: HubState, ss: SyncState) {
    val env = LocalEnv.current
    val context = LocalContext.current
    val all = Transfers.ordered(ss.transfers.values)
    val waiting = all.filter { it.state == TransferState.OFFERED && it.direction == TransferDirection.INCOMING }
    val running = all.filter { !it.state.isFinal && it !in waiting }
    val done = all.filter { it.state.isFinal }
    fun peer(id: String) = hub.pairedDevice(id)?.name ?: "a device"
    val open: (dev.axihub.core.Transfer) -> Unit = { t -> openTransfer(context, t) { env.snack.show(it) } }
    ScrollPage(title = "Transfers", onBack = env.back, readingWidth = 760.dp) {
        if (all.isEmpty()) {
            Paper(Modifier.padding(top = 8.dp)) {
                Text("Nothing sent or received yet. Send from a device's page, or share a file to AxiHub from any app.", style = Tt.type.body, color = Tt.colors.ink2)
            }
        }
        if (waiting.isNotEmpty()) Section("Waiting for you") {
            PaperList(rows = waiting.map { t -> { TransferRow(t, peer(t.peer), env.sync, ss, open, showPeer = true) } })
        }
        if (running.isNotEmpty()) Section("In progress") {
            PaperList(rows = running.map { t -> { TransferRow(t, peer(t.peer), env.sync, ss, open, showPeer = true) } })
        }
        if (done.isNotEmpty()) Section("Recent", trailing = {
            TtButton("Clear finished", { env.sync.clearFinishedTransfers() }, kind = ButtonKind.QUIET, size = ButtonSize.SMALL, enabled = !ss.isBusy(SyncBusy.CLEAR_TRANSFERS))
        }) {
            PaperList(rows = done.map { t -> { TransferRow(t, peer(t.peer), env.sync, ss, open, showPeer = true) } })
        }
        MetaNote(
            "Received files go to Downloads/AxiHub, where other apps can open them. " +
                if (ss.fileSettings?.autoAccept != false) "Files from your own devices save without asking." else "You choose Save or Decline for each one.",
        )
    }
}

/**
 * An incoming file, when automatic saving is off (DESIGN.md decision 3): "Save this file?",
 * from whom and how big, where it goes, a switch to save automatically from now on, and
 * Decline or Save. One offer at a time; the others wait their turn.
 */
@Composable
fun IncomingFileDialog(hub: HubState, ss: SyncState) {
    val env = LocalEnv.current
    var answered by remember { mutableStateOf(setOf<String>()) }
    val offer = ss.transfers.values
        .filter { it.direction == TransferDirection.INCOMING && it.state == TransferState.OFFERED && it.id !in answered }
        .minByOrNull { it.startedAt } ?: return
    val from = hub.pairedDevice(offer.peer)?.name ?: "Another device"
    var always by rememberSaveable(offer.id) { mutableStateOf(false) }
    val many = offer.items.size > 1
    val image = offer.items.all { it.mime?.startsWith("image/") == true }
    fun answer(save: Boolean) {
        answered = answered + offer.id
        if (save) {
            if (always) env.sync.updateFileSettings(Patches.files(autoAccept = true))
            env.sync.acceptTransfer(offer.id)
        } else env.sync.declineTransfer(offer.id)
    }
    TtDialog(onDismiss = {}, title = "Save this file?", dismissible = false) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            IconWell(if (image) TtIcons.Image else TtIcons.File, size = 64.dp)
            Spacer(Modifier.width(14.dp))
            Column {
                Text(if (many) "Save these ${offer.items.size} files?" else "Save this file?", style = Tt.type.head, color = Tt.colors.ink)
                Text("From $from · ${Transfers.size(offer.bytesTotal.toLong())}", style = Tt.type.meta.copy(fontFeatureSettings = "tnum"), color = Tt.colors.ink2, modifier = Modifier.padding(top = 4.dp))
            }
        }
        Text(
            if (many) offer.items.take(4).joinToString("\n") { it.name.substringAfterLast('/') } + if (offer.items.size > 4) "\n…" else "" else Transfers.what(offer),
            style = Tt.type.body.copy(fontWeight = FontWeight(600)), color = Tt.colors.ink, modifier = Modifier.padding(top = 16.dp),
        )
        Text("It goes to Downloads/AxiHub.", style = Tt.type.body, color = Tt.colors.ink2, modifier = Modifier.padding(top = 4.dp))
        Row(
            Modifier.fillMaxWidth().padding(top = 12.dp).heightIn(min = 48.dp).clickable(role = Role.Switch) { always = !always },
            verticalAlignment = Alignment.CenterVertically,
        ) {
            TtSwitch(always)
            Spacer(Modifier.width(12.dp))
            Text("Save files automatically from now on", style = Tt.type.body, color = Tt.colors.ink, modifier = Modifier.weight(1f))
        }
        Row(Modifier.fillMaxWidth().padding(top = 20.dp), horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.End)) {
            TtButton("Decline", { answer(false) }, kind = ButtonKind.QUIET)
            TtButton("Save", { answer(true) }, kind = ButtonKind.PRIMARY)
        }
    }
}
