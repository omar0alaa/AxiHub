package dev.axihub.ui.screens

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import dev.axihub.core.ConnectionState
import dev.axihub.core.PairedDevice
import dev.axihub.core.PathKind
import dev.axihub.hub.Busy
import dev.axihub.hub.HubState
import dev.axihub.hub.PingView
import dev.axihub.sync.Availability
import dev.axihub.sync.Caps
import dev.axihub.sync.Features
import dev.axihub.sync.SyncBusy
import dev.axihub.sync.SyncState
import dev.axihub.ui.LocalEnv
import dev.axihub.ui.copied
import dev.axihub.ui.rememberNow
import dev.axihub.ui.components.ButtonKind
import dev.axihub.ui.components.ButtonSize
import dev.axihub.ui.components.ListRow
import dev.axihub.ui.components.PaperList
import dev.axihub.ui.components.Section
import dev.axihub.ui.components.SwitchRow
import dev.axihub.ui.components.TtButton
import dev.axihub.ui.components.TtDialog
import dev.axihub.ui.device.DeviceObject
import dev.axihub.ui.device.Models
import dev.axihub.ui.format.FeatureArea
import dev.axihub.ui.format.Format
import dev.axihub.ui.format.Words
import dev.axihub.ui.theme.Tt
import dev.axihub.ui.theme.TtIcons
import kotlinx.coroutines.delay

/**
 * A device's details, behind its page's "more" button: how it is connected (with Ping), what it
 * shares with this device (the capability switches), how it is drawn, and its pairing (with
 * Unpair). Nothing here imitates the device; it is the record AxiHub keeps of it.
 */
@Composable
fun DetailsScreen(d: PairedDevice, hub: HubState, ss: SyncState) {
    val env = LocalEnv.current
    val context = LocalContext.current
    val now = rememberNow(5_000)
    val ping = hub.pings[d.id]
    var confirmUnpair by remember { mutableStateOf(false) }
    val online = d.state == ConnectionState.ONLINE && hub.running
    LaunchedEffect(ping) {
        if (ping is PingView.Answered || ping is PingView.Failed) {
            delay(10_000)
            env.controller.clearPing(d.id)
        }
    }

    ScrollPage(title = d.name, onBack = env.back, readingWidth = 760.dp) {
        Section("Connection", trailing = {
            TtButton(
                "Ping", { env.real { env.controller.ping(d.id) } }, size = ButtonSize.SMALL, icon = TtIcons.Refresh,
                enabled = online || env.demo, busy = ping == PingView.Running,
            )
        }) {
            PaperList(
                rows = listOfNotNull(
                    @Composable { ListRow(Words.stateLine(d, now), "State", icon = if (d.state == ConnectionState.ONLINE) TtIcons.Wifi else TtIcons.Moon) },
                    @Composable {
                        ListRow(
                            when (d.path) {
                                PathKind.DIRECT -> "Directly, device to device"
                                PathKind.RELAY -> "Through an encrypted relay"
                                null -> "Not connected"
                            },
                            d.path?.let { Format.pathDetail(it) } ?: "Path", icon = TtIcons.Nearby, wrap = true,
                        )
                    },
                    @Composable { ListRow(d.rttMs?.takeIf { d.state == ConnectionState.ONLINE }?.let { Format.rtt(it) } ?: "Not measured", "Latency", icon = TtIcons.Clock) },
                    @Composable {
                        ListRow(
                            if (d.state == ConnectionState.ONLINE) "Now" else d.lastSeen?.let { Words.lastSeen(it.toLong(), now).replaceFirstChar { c -> c.uppercase() } } ?: "Never connected",
                            "Last seen", icon = TtIcons.Clock,
                        )
                    },
                    ping?.let { p ->
                        @Composable {
                            ListRow(
                                when (p) {
                                    is PingView.Answered -> "Answered in ${Format.rtt(p.result.rttMs)}, ${if (p.result.path == PathKind.DIRECT) "directly" else "through the relay"}"
                                    is PingView.Failed -> p.message
                                    PingView.Running -> "Pinging ${d.name}…"
                                },
                                "Ping", icon = TtIcons.Refresh, subColor = if (p is PingView.Failed) Tt.colors.danger else Tt.colors.ink2, wrap = true,
                            )
                        }
                    },
                ),
            )
        }

        Section("What it shares with this ${env.selfKind}") {
            if (d.capabilities.isEmpty()) {
                PaperList(rows = listOf { ListRow("Not known yet", "${d.name} says what it can do when it first connects.", wrap = true) })
            } else {
                val rows: MutableList<@Composable () -> Unit> = d.capabilities.map { cap ->
                    val (title, generic) = FeatureArea.describeCapability(cap.id)
                    // A computer shows notifications but has none of its own to send.
                    val description = if (cap.id == dev.axihub.sync.Caps.NOTIFICATIONS && dev.axihub.core.CapabilityRole.SOURCE !in cap.roles) {
                        "This ${env.selfKind}'s notifications, shown there with reply."
                    } else generic
                    val row: @Composable () -> Unit = {
                        SwitchRow(
                            title, description, checked = cap.id !in d.disabledCapabilities,
                            onChange = { on -> env.real { env.controller.setCapabilityEnabled(d.id, cap.id, on) } },
                            enabled = (hub.running || env.demo) && !hub.isBusy(Busy.capability(d.id, cap.id)),
                        )
                    }
                    row
                }.toMutableList()
                val source = Features.availability(ss, hub.self?.capabilities, d, Caps.NOTIFICATIONS).let { it == Availability.Ready || it == Availability.Off }
                if (source) rows += {
                    SwitchRow(
                        "Keep its notifications quiet here",
                        "Still received and kept in the history, but not shown as notifications on this ${env.selfKind}.",
                        checked = ss.notificationSettings?.silentDevices?.contains(d.id) == true,
                        onChange = { env.sync.setDeviceSilent(d.id, it) },
                        enabled = ss.notificationSettings != null && !ss.isBusy(SyncBusy.NOTIFICATION_SETTINGS),
                    )
                }
                PaperList(rows = rows)
            }
        }

        Section("How it is drawn") {
            DrawingPicker(d)
            MetaNote("AxiHub draws each device as the object it is. Other devices do not report their model, so pick the drawing that matches; a generic one is used until you do.")
        }

        Section("Pairing") {
            PaperList(
                rows = listOf(
                    { ListRow(Format.date(d.pairedAt.toLong(), now), "Paired", icon = TtIcons.Check) },
                    {
                        ListRow(
                            Format.deviceId(d.id), "Its key: your devices check it when they connect", icon = TtIcons.Hub,
                        ) { TtButton("Copy", { env.copied(context, "Device key", d.id, "Key") }, size = ButtonSize.SMALL, onPaper = true) }
                    },
                ),
            )
            Row(Modifier.fillMaxWidth().padding(top = 16.dp), horizontalArrangement = Arrangement.End) {
                TtButton(
                    "Unpair ${d.name}", { confirmUnpair = true }, kind = ButtonKind.DANGER, icon = TtIcons.Unlink,
                    busy = hub.isBusy(Busy.unpair(d.id)), enabled = hub.running || env.demo,
                )
            }
        }
    }

    if (confirmUnpair) {
        TtDialog(onDismiss = { confirmUnpair = false }, title = "Unpair ${d.name}?") {
            Text("Unpair ${d.name}?", style = Tt.type.head, color = Tt.colors.ink)
            Text(
                "${d.name} will no longer connect to this ${env.selfKind}. " +
                    (if (d.state == ConnectionState.ONLINE) "It is awake, so it is told right away. " else "It is told the next time it is reachable. ") +
                    "To use it with AxiHub again, add it again.",
                style = Tt.type.body, color = Tt.colors.ink2, modifier = Modifier.padding(top = 10.dp),
            )
            Row(Modifier.fillMaxWidth().padding(top = 24.dp), horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.End)) {
                TtButton("Keep it", { confirmUnpair = false }, kind = ButtonKind.QUIET)
                TtButton("Unpair", {
                    confirmUnpair = false
                    env.real { env.controller.unpair(d.id, d.name) }
                }, kind = ButtonKind.DANGER)
            }
        }
    }
}

/** The drawings that fit the device's kind, each drawn small; the chosen one ringed in the accent. */
@Composable
private fun DrawingPicker(d: PairedDevice) {
    val env = LocalEnv.current
    val c = Tt.colors
    val current = env.model(d)
    var chosen by remember(d.id) { mutableStateOf(current.id) }
    Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
        for (spec in Models.choices(Models.kindOf(d.deviceType))) {
            val on = spec.id == chosen
            Column(
                Modifier
                    .width(150.dp)
                    .clip(Tt.r18)
                    .background(c.paper)
                    .border(2.dp, if (on) c.accent else Color.Transparent, Tt.r18)
                    .selectable(on, role = Role.RadioButton) {
                        chosen = spec.id
                        env.prefs.drawings = env.prefs.drawings + (d.id to spec.id)
                    }
                    .padding(12.dp)
                    .semantics(mergeDescendants = true) { contentDescription = if (spec.generic) "A generic ${Words.kindWord(d.deviceType)}" else spec.name },
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                Box(Modifier.size(126.dp, 84.dp), contentAlignment = Alignment.BottomCenter) {
                    DeviceObject(spec, Modifier.size(126.dp, 84.dp).clearAndSetSemantics { }, shadow = false)
                }
                Text(
                    if (spec.generic) "Generic ${Words.kindWord(d.deviceType)}" else spec.name,
                    style = Tt.type.metaStrong, color = c.ink, textAlign = TextAlign.Center, modifier = Modifier.padding(top = 8.dp),
                )
            }
        }
    }
}
