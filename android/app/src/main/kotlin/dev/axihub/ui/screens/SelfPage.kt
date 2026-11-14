package dev.axihub.ui.screens

import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import dev.axihub.AxiHubApp
import dev.axihub.BuildConfig
import dev.axihub.core.ConnectionState
import dev.axihub.core.DeviceType
import dev.axihub.core.Platform
import dev.axihub.hub.HubController
import dev.axihub.hub.HubPhase
import dev.axihub.hub.HubService
import dev.axihub.hub.HubState
import dev.axihub.sync.Caps
import dev.axihub.sync.Features
import dev.axihub.sync.SyncState
import dev.axihub.ui.PageColumn
import dev.axihub.ui.components.AxiButton
import dev.axihub.ui.components.Banner
import dev.axihub.ui.components.BannerTone
import dev.axihub.ui.components.ButtonKind
import dev.axihub.ui.components.DeviceIcon
import dev.axihub.ui.components.Fact
import dev.axihub.ui.components.FactText
import dev.axihub.ui.components.Note
import dev.axihub.ui.components.Section
import dev.axihub.ui.components.Well
import dev.axihub.ui.format.FeatureArea
import dev.axihub.ui.format.Format
import dev.axihub.ui.nav.Destination
import dev.axihub.ui.rememberNow
import dev.axihub.ui.theme.AxiIcons

/**
 * This device's own page: whether the hub runs, how its notifications and clipboard reach the
 * other devices, its identity and its own status.
 */
@Composable
fun SelfPage(state: HubState, controller: HubController, ss: SyncState, restricted: Boolean, open: (Destination) -> Unit) {
    val now = rememberNow()
    val context = LocalContext.current
    val self = state.self
    val type = self?.deviceType ?: HubService.deviceType(context)

    PageColumn {
        DeviceHead(
            icon = { DeviceIcon(type, size = 40.dp) },
            name = self?.name ?: HubService.defaultDeviceName(context),
            kind = "This device · " + Format.kindLine(type, Platform.ANDROID),
            actions = { AxiButton("Add a device", onClick = { open(Destination.AddDevice) }, icon = AxiIcons.Plus, kind = ButtonKind.PRIMARY, enabled = state.running) },
        )
        val (lamp, title, detail) = when (val p = state.phase) {
            HubPhase.Running -> Triple(ConnectionState.ONLINE, "Hub running", "Your paired devices can reach this ${typeWord(type)}")
            HubPhase.Starting -> Triple(ConnectionState.CONNECTING, "Starting", "Opening the connection to your devices")
            HubPhase.Stopping -> Triple(ConnectionState.OFFLINE, "Stopping", "Closing connections")
            HubPhase.Off -> Triple(ConnectionState.OFFLINE, "Hub off", "Your devices cannot reach this ${typeWord(type)}")
            is HubPhase.Failed -> Triple(ConnectionState.OFFLINE, "Hub stopped", p.message)
        }
        StateLine(lamp, title, detail)

        val app = context.applicationContext as AxiHubApp
        when (val p = state.phase) {
            HubPhase.Off -> HubBanner("The hub is off", "Turn it on to connect to your devices.", "Turn on") {
                app.prefs.hubEnabled = true
                HubService.start(context)
            }
            is HubPhase.Failed -> HubBanner("The hub could not start", p.message, "Try again") {
                HubService.stop(context)
                HubService.start(context)
            }
            else -> Unit
        }
        if (restricted) {
            Spacer(Modifier.height(16.dp))
            Banner(
                "AxiHub looks restricted",
                "The system may stop it in the background, and your devices lose it. The setup shows what to change.",
                tone = BannerTone.WARNING,
            ) { AxiButton("Open setup", onClick = { open(Destination.Setup) }) }
        }

        val supports = { id: String -> Features.selfSupports(ss, self?.capabilities, id) }
        ThisDeviceNotifications(ss, typeWord(type), available = supports(Caps.NOTIFICATIONS), open = open)
        ThisDeviceClipboard(ss, typeWord(type), now)

        Section("This device") {
            Fact("Name") { FactText(self?.name ?: "Known once the hub runs", muted = self == null) }
            Fact("Device ID", detail = "Other devices know this ${typeWord(type)} by this key. It never changes.") {
                if (self != null) {
                    Well(Format.deviceId(self.id, full = true), copyLabel = "device ID", modifier = Modifier.padding(top = 4.dp))
                } else {
                    FactText("Known once the hub runs", muted = true)
                }
            }
            Fact("App version") { FactText(self?.appVersion?.ifEmpty { null } ?: BuildConfig.VERSION_NAME) }
        }

        Section("Status", description = "What this ${typeWord(type)} shares with paired devices that have status switched on.") {
            val st = self?.status
            if (st == null) Note("Read once the hub runs.") else StatusFacts(st, now, stale = false)
        }

        Section("Offers") {
            val caps = self?.capabilities.orEmpty()
            if (caps.isEmpty()) {
                Note("Known once the hub runs.")
            } else {
                for (cap in caps) {
                    val (capTitle, desc) = FeatureArea.describeCapability(cap.id)
                    Fact(capTitle) { FactText(desc) }
                }
            }
        }
        UpcomingAreas(FeatureArea.Target(type, Platform.ANDROID), setOf("status") + Caps.PHASE2.filter(supports))
    }
}

@Composable
private fun HubBanner(title: String, text: String, action: String, onAction: () -> Unit) {
    Spacer(Modifier.height(16.dp))
    Banner(title, text, tone = BannerTone.DANGER) {
        AxiButton(action, onClick = onAction, kind = ButtonKind.PRIMARY, icon = AxiIcons.Power)
    }
}

private fun typeWord(type: DeviceType) = Format.deviceType(type).lowercase()
