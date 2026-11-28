package dev.axihub.ui.screens

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Icon
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import dev.axihub.AxiHubApp
import dev.axihub.BuildConfig
import dev.axihub.hub.Busy
import dev.axihub.hub.HubPhase
import dev.axihub.hub.HubService
import dev.axihub.hub.HubState
import dev.axihub.setup.AutoStartState
import dev.axihub.setup.Brand
import dev.axihub.setup.Restrictions
import dev.axihub.sync.Patches
import dev.axihub.sync.SyncBusy
import dev.axihub.sync.SyncState
import dev.axihub.sync.WorkerStatus
import dev.axihub.ui.DebugInbox
import dev.axihub.ui.Demo
import dev.axihub.ui.LocalEnv
import dev.axihub.ui.components.ButtonKind
import dev.axihub.ui.components.ButtonSize
import dev.axihub.ui.components.ListRow
import dev.axihub.ui.components.PaperList
import dev.axihub.ui.components.Section
import dev.axihub.ui.components.Segmented
import dev.axihub.ui.components.SwitchRow
import dev.axihub.ui.components.TtButton
import dev.axihub.ui.nav.Destination
import dev.axihub.ui.theme.Tt
import dev.axihub.ui.theme.TtIcons

/**
 * Settings (spec/android.md 4.8), in this order: this device, clipboard, notifications, files,
 * appearance, staying connected, then connection, more, and about. On the tablet a 760 dp
 * reading column.
 */
@Composable
fun SettingsScreen(hub: HubState, ss: SyncState) {
    val env = LocalEnv.current
    val context = LocalContext.current
    val app = context.applicationContext as AxiHubApp
    val ready = (ss.available && hub.running) || ss.demo
    val staying = rememberStayingConnected(hub, env.prefs)
    var hubEnabled by remember { mutableStateOf(env.prefs.hubEnabled) }
    var startAtBoot by remember { mutableStateOf(env.prefs.startAtBoot) }
    var forward by remember { mutableStateOf(env.prefs.forwardNotifications) }
    var theme by remember { mutableStateOf(env.prefs.theme) }

    val start = LocalRenderHints.current["settings.scroll"]?.toIntOrNull() ?: 0
    ScrollPage(title = "Settings", onBack = env.back, readingWidth = 760.dp, scroll = androidx.compose.foundation.rememberScrollState(start)) {
        Section(env.selfWord) { NameField(hub, env.controller, "Name on your other devices") }

        val clip = ss.clipboardSettings
        Section("Clipboard") {
            PaperList(
                rows = listOf(
                    {
                        SwitchRow(
                            "Send what I copy", "To your devices that are awake. Copies marked sensitive, like passwords from your password manager, are never sent.",
                            checked = clip?.autoSend ?: true, enabled = ready && clip != null && !ss.isBusy(SyncBusy.CLIPBOARD_SETTINGS),
                            onChange = { env.sync.updateClipboardSettings(Patches.clipboard(autoSend = it)) },
                        )
                    },
                    {
                        SwitchRow(
                            "Paste what they copy", "Their copies land on this ${env.selfKind}'s clipboard.",
                            checked = clip?.autoApply ?: true, enabled = ready && clip != null && !ss.isBusy(SyncBusy.CLIPBOARD_SETTINGS),
                            onChange = { env.sync.updateClipboardSettings(Patches.clipboard(autoApply = it)) },
                        )
                    },
                    {
                        ListRow(
                            "Clipboard helper · Optional",
                            when (val w = ss.worker) {
                                is WorkerStatus.Connected -> "On: what you copy here is sent by itself"
                                is WorkerStatus.Rejected -> w.reason
                                else -> if (env.selfKind == "tablet") "Off. Needs a USB cable to your computer after each restart" else "Off. Set it up through Wireless debugging"
                            },
                            onClick = { env.open(Destination.Setup("clipboard", flow = false)) }, wrap = true,
                        )
                    },
                ),
            )
        }

        val notif = ss.notificationSettings
        Section("Notifications") {
            val days = notif?.historyDays?.toInt() ?: 30
            val options = (listOf(7, 30, 90) + listOfNotNull(days.takeIf { it !in listOf(7, 30, 90) })).sorted()
            PaperList(
                rows = listOf(
                    {
                        SwitchRow(
                            "Send this ${env.selfKind}'s notifications",
                            if (ss.listener.granted) "To your other devices, with reply where the app allows it." else "Needs notification access. Tap to set it up.",
                            checked = forward && ss.listener.granted,
                            onChange = { on ->
                                if (!ss.listener.granted) env.open(Destination.Setup("notifications", flow = false))
                                else { forward = on; env.prefs.forwardNotifications = on }
                            },
                        )
                    },
                    { ListRow("App by app", "Sync, No history or Off for each app", onClick = { env.open(Destination.AppModes) }) },
                    {
                        SwitchRow(
                            "Show other devices' notifications here", "As Android notifications, grouped by device, with reply. Off: they are still kept in each device's history.",
                            checked = notif?.showFromOthers ?: true, enabled = ready && notif != null && !ss.isBusy(SyncBusy.NOTIFICATION_SETTINGS),
                            onChange = { env.sync.updateNotificationSettings(Patches.notifications(showFromOthers = it)) },
                        )
                    },
                    {
                        Column(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 12.dp)) {
                            dev.axihub.ui.components.RowText("Keep history for", "On this ${env.selfKind}. Older notifications are deleted here; your other devices keep theirs.", wrap = true)
                            Segmented(
                                options, days, label = { if (it == 365) "1 year" else "$it days" },
                                onSelect = { env.sync.updateNotificationSettings(Patches.notifications(historyDays = it.toUInt())) },
                                enabled = ready && notif != null && !ss.isBusy(SyncBusy.NOTIFICATION_SETTINGS),
                                modifier = Modifier.padding(top = 10.dp),
                            )
                        }
                    },
                ),
            )
        }

        // Phase 3: this device's texts, calls, screen and folders, and other phones' texts here.
        SourceSettings(hub, ss, dev.axihub.ui.LocalPhone.current)

        val files = ss.fileSettings
        Section("Files and links") {
            PaperList(
                rows = listOf(
                    { ListRow("Downloads/AxiHub", "Where received files go. Nothing is overwritten: a name that exists gets a number.", icon = TtIcons.Folder, wrap = true) },
                    {
                        SwitchRow(
                            "Ask before saving received files",
                            "Off (the default): files from your own devices save straight away. On: you choose Save or Decline each time.",
                            checked = files?.autoAccept == false, enabled = ready && files != null && !ss.isBusy(SyncBusy.FILE_SETTINGS),
                            onChange = { env.sync.updateFileSettings(Patches.files(autoAccept = !it)) },
                        )
                    },
                    {
                        SwitchRow(
                            "Open links right away", "A link from another device opens in the browser while AxiHub is on screen. Otherwise it waits in a notification.",
                            checked = files?.openLinks ?: false, enabled = ready && files != null && !ss.isBusy(SyncBusy.FILE_SETTINGS),
                            onChange = { env.sync.updateFileSettings(Patches.files(openLinks = it)) },
                        )
                    },
                    { ListRow("Transfers", "Everything sent and received, with every device", onClick = { env.open(Destination.Transfers) }) },
                ),
            )
        }

        Section("Appearance") {
            PaperList(
                rows = listOf {
                    Column(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 12.dp)) {
                        dev.axihub.ui.components.RowText("Theme", "System follows Android's dark theme setting.")
                        Segmented(
                            listOf("system", "light", "dark"), theme, label = { it.replaceFirstChar { c -> c.uppercase() } },
                            onSelect = { theme = it; env.prefs.theme = it; DebugInbox.themeChanged.value = it },
                            modifier = Modifier.padding(top = 10.dp), fill = true,
                        )
                    }
                },
            )
        }

        Section("Staying connected") {
            val checks = staying.checks
            val launch = Restrictions.autoLaunchStep(checks.brand)
            val rows = mutableListOf<@Composable () -> Unit>()
            rows += {
                StatusRow(
                    ok = checks.batteryOptimizationExempt,
                    title = if (checks.brand == Brand.COLOR_OS) "Battery: Don't optimise" else "Battery: not optimised",
                    sub = if (checks.batteryOptimizationExempt) "AxiHub can run in the background" else "Android may stop AxiHub in the background",
                ) { env.open(Destination.Setup("battery", flow = false)) }
            }
            if (launch != null) rows += {
                val proven = staying.autoStart.state == AutoStartState.CONFIRMED
                val blocked = staying.autoStart.state == AutoStartState.BLOCKED
                StatusRow(
                    ok = proven || (!blocked && launch.id in staying.stepsDone),
                    title = if (checks.brand == Brand.HUAWEI) "App launch: manage manually" else "Auto launch",
                    sub = when {
                        blocked -> "It did not start by itself last time"
                        proven -> "AxiHub started by itself after the last restart or update"
                        launch.id in staying.stepsDone -> "You switched it on; AxiHub can't read this setting"
                        else -> "AxiHub starts after a restart only with this on"
                    },
                    warn = !blocked && !proven && launch.id !in staying.stepsDone,
                ) { env.open(Destination.Setup("autolaunch", flow = false)) }
            }
            rows += {
                StatusRow(
                    ok = checks.notificationsAllowed && checks.pairingChannelEnabled,
                    title = "AxiHub's own notifications",
                    sub = if (checks.notificationsAllowed) "For pairing requests and files when AxiHub is not on screen" else "Off: pairing requests can't reach you",
                ) { env.open(Destination.Setup("alerts", flow = false)) }
            }
            if (checks.backgroundRestricted) rows += {
                StatusRow(ok = false, title = "Background use is restricted", sub = "Remove the restriction in the app's battery settings") {
                    env.open(Destination.Setup("battery", flow = false))
                }
            }
            rows += {
                SwitchRow(
                    "Keep AxiHub running", "With its notification while it runs. Off: your devices can't reach this ${env.selfKind} until you turn it on.",
                    checked = hubEnabled,
                    onChange = { on ->
                        hubEnabled = on
                        env.prefs.hubEnabled = on
                        if (on) HubService.start(context) else HubService.stop(context)
                    },
                )
            }
            rows += {
                SwitchRow(
                    "Start after a restart", "So your other devices find this ${env.selfKind} without opening AxiHub.",
                    checked = startAtBoot, onChange = { on -> startAtBoot = on; env.controller.setStartAtBoot(on) },
                )
            }
            PaperList(rows = rows)
        }

        Section("Connection") {
            PaperList(
                rows = listOf(
                    {
                        SwitchRow(
                            "Local network only", "Connect only on the same network. Relays and internet lookups are off, so devices away from home cannot connect.",
                            checked = hub.settings?.localNetworkOnly ?: false, enabled = hub.settings != null && !hub.isBusy(Busy.SETTINGS),
                            onChange = { on -> env.real { env.controller.setLocalNetworkOnly(on) } },
                        )
                    },
                    {
                        ListRow("If devices can't find this one", "Start over how AxiHub finds devices. Connections stay up.", wrap = true, chevron = false) {
                            TtButton("Restart", { env.real { env.controller.restartDiscovery() } }, size = ButtonSize.SMALL, onPaper = true, enabled = hub.running, busy = hub.isBusy(Busy.DISCOVERY))
                        }
                    },
                    {
                        ListRow("Restart AxiHub", "Stops it and starts it again. Your devices disconnect for a few seconds.", wrap = true, chevron = false) {
                            TtButton(
                                "Restart", { app.restartHub() }, size = ButtonSize.SMALL, onPaper = true,
                                enabled = hubEnabled && hub.phase != HubPhase.Stopping && hub.phase != HubPhase.Starting,
                                busy = hub.phase == HubPhase.Stopping || hub.phase == HubPhase.Starting,
                            )
                        }
                    },
                    { ListRow("Activity log", "What AxiHub did, for finding out why a device did not connect", onClick = { env.open(Destination.Log) }) },
                ),
            )
        }

        if (BuildConfig.DEBUG) {
            Section("Developer") {
                PaperList(
                    rows = listOf(
                        {
                            SwitchRow(
                                "Demo desk", "Debug builds only. Shows synthetic devices (Study PC, ${Demo.selfName(if (env.selfKind == "tablet") dev.axihub.core.DeviceType.TABLET else dev.axihub.core.DeviceType.PHONE)}, a Linux laptop) with simulated clipboard, notifications, files and ring, and the phone's texts, calls, music and folders. Nothing is sent.",
                                checked = ss.demo,
                                onChange = { on -> Demo.set(on, env.sync, env.phone, hub.self?.id, env.selfType, context.cacheDir) },
                            )
                        },
                        {
                            // The activity is in the debug source set only (src/debug), hence by name.
                            ListRow(
                                "Screen engine lab", "Debug builds only. Screen sharing without debugging on this device alone: capture, encoding, playback and touch, without the core.",
                                wrap = true,
                                onClick = { runCatching { context.startActivity(android.content.Intent().setClassName(context, "dev.axihub.screen.lab.ScreenLabActivity")) } },
                            )
                        },
                    ),
                )
            }
        }

        Section("About") {
            PaperList(
                rows = listOf(
                    { ListRow("AxiHub ${BuildConfig.VERSION_NAME}", "Open source · no account, no server", leading = { dev.axihub.ui.components.IconWell(TtIcons.Hub) }) },
                    { ListRow("Made with", "Bricolage Grotesque (SIL Open Font License), ZXing (Apache 2.0). No Google services.", wrap = true, icon = TtIcons.Info) },
                ),
            )
        }
    }
}

/** A "staying connected" row: a check or a warning, what it is, and the step that fixes it. */
@Composable
private fun StatusRow(ok: Boolean, title: String, sub: String, warn: Boolean = false, onClick: () -> Unit) {
    val c = Tt.colors
    ListRow(
        title, sub, onClick = onClick, wrap = true,
        leading = {
            dev.axihub.ui.components.IconWell(
                if (ok) TtIcons.Check else TtIcons.Alert,
                tint = if (ok) c.live else if (warn) c.warn else c.danger,
            )
        },
    )
}
