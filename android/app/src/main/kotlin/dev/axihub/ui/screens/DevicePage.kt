package dev.axihub.ui.screens

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Icon
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import dev.axihub.AxiHubApp
import dev.axihub.core.ConnectionState
import dev.axihub.core.DeviceStatus
import dev.axihub.core.PairedDevice
import dev.axihub.hub.Busy
import dev.axihub.hub.HubController
import dev.axihub.hub.HubState
import dev.axihub.hub.PingView
import dev.axihub.sync.Availability
import dev.axihub.sync.Caps
import dev.axihub.sync.DeviceTab
import dev.axihub.sync.Features
import dev.axihub.sync.SyncBusy
import dev.axihub.sync.SyncController
import dev.axihub.sync.SyncState
import dev.axihub.ui.PageColumn
import dev.axihub.ui.components.AxiButton
import dev.axihub.ui.components.ButtonKind
import dev.axihub.ui.components.DeviceIcon
import dev.axihub.ui.components.Fact
import dev.axihub.ui.components.FactText
import dev.axihub.ui.components.Lamp
import dev.axihub.ui.components.LocalWidePage
import dev.axihub.ui.components.Note
import dev.axihub.ui.components.PageTabs
import dev.axihub.ui.components.Section
import dev.axihub.ui.components.SwitchRow
import dev.axihub.ui.components.Well
import dev.axihub.ui.format.FeatureArea
import dev.axihub.ui.format.Format
import dev.axihub.ui.rememberNow
import dev.axihub.ui.theme.Axi
import dev.axihub.ui.theme.AxiIcons
import dev.axihub.ui.theme.tabular
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/**
 * A paired device's page. A fixed head (icon, name, kind, the actions: send files, send a link,
 * ring), the lamp-led state line, then the page's views as tabs: Overview (what is going on
 * now), Notifications (active and history), Files (send and transfers) and Details (connection,
 * capability switches, pairing). A view appears only when it can hold something for this device.
 */
@Composable
fun DevicePage(
    device: PairedDevice,
    tab: DeviceTab,
    onTab: (DeviceTab) -> Unit,
    state: HubState,
    controller: HubController,
    sync: SyncController,
    ss: SyncState,
) {
    val now = rememberNow()
    val features = remember(ss, state.self?.capabilities, device) { Features.forDevice(ss, state.self?.capabilities, device) }
    val tabs = Features.tabs(features)
    val current = if (tab in tabs) tab else DeviceTab.OVERVIEW
    val online = device.state == ConnectionState.ONLINE && state.running
    var linkOpen by remember { mutableStateOf(false) }
    val sendFiles = rememberSendFiles(device, sync) { onTab(DeviceTab.FILES) }
    // The core says when a ring ends (ring_state_changed): stopped here, silenced there, or the connection was lost.
    val ringing = ss.ringingOut[device.id] != null

    val filesReady = features[Caps.FILES] == Availability.Ready
    val linkReady = features[Caps.LINK] == Availability.Ready
    val ringReady = features[Caps.RING] == Availability.Ready
    val anyAction = filesReady || linkReady || ringReady
    // On a phone the three actions fit on one line as small buttons.
    val small = !LocalWidePage.current

    PageColumn(maxWidth = if (current == DeviceTab.NOTIFICATIONS) 1120.dp else 760.dp) {
        DeviceHead(
            icon = { DeviceIcon(device.deviceType, size = 40.dp) },
            name = device.name,
            kind = Format.kindLine(device.deviceType, device.platform),
            actions = {
                FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    if (filesReady) AxiButton(if (small) "Files…" else "Send files…", onClick = sendFiles, icon = AxiIcons.Upload, enabled = online, busy = ss.isBusy(SyncBusy.sendFiles(device.id)), small = small)
                    if (linkReady) AxiButton(if (small) "Link…" else "Send link…", onClick = { linkOpen = true }, icon = AxiIcons.Link, enabled = online, small = small)
                    if (ringReady) {
                        AxiButton(
                            if (ringing) "Stop ringing" else "Ring",
                            onClick = { if (ringing) sync.stopRing(device.id) else sync.ring(device.id) },
                            icon = if (ringing) AxiIcons.BellOff else AxiIcons.BellRing,
                            kind = if (ringing) ButtonKind.PRIMARY else ButtonKind.DEFAULT,
                            enabled = online || ringing,
                            busy = ss.isBusy(SyncBusy.ring(device.id)),
                            small = small,
                        )
                    }
                    // Without phase 2 the head keeps phase 1's one action.
                    if (!anyAction) PingButton(state, device, controller)
                }
            },
        )
        StateLine(device.state, Format.state(device.state), Format.connectionDetail(device, now))
        HeadNote(
            when {
                ringing -> "${device.name} is ringing. It rings until someone stops it there, or you stop it here."
                !anyAction -> pingText(state.pings[device.id], device.name, device.state == ConnectionState.ONLINE && state.running)
                else -> ""
            },
            ping = state.pings[device.id],
        )

        PageTabs(
            tabs = tabs, selected = current, label = { it.label },
            count = { if (it == DeviceTab.NOTIFICATIONS) ss.activeFor(device.id).size else null },
            onSelect = onTab,
        )

        when (current) {
            DeviceTab.OVERVIEW -> DeviceOverview(device, features, state, ss, sync, now, online, onTab)
            DeviceTab.NOTIFICATIONS -> DeviceNotifications(device, features, ss, sync, now, online)
            DeviceTab.FILES -> DeviceFiles(device, features, ss, sync, now, online, onSendFiles = sendFiles, onSendLink = { linkOpen = true })
            DeviceTab.DETAILS -> DeviceDetails(device, state, controller, now, showPing = anyAction)
        }
    }

    if (linkOpen) SendLinkDialog(device.name, onSend = { sync.sendLink(device.id, it) }, onClose = { linkOpen = false })
}

/** Opens the system file picker and sends what was chosen to [device]. */
@Composable
fun rememberSendFiles(device: PairedDevice, sync: SyncController, onStarted: () -> Unit): () -> Unit {
    val context = LocalContext.current
    val app = context.applicationContext as AxiHubApp
    val scope = rememberCoroutineScope()
    val launcher = rememberLauncherForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) { uris ->
        if (uris.isEmpty()) return@rememberLauncherForActivityResult
        scope.launch {
            // Opened now, while the picker's read grant is certainly valid.
            val items = withContext(Dispatchers.IO) { uris.mapNotNull { app.transferIo.register(it) } }
            if (items.isEmpty()) {
                app.controller.notice("AxiHub could not open the chosen files", true)
                return@launch
            }
            sync.sendContent(device.id, items, onFailed = { items.forEach { app.transferIo.close(it.id) } })
            onStarted()
        }
    }
    return { launcher.launch(arrayOf("*/*")) }
}

@Composable
private fun SendLinkDialog(deviceName: String, onSend: (String) -> Unit, onClose: () -> Unit) {
    var text by rememberSaveable { mutableStateOf("") }
    AlertDialog(
        onDismissRequest = onClose,
        containerColor = Axi.colors.surface,
        shape = Axi.lg,
        title = { Text("Send a link to $deviceName", style = Axi.type.heading, color = Axi.colors.ink) },
        text = {
            Column {
                Text("A link opens there, or waits in a notification. Short text shows as a notification you can copy from.", style = Axi.type.bodySmall, color = Axi.colors.inkMuted)
                Spacer(Modifier.height(12.dp))
                OutlinedTextField(
                    value = text, onValueChange = { text = it }, maxLines = 4,
                    placeholder = { Text("https://…", style = Axi.type.body, color = Axi.colors.inkFaint) },
                    textStyle = Axi.type.body.copy(color = Axi.colors.ink),
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri, autoCorrectEnabled = false),
                    shape = Axi.md,
                    colors = OutlinedTextFieldDefaults.colors(
                        focusedBorderColor = Axi.colors.brass, unfocusedBorderColor = Axi.colors.lineStrong,
                        focusedContainerColor = Axi.colors.surface, unfocusedContainerColor = Axi.colors.surface, cursorColor = Axi.colors.ink,
                    ),
                    modifier = Modifier.fillMaxWidth(),
                )
            }
        },
        confirmButton = {
            AxiButton("Send", kind = ButtonKind.PRIMARY, icon = AxiIcons.Send, enabled = text.isNotBlank(), onClick = {
                onSend(text)
                onClose()
            })
        },
        dismissButton = { AxiButton("Cancel", onClick = onClose, kind = ButtonKind.GHOST) },
    )
}

@Composable
private fun PingButton(state: HubState, device: PairedDevice, controller: HubController) {
    val canPing = device.state == ConnectionState.ONLINE && state.running
    AxiButton("Ping", onClick = { controller.ping(device.id) }, icon = AxiIcons.Activity, enabled = canPing, busy = state.pings[device.id] == PingView.Running)
}

private fun pingText(ping: PingView?, name: String, canPing: Boolean): String = when (ping) {
    is PingView.Answered -> "Answered in ${Format.rtt(ping.result.rttMs)} over a ${if (ping.result.path == dev.axihub.core.PathKind.DIRECT) "direct" else "relayed"} path."
    is PingView.Failed -> ping.message
    PingView.Running -> "Pinging $name…"
    null -> if (!canPing) "Ping works while $name is online." else ""
}

@Composable
private fun HeadNote(text: String, ping: PingView?) {
    if (text.isEmpty()) return
    Text(
        text,
        style = Axi.type.bodySmall.tabular(),
        color = if (ping is PingView.Failed) Axi.colors.danger else if (ping is PingView.Answered) Axi.colors.accentInk else Axi.colors.inkFaint,
        modifier = Modifier.padding(top = 8.dp).semantics { liveRegion = LiveRegionMode.Polite },
    )
}

// ---- Details: connection, capabilities, pairing ----

@Composable
private fun DeviceDetails(device: PairedDevice, state: HubState, controller: HubController, now: Long, showPing: Boolean) {
    val wide = LocalWidePage.current
    var confirmUnpair by remember { mutableStateOf(false) }
    val ping = state.pings[device.id]
    val canPing = device.state == ConnectionState.ONLINE && state.running

    // A ping result is news for a short while, then it fades back into the facts.
    LaunchedEffect(ping) {
        if (ping is PingView.Answered || ping is PingView.Failed) {
            delay(10_000)
            controller.clearPing(device.id)
        }
    }

    Section("Connection", trailing = if (showPing) ({ PingButton(state, device, controller) }) else null) {
        if (showPing) HeadNote(pingText(ping, device.name, canPing), ping)
        Fact("State") { FactText(Format.state(device.state)) }
        Fact("Path", detail = device.path?.let(Format::pathDetail)) {
            FactText(device.path?.let(Format::path) ?: "Not connected", muted = device.path == null)
        }
        Fact("Latency") {
            val rtt = device.rttMs
            if (rtt != null && device.state == ConnectionState.ONLINE) {
                Text(Format.rtt(rtt), style = Axi.type.bodyMedium.tabular(), color = Axi.colors.ink)
            } else {
                FactText("Not measured", muted = true)
            }
        }
        Fact("Last seen") {
            when {
                device.state == ConnectionState.ONLINE -> FactText("Now")
                device.lastSeen != null -> FactText(Format.relative(device.lastSeen!!.toLong(), now))
                else -> FactText("Never connected", muted = true)
            }
        }
    }

    Section("Capabilities", description = "What ${device.name} and this device share. Switching one off stops it both ways.") {
        if (device.capabilities.isEmpty()) {
            Note("${device.name} tells this device what it can do when it first connects. Nothing has arrived yet.")
        } else {
            for (cap in device.capabilities) {
                val (title, description) = FeatureArea.describeCapability(cap.id)
                SwitchRow(
                    title = title,
                    description = description,
                    checked = cap.id !in device.disabledCapabilities,
                    enabled = !state.isBusy(Busy.capability(device.id, cap.id)) && state.running,
                ) { controller.setCapabilityEnabled(device.id, cap.id, it) }
            }
        }
    }

    Section("Pairing") {
        Fact("Paired") { FactText(Format.date(device.pairedAt.toLong(), now)) }
        Fact("Device ID") {
            Well(Format.deviceId(device.id, full = true), copyLabel = "device ID", modifier = Modifier.padding(top = 4.dp))
        }
        Spacer(Modifier.height(20.dp))
        if (wide) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                UnpairText(device.name, Modifier.weight(1f))
                Spacer(Modifier.width(16.dp))
                UnpairButton(state, device) { confirmUnpair = true }
            }
        } else {
            UnpairText(device.name)
            Spacer(Modifier.height(12.dp))
            UnpairButton(state, device) { confirmUnpair = true }
        }
    }

    if (confirmUnpair) {
        val online = device.state == ConnectionState.ONLINE
        AlertDialog(
            onDismissRequest = { confirmUnpair = false },
            containerColor = Axi.colors.surface,
            shape = Axi.lg,
            title = { Text("Unpair ${device.name}?", style = Axi.type.heading, color = Axi.colors.ink) },
            text = {
                Text(
                    "${device.name} will no longer connect to this device. " +
                        (if (online) "It is online, so it is told right away. " else "It is told the next time it is reachable. ") +
                        "To use it with AxiHub again, pair it again.",
                    style = Axi.type.body, color = Axi.colors.inkMuted,
                )
            },
            confirmButton = {
                AxiButton("Unpair", kind = ButtonKind.DANGER, onClick = {
                    confirmUnpair = false
                    controller.unpair(device.id, device.name)
                })
            },
            dismissButton = { AxiButton("Keep paired", onClick = { confirmUnpair = false }) },
        )
    }
}

@Composable
private fun UnpairText(name: String, modifier: Modifier = Modifier) {
    Column(modifier) {
        Text("Unpair $name", style = Axi.type.bodyMedium, color = Axi.colors.ink)
        Text("The two devices stop trusting each other. To use it again, pair it again.", style = Axi.type.bodySmall, color = Axi.colors.inkMuted)
    }
}

@Composable
private fun UnpairButton(state: HubState, device: PairedDevice, onClick: () -> Unit) {
    AxiButton(
        "Unpair…", onClick = onClick, kind = ButtonKind.DANGER_QUIET, icon = AxiIcons.Unlink,
        busy = state.isBusy(Busy.unpair(device.id)), enabled = state.running,
    )
}

/** Icon, name and kind line, with actions at the top right (under the name when narrow). */
@Composable
fun DeviceHead(
    icon: @Composable () -> Unit,
    name: String,
    kind: String,
    actions: (@Composable () -> Unit)? = null,
) {
    val wide = LocalWidePage.current
    androidx.compose.foundation.layout.BoxWithConstraints(Modifier.fillMaxWidth().padding(top = 8.dp)) {
        // Actions sit beside the name only when there is room for both; otherwise under it.
        val beside = wide && maxWidth >= 840.dp
        Column(Modifier.fillMaxWidth()) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                icon()
                Spacer(Modifier.width(16.dp))
                Column(Modifier.weight(1f)) {
                    Text(name, style = if (wide) Axi.type.display else Axi.type.headline, color = Axi.colors.ink)
                    Text(kind, style = Axi.type.bodySmall, color = Axi.colors.inkMuted)
                }
                if (beside && actions != null) Box(Modifier.padding(start = 16.dp)) { actions() }
            }
            if (!beside && actions != null) {
                Box(Modifier.padding(top = 16.dp)) { actions() }
            }
        }
    }
}

/** The lamp-led state line under a page's head. */
@Composable
fun StateLine(lamp: ConnectionState, state: String, detail: String) {
    Row(Modifier.padding(top = 20.dp), verticalAlignment = Alignment.CenterVertically) {
        Lamp(lamp, size = 14.dp)
        Spacer(Modifier.width(8.dp))
        Text(state, style = Axi.type.title, color = Axi.colors.ink)
        Spacer(Modifier.width(10.dp))
        Text(detail, style = Axi.type.body.tabular(), color = Axi.colors.inkMuted, modifier = Modifier.weight(1f, fill = false))
    }
}

@Composable
fun StatusFacts(status: DeviceStatus, now: Long, stale: Boolean) {
    val battery = Format.battery(status)
    Fact("Battery", detail = battery?.label) {
        if (battery == null) {
            FactText("No battery", muted = true)
        } else {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text("${battery.percent}%", style = Axi.type.bodyMedium.tabular(), color = Axi.colors.ink, modifier = Modifier.widthIn(min = 44.dp))
                Spacer(Modifier.width(8.dp))
                BatteryMeter(battery)
            }
        }
    }
    Fact("Network") {
        val n = Format.network(status.network)
        FactText(n ?: "Unknown", muted = n == null)
    }
    Fact("Reported", detail = if (stale) "Last known values; the device is not connected." else null) {
        FactText(Format.relative(status.updatedAt.toLong(), now))
    }
}

@Composable
private fun BatteryMeter(b: Format.BatteryView) {
    val c = Axi.colors
    val fill = when (b.level) {
        Format.BatteryLevel.CRITICAL -> c.danger
        Format.BatteryLevel.LOW -> c.warn
        else -> c.inkMuted
    }
    Box(
        Modifier.width(120.dp).height(8.dp).background(c.groundSunk, Axi.sm)
            .drawBehind {
                drawRoundRect(fill, size = size.copy(width = size.width * b.percent / 100f), cornerRadius = androidx.compose.ui.geometry.CornerRadius(size.height / 2))
            },
    )
}

/** Feature areas planned for this device, as plain lines with a phase tag and no controls. */
@Composable
fun UpcomingAreas(target: FeatureArea.Target, supported: Set<String> = setOf("status")) {
    val areas = FeatureArea.upcoming(target, supported)
    if (areas.isEmpty()) return
    Section("Not built yet", description = "Planned for this device in later versions of AxiHub. Each one gets its own place on this page when it arrives.") {
        for (area in areas) {
            Row(Modifier.fillMaxWidth().padding(vertical = 12.dp), verticalAlignment = Alignment.CenterVertically) {
                Icon(areaIcon(area), contentDescription = null, tint = Axi.colors.inkFaint, modifier = Modifier.size(20.dp))
                Spacer(Modifier.width(14.dp))
                Column(Modifier.weight(1f)) {
                    Text(area.title, style = Axi.type.bodyMedium, color = Axi.colors.inkMuted)
                    Text(area.summary(target), style = Axi.type.bodySmall, color = Axi.colors.inkFaint)
                }
                Spacer(Modifier.width(12.dp))
                PhaseTag(area.phase)
            }
            DashedRule()
        }
    }
}

private fun areaIcon(area: FeatureArea) = when (area) {
    FeatureArea.STATUS -> AxiIcons.Activity
    FeatureArea.CLIPBOARD -> AxiIcons.Clipboard
    FeatureArea.NOTIFICATIONS -> AxiIcons.Bell
    FeatureArea.FILES -> AxiIcons.Folder
    FeatureArea.SCREEN -> AxiIcons.Screen
    FeatureArea.MEDIA -> AxiIcons.Music
    FeatureArea.MESSAGES -> AxiIcons.Message
}

@Composable
private fun PhaseTag(phase: Int) {
    val c = Axi.colors
    Text(
        "Phase $phase",
        style = Axi.type.label.tabular(),
        color = c.inkMuted,
        modifier = Modifier
            .drawBehind {
                drawRoundRect(c.lineStrong, cornerRadius = androidx.compose.ui.geometry.CornerRadius(size.height / 2), style = androidx.compose.ui.graphics.drawscope.Stroke(1.dp.toPx()))
            }
            .padding(horizontal = 10.dp, vertical = 3.dp),
    )
}

@Composable
private fun DashedRule() {
    val color = Axi.colors.lineStrong
    Box(
        Modifier.fillMaxWidth().height(1.dp).drawBehind {
            drawLine(color, Offset(0f, 0f), Offset(size.width, 0f), 1.dp.toPx(), pathEffect = PathEffect.dashPathEffect(floatArrayOf(4.dp.toPx(), 4.dp.toPx())))
        },
    )
}
