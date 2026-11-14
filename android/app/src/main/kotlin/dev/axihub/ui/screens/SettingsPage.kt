package dev.axihub.ui.screens

import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.unit.dp
import dev.axihub.AxiHubApp
import dev.axihub.BuildConfig
import dev.axihub.hub.Busy
import dev.axihub.hub.HubPhase
import dev.axihub.hub.HubController
import dev.axihub.hub.HubService
import dev.axihub.hub.HubState
import dev.axihub.hub.LocalPrefs
import dev.axihub.sync.Patches
import dev.axihub.sync.SyncController
import dev.axihub.sync.SyncState
import dev.axihub.ui.PageColumn
import dev.axihub.ui.components.AxiButton
import dev.axihub.ui.components.ButtonKind
import dev.axihub.ui.components.Fact
import dev.axihub.ui.components.FactText
import dev.axihub.ui.components.Note
import dev.axihub.ui.components.PageTitle
import dev.axihub.ui.components.Section
import dev.axihub.ui.components.Hairline
import dev.axihub.ui.components.Segmented
import dev.axihub.ui.components.SwitchRow
import dev.axihub.sync.SyncBusy
import androidx.compose.foundation.layout.Column
import dev.axihub.ui.nav.Destination
import dev.axihub.ui.theme.Axi
import dev.axihub.ui.theme.AxiIcons

@Composable
fun SettingsPage(state: HubState, controller: HubController, ss: SyncState, sync: SyncController, prefs: LocalPrefs, open: (Destination) -> Unit) {
    val context = LocalContext.current
    val settings = state.settings
    var name by rememberSaveable { mutableStateOf(settings?.deviceName ?: "") }
    LaunchedEffect(settings?.deviceName) { settings?.deviceName?.let { name = it } }
    var hubEnabled by remember { mutableStateOf(prefs.hubEnabled) }
    var startAtBoot by remember { mutableStateOf(prefs.startAtBoot) }
    val nameValid = name.trim().isNotEmpty() && name.trim().toByteArray().size <= 200 && name.none { it.isISOControl() }
    val nameChanged = settings != null && name.trim() != settings.deviceName

    PageColumn {
        PageTitle("Settings", Modifier.padding(top = 8.dp))
        Text("For this device. Each device keeps its own.", style = Axi.type.bodySmall, color = Axi.colors.inkMuted, modifier = Modifier.padding(top = 4.dp))

        Section("This device") {
            Spacer(Modifier.height(16.dp))
            Text("Device name", style = Axi.type.bodyMedium, color = Axi.colors.ink)
            Text("Your other devices show this name on its tab.", style = Axi.type.bodySmall, color = Axi.colors.inkMuted)
            Spacer(Modifier.height(10.dp))
            OutlinedTextField(
                value = name,
                onValueChange = { name = it },
                singleLine = true,
                enabled = settings != null,
                isError = name.isNotEmpty() && !nameValid,
                textStyle = Axi.type.body.copy(color = Axi.colors.ink),
                keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Words, imeAction = ImeAction.Done),
                keyboardActions = KeyboardActions(onDone = { if (nameValid && nameChanged) controller.rename(name) }),
                shape = Axi.md,
                colors = OutlinedTextFieldDefaults.colors(
                    focusedBorderColor = Axi.colors.brass, unfocusedBorderColor = Axi.colors.lineStrong,
                    focusedContainerColor = Axi.colors.surface, unfocusedContainerColor = Axi.colors.surface,
                    cursorColor = Axi.colors.ink,
                ),
                modifier = Modifier.fillMaxWidth().widthIn(max = 480.dp),
            )
            Spacer(Modifier.height(12.dp))
            AxiButton(
                "Save", kind = ButtonKind.PRIMARY, enabled = nameValid && nameChanged && state.running,
                busy = state.isBusy(Busy.SETTINGS), onClick = { controller.rename(name) },
            )
            if (settings == null) Note("Start the hub to change the name.")
            Spacer(Modifier.height(16.dp))
        }

        Section("Hub") {
            SwitchRow(
                "Run the hub",
                "Keeps this device reachable by your paired devices, with a notification while it runs. Off: nothing connects until you turn it on.",
                checked = hubEnabled,
            ) { on ->
                hubEnabled = on
                prefs.hubEnabled = on
                if (on) HubService.start(context) else HubService.stop(context)
            }
            SwitchRow(
                "Start at boot",
                "Start the hub when this device starts, so your other devices can reach it without opening the app.",
                checked = startAtBoot,
            ) { on ->
                startAtBoot = on
                controller.setStartAtBoot(on)
            }
        }

        SyncSettings(state, ss, sync, prefs)

        Section("Network") {
            SwitchRow(
                "Local network only",
                "Connect only to devices on the same network. Relays and internet lookups are switched off, so devices away from home cannot connect. Connections restart when this changes.",
                checked = settings?.localNetworkOnly ?: false,
                enabled = settings != null && !state.isBusy(Busy.SETTINGS),
            ) { controller.setLocalNetworkOnly(it) }
        }

        Section(
            "If devices cannot find this one",
            description = "AxiHub checks by itself that it is still announcing this device on the network and starts over when it is not. If another device still does not list this one, try these in order.",
        ) {
            Spacer(Modifier.height(16.dp))
            Text("Restart discovery", style = Axi.type.bodyMedium, color = Axi.colors.ink)
            Text(
                "Starts over how AxiHub finds devices and announces this one on the network. Connections stay up.",
                style = Axi.type.bodySmall, color = Axi.colors.inkMuted,
            )
            Spacer(Modifier.height(10.dp))
            AxiButton(
                "Restart discovery", enabled = state.running,
                busy = state.isBusy(Busy.DISCOVERY), onClick = { controller.restartDiscovery() },
            )
            Spacer(Modifier.height(20.dp))
            Text("Restart the hub", style = Axi.type.bodyMedium, color = Axi.colors.ink)
            Text(
                "Stops the hub and starts it again, as if you closed AxiHub and opened it. Your devices disconnect for a few seconds.",
                style = Axi.type.bodySmall, color = Axi.colors.inkMuted,
            )
            Spacer(Modifier.height(10.dp))
            AxiButton(
                "Restart the hub", enabled = hubEnabled && state.phase != HubPhase.Stopping && state.phase != HubPhase.Starting,
                busy = state.phase == HubPhase.Stopping || state.phase == HubPhase.Starting,
                onClick = { (context.applicationContext as AxiHubApp).restartHub() },
            )
            if (!hubEnabled) Note("Turn on Run the hub first.")
            Spacer(Modifier.height(16.dp))
        }

        Section("Running in the background", description = "Android and the phone's own system can stop AxiHub when it is not on screen. Setup checks what can be checked and links to the rest.") {
            Spacer(Modifier.height(16.dp))
            val restrictions = rememberRestrictions(state, prefs)
            Text(
                if (restrictions.restricted) "AxiHub looks restricted: ${restrictions.issues.first().title.lowercase()}."
                else if (restrictions.issues.isNotEmpty()) "Nothing blocking found. ${restrictions.issues.first().title}."
                else "Nothing found that would stop the hub.",
                style = Axi.type.body,
                color = if (restrictions.restricted) Axi.colors.danger else Axi.colors.ink,
            )
            Spacer(Modifier.height(12.dp))
            AxiButton("Open setup", onClick = { open(Destination.Setup) }, icon = AxiIcons.Shield)
            Spacer(Modifier.height(16.dp))
        }

        if (BuildConfig.DEBUG) {
            Section("Developer", description = "Debug builds only.") {
                SwitchRow(
                    "Demo data for everyday sync",
                    "Runs clipboard, notifications, files and ring against a simulated hub filled with sample data, so the screens can be seen before the hub supports them. Nothing is sent. Marked in lilac on every page.",
                    checked = ss.demo,
                ) { on -> sync.setDemo(on, state.self?.id ?: "self") }
            }
        }

        Section("About") {
            Fact("App version") { FactText(BuildConfig.VERSION_NAME) }
            Fact("Fonts and code", detail = "Hanken Grotesk and JetBrains Mono (SIL Open Font License), ZXing (Apache 2.0), icons after Lucide (ISC).") {
                FactText("Bundled, no Google services")
            }
        }
    }
}

/** The phase 2 settings of this device (contract: clipboard, notification and file settings). */
@Composable
private fun SyncSettings(state: HubState, ss: SyncState, sync: SyncController, prefs: LocalPrefs) {
    val ready = (ss.available || ss.demo) && state.running
    val unavailable = if (!state.running) "Start the hub to change these." else if (!ss.available && !ss.demo) "Not available: this version of the hub does not include everyday sync." else null
    val clip = ss.clipboardSettings
    Section("Clipboard") {
        SwitchRow(
            "Send copies automatically",
            "Copies on this device go to your devices as you make them (with the helper running; otherwise when you use the tile or share). Sensitive copies, such as passwords, are never sent.",
            checked = clip?.autoSend ?: true,
            enabled = ready && clip != null && !ss.isBusy(SyncBusy.CLIPBOARD_SETTINGS),
        ) { sync.updateClipboardSettings(Patches.clipboard(autoSend = it)) }
        SwitchRow(
            "Put received content on the clipboard",
            "What you copy on another device is ready to paste here.",
            checked = clip?.autoApply ?: true,
            enabled = ready && clip != null && !ss.isBusy(SyncBusy.CLIPBOARD_SETTINGS),
        ) { sync.updateClipboardSettings(Patches.clipboard(autoApply = it)) }
        unavailable?.let { Note(it) }
    }
    val notif = ss.notificationSettings
    Section("Notifications") {
        SwitchRow(
            "Show other devices' notifications here",
            "As Android notifications, grouped by device, with reply and dismiss. Off: they are still kept in each device's history.",
            checked = notif?.showFromOthers ?: true,
            enabled = ready && notif != null && !ss.isBusy(SyncBusy.NOTIFICATION_SETTINGS),
        ) { sync.updateNotificationSettings(Patches.notifications(showFromOthers = it)) }
        Column(Modifier.fillMaxWidth().padding(vertical = 14.dp)) {
            Text("Keep history for", style = Axi.type.bodyMedium, color = Axi.colors.ink)
            Text("How long this device keeps other devices' notifications. Older ones are deleted.", style = Axi.type.bodySmall, color = Axi.colors.inkMuted)
            Spacer(Modifier.height(10.dp))
            val days = notif?.historyDays?.toInt() ?: 30
            Segmented(
                options = listOf(7, 30, 90, 365), selected = if (days in listOf(7, 30, 90, 365)) days else 30,
                label = { if (it == 365) "1 year" else "$it days" },
                onSelect = { sync.updateNotificationSettings(Patches.notifications(historyDays = it.toUInt())) },
                enabled = ready && notif != null && !ss.isBusy(SyncBusy.NOTIFICATION_SETTINGS),
            )
        }
        Hairline()
        unavailable?.let { Note(it) }
    }
    val files = ss.fileSettings
    Section("Files and links") {
        Fact("Received files", detail = "Other apps can open them there. A name that exists gets a number added; nothing is overwritten.") {
            FactText("Downloads/AxiHub")
        }
        SwitchRow(
            "Accept files without asking",
            "From your paired devices only. Off: each transfer waits for you to accept it.",
            checked = files?.autoAccept ?: true,
            enabled = ready && files != null && !ss.isBusy(SyncBusy.FILE_SETTINGS),
        ) { sync.updateFileSettings(Patches.files(autoAccept = it)) }
        SwitchRow(
            "Open links right away",
            "A link from another device opens in the browser while AxiHub is on screen. Otherwise, or with this off, it waits in a notification.",
            checked = files?.openLinks ?: false,
            enabled = ready && files != null && !ss.isBusy(SyncBusy.FILE_SETTINGS),
        ) { sync.updateFileSettings(Patches.files(openLinks = it)) }
        unavailable?.let { Note(it) }
    }
}
