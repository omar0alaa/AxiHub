package dev.axihub.ui.screens

import dev.axihub.core.ClipboardKind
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
import dev.axihub.core.ConnectionState
import dev.axihub.core.PairedDevice
import dev.axihub.hub.HubState
import dev.axihub.sync.isFinal
import dev.axihub.sync.Availability
import dev.axihub.sync.Caps
import dev.axihub.sync.DeviceTab
import dev.axihub.sync.Features
import dev.axihub.sync.SyncBusy
import dev.axihub.sync.SyncController
import dev.axihub.sync.SyncState
import dev.axihub.sync.Transfers
import dev.axihub.ui.components.AxiButton
import dev.axihub.ui.components.Banner
import dev.axihub.ui.components.BannerTone
import dev.axihub.ui.components.Hairline
import dev.axihub.ui.components.Note
import dev.axihub.ui.components.Section
import dev.axihub.ui.components.TextLink
import dev.axihub.ui.format.FeatureArea
import dev.axihub.ui.format.Format
import dev.axihub.ui.theme.Axi
import dev.axihub.ui.theme.AxiIcons
import dev.axihub.ui.theme.tabular

/** How many active notifications the overview shows before pointing at the Notifications tab. */
private const val OVERVIEW_ACTIVE = 3

private fun usable(a: Availability?) = a == Availability.Ready || a == Availability.Off

/**
 * What is going on with a device now: its active notifications, transfers in progress, the
 * clipboard, its status, and what is still to come.
 */
@Composable
fun DeviceOverview(
    device: PairedDevice,
    features: Map<String, Availability>,
    state: HubState,
    ss: SyncState,
    sync: SyncController,
    now: Long,
    online: Boolean,
    onTab: (DeviceTab) -> Unit,
) {
    val noCore = features.values.all { it == Availability.NoCore }
    if (noCore) {
        Spacer(Modifier.height(24.dp))
        Banner(
            "Everyday sync is not running",
            "Clipboard, notifications, files and ring work through the hub on this device. " +
                "While the hub is off, or if it does not include them, they show as not available.",
            tone = BannerTone.INFO,
        )
    }

    val notif = features[Caps.NOTIFICATIONS]
    if (usable(notif)) {
        val active = ss.activeFor(device.id)
        Section(
            "Notifications",
            trailing = { TextLink(if (notif == Availability.Ready) "History" else "Open", onClick = { onTab(DeviceTab.NOTIFICATIONS) }) },
        ) {
            when {
                notif == Availability.Off -> Note("${Features.unavailableReason(notif, device.name, "Notification sync")} Its history from before is on the Notifications tab.")
                active.isEmpty() -> Note("Nothing active on ${device.name}${if (online) " right now" else " when it was last connected"}.")
                else -> {
                    for (item in active.take(OVERVIEW_ACTIVE)) NotificationRow(item, device.name, online, active = true, now = now, sync = sync, ss = ss)
                    if (active.size > OVERVIEW_ACTIVE) {
                        TextLink("${active.size - OVERVIEW_ACTIVE} more active", onClick = { onTab(DeviceTab.NOTIFICATIONS) }, modifier = Modifier.padding(top = 4.dp))
                    }
                }
            }
        }
    }

    val running = Transfers.ordered(ss.transfersWith(device.id).filter { !it.state.isFinal })
    if (running.isNotEmpty()) {
        Section("In progress", trailing = { TextLink("All transfers", onClick = { onTab(DeviceTab.FILES) }) }) {
            for (t in running) TransferRow(t, device.name, sync, ss, now)
        }
    }

    val clip = features[Caps.CLIPBOARD]
    if (usable(clip)) ClipboardSection(device, clip!!, state, ss, sync, now, online)

    val statusOff = "status" in device.disabledCapabilities
    Section("Status") {
        when {
            statusOff -> Note("You switched off status for this device, so neither side shares battery or network any more. Turn it back on under Details.")
            device.status == null -> Note("No status yet. ${device.name} sends it once it connects.")
            else -> StatusFacts(device.status!!, now, stale = device.state != ConnectionState.ONLINE)
        }
    }

    val supported = buildSet {
        add("status")
        Caps.PHASE2.filter { Features.selfSupports(ss, state.self?.capabilities, it) }.forEach { add(it) }
    }
    UpcomingAreas(FeatureArea.Target(device.deviceType, device.platform), supported)
}

/** The clipboard with one device: the last content synced, how this device sends, and send now. */
@Composable
private fun ClipboardSection(device: PairedDevice, a: Availability, state: HubState, ss: SyncState, sync: SyncController, now: Long, online: Boolean) {
    val context = LocalContext.current
    val app = context.applicationContext as AxiHubApp
    val c = Axi.colors
    Section("Clipboard") {
        if (a == Availability.Off) {
            Note(Features.unavailableReason(a, device.name, "Clipboard sync").orEmpty())
            return@Section
        }
        val last = ss.lastClipboard
        if (last != null) {
            val selfId = state.self?.id
            val from = when (last.origin) {
                device.id -> "From ${device.name}"
                "", selfId -> "From this device"
                else -> "From ${state.pairedDevice(last.origin)?.name ?: "another device"}"
            }
            Column(Modifier.fillMaxWidth().padding(vertical = 12.dp)) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Icon(
                        when (last.origin) {
                            device.id -> AxiIcons.ArrowDownLeft
                            "", selfId -> AxiIcons.ArrowUpRight
                            else -> AxiIcons.Clipboard
                        },
                        null, tint = c.inkMuted, modifier = Modifier.size(16.dp))
                    Spacer(Modifier.width(6.dp))
                    Text("$from · ${Format.relative(last.time.toLong(), now)}", style = Axi.type.label.tabular(), color = c.inkMuted)
                }
                Spacer(Modifier.height(4.dp))
                Text(
                    if (last.kind == ClipboardKind.TEXT) last.text.orEmpty() else "Image · ${Transfers.size(last.size.toLong())}",
                    style = Axi.type.body, color = c.ink, maxLines = 3, overflow = TextOverflow.Ellipsis,
                )
            }
            Hairline()
        }
        Note(
            if (ss.automaticClipboard) "Copies on this device are sent as you make them. ${device.name}'s copies arrive here and are put on the clipboard."
            else "Copies on this device are sent when you use the Send clipboard tile in quick settings, or share text to AxiHub. " +
                "${device.name}'s copies arrive here by themselves.",
        )
        if (ss.clipboardSettings?.autoApply == false) Note("Received content is not put on this device's clipboard (Settings > Clipboard).")
        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            AxiButton(
                "Send clipboard to ${device.name}", icon = AxiIcons.Clipboard, enabled = online && a == Availability.Ready,
                busy = ss.isBusy(SyncBusy.sendClipboard(device.id)),
                onClick = {
                    // The app has focus here, so it may read the clipboard.
                    val max = (ss.clipboardSettings?.maxImageBytes ?: (10uL * 1024u * 1024u)).toLong()
                    val read = app.platform.clipboard.read(max)
                    if (read == null) app.controller.notice("The clipboard is empty", true)
                    else sync.sendClipboard(device.id, read.content, read.sensitive, via = "device page")
                },
            )
        }
        if (!online) Note("Sending works while ${device.name} is online.")
        Spacer(Modifier.height(8.dp))
    }
}
