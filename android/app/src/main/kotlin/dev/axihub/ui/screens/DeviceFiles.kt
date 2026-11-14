package dev.axihub.ui.screens

import dev.axihub.core.Transfer
import dev.axihub.core.TransferDirection
import dev.axihub.core.TransferState
import android.content.ActivityNotFoundException
import android.content.Intent
import android.net.Uri
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.axihub.AxiHubApp
import dev.axihub.core.PairedDevice
import dev.axihub.sync.isFinal
import dev.axihub.sync.Availability
import dev.axihub.sync.Caps
import dev.axihub.sync.Features
import dev.axihub.sync.SyncBusy
import dev.axihub.sync.SyncController
import dev.axihub.sync.SyncState
import dev.axihub.sync.Transfers
import dev.axihub.ui.components.AxiButton
import dev.axihub.ui.components.ButtonKind
import dev.axihub.ui.components.Hairline
import dev.axihub.ui.components.Note
import dev.axihub.ui.components.ProgressTrack
import dev.axihub.ui.components.Section
import dev.axihub.ui.components.TextLink
import dev.axihub.ui.format.Format
import dev.axihub.ui.theme.Axi
import dev.axihub.ui.theme.AxiIcons
import dev.axihub.ui.theme.tabular

/** Sending to a device and the transfers with it: waiting for you, in progress, recent. */
@Composable
fun DeviceFiles(
    device: PairedDevice,
    features: Map<String, Availability>,
    ss: SyncState,
    sync: SyncController,
    now: Long,
    online: Boolean,
    onSendFiles: () -> Unit,
    onSendLink: () -> Unit,
) {
    val files = features[Caps.FILES]
    val link = features[Caps.LINK]
    Section("Send to ${device.name}") {
        Spacer(Modifier.height(16.dp))
        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            if (files == Availability.Ready) {
                AxiButton("Choose files…", onClick = onSendFiles, icon = AxiIcons.Upload, kind = ButtonKind.PRIMARY, enabled = online, busy = ss.isBusy(SyncBusy.sendFiles(device.id)))
            }
            if (link == Availability.Ready) AxiButton("Send a link…", onClick = onSendLink, icon = AxiIcons.Link, enabled = online)
        }
        listOfNotNull(
            files?.let { Features.unavailableReason(it, device.name, "Sending files") },
            link?.let { Features.unavailableReason(it, device.name, "Sending links") },
        ).forEach { Note(it) }
        Note(
            if (!online) "Sending works while ${device.name} is online."
            else "You can also share from any app: choose AxiHub in the share sheet, then ${device.name}.",
        )
    }

    val all = Transfers.ordered(ss.transfersWith(device.id))
    val waiting = all.filter { it.state == TransferState.OFFERED && it.direction == TransferDirection.INCOMING }
    val running = all.filter { !it.state.isFinal && it !in waiting }
    val recent = all.filter { it.state.isFinal }
    if (waiting.isNotEmpty()) Section("Waiting for you") { for (t in waiting) TransferRow(t, device.name, sync, ss, now) }
    if (running.isNotEmpty()) Section("In progress") { for (t in running) TransferRow(t, device.name, sync, ss, now) }
    Section(
        "Recent",
        trailing = {
            if (recent.isNotEmpty()) TextLink("Clear finished", onClick = { sync.clearFinishedTransfers() }, enabled = !ss.isBusy(SyncBusy.CLEAR_TRANSFERS))
        },
    ) {
        if (recent.isEmpty()) Note("Nothing sent to or received from ${device.name} yet.")
        for (t in recent) TransferRow(t, device.name, sync, ss, now)
    }
    val auto = ss.fileSettings?.autoAccept != false
    Note(
        "Files from ${device.name} are saved in Downloads/AxiHub, where other apps can open them. " +
            if (auto) "They are accepted without asking." else "You accept each one (Settings > Files and links).",
        modifier = Modifier.padding(top = 8.dp),
    )
}

/** One transfer: direction, what, its state or progress, and what can be done with it. */
@Composable
fun TransferRow(t: Transfer, peerName: String, sync: SyncController, ss: SyncState, now: Long) {
    val c = Axi.colors
    val context = LocalContext.current
    val incoming = t.direction == TransferDirection.INCOMING
    val busy = ss.isBusy(SyncBusy.transfer(t.id))
    Column(Modifier.fillMaxWidth().padding(vertical = 12.dp)) {
        Row(verticalAlignment = Alignment.Top) {
            Icon(if (incoming) AxiIcons.ArrowDownLeft else AxiIcons.ArrowUpRight, contentDescription = if (incoming) "From $peerName" else "To $peerName", tint = c.inkMuted, modifier = Modifier.padding(top = 2.dp).size(18.dp))
            Spacer(Modifier.width(12.dp))
            Column(Modifier.weight(1f)) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(Transfers.what(t), style = Axi.type.bodyMedium, color = c.ink, modifier = Modifier.weight(1f), maxLines = 1, overflow = TextOverflow.Ellipsis)
                    Text(Format.relative(t.startedAt.toLong(), now), style = Axi.type.label.tabular(), color = c.inkFaint)
                }
                if (t.items.size > 1) {
                    Text(t.items.take(3).joinToString(", ") { it.name.substringAfterLast('/') } + if (t.items.size > 3) ", …" else "", style = Axi.type.label, color = c.inkMuted, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
                Text(
                    Transfers.stateLine(t), style = Axi.type.bodySmall.tabular(),
                    color = if (t.state == TransferState.FAILED) c.danger else if (t.state == TransferState.DONE) c.accentInk else c.inkMuted,
                    modifier = Modifier.padding(top = 2.dp),
                )
                if (t.state == TransferState.TRANSFERRING) {
                    Spacer(Modifier.height(8.dp))
                    ProgressTrack(Transfers.fraction(t))
                }
                val buttons = t.state == TransferState.OFFERED || t.state == TransferState.TRANSFERRING ||
                    (t.state == TransferState.DONE && incoming && t.savedPaths.size == 1)
                if (buttons) {
                    Spacer(Modifier.height(10.dp))
                    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        when {
                            t.state == TransferState.OFFERED && incoming -> {
                                AxiButton("Accept", onClick = { sync.acceptTransfer(t.id) }, kind = ButtonKind.PRIMARY, small = true, busy = busy)
                                AxiButton("Decline", onClick = { sync.declineTransfer(t.id) }, small = true, enabled = !busy)
                            }
                            !t.state.isFinal -> AxiButton("Cancel", onClick = { sync.cancelTransfer(t.id) }, icon = AxiIcons.Close, kind = ButtonKind.GHOST, small = true, busy = busy)
                            else -> AxiButton("Open", onClick = { open(context, t) }, icon = AxiIcons.External, small = true)
                        }
                    }
                }
            }
        }
    }
    Hairline()
}

private fun open(context: android.content.Context, t: Transfer) {
    val uri = Uri.parse(t.savedPaths.single())
    val mime = t.items.singleOrNull()?.mime ?: runCatching { context.contentResolver.getType(uri) }.getOrNull() ?: "*/*"
    try {
        context.startActivity(Intent(Intent.ACTION_VIEW).setDataAndType(uri, mime).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK))
    } catch (_: ActivityNotFoundException) {
        (context.applicationContext as AxiHubApp).controller.notice("No app here opens this kind of file", true)
    }
}
