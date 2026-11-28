package dev.axihub.ui.screens

import android.os.Build
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.unit.dp
import dev.axihub.BuildConfig
import dev.axihub.core.TransferDirection
import dev.axihub.core.TransferState
import dev.axihub.hub.Busy
import dev.axihub.hub.HubController
import dev.axihub.hub.HubService
import dev.axihub.hub.HubState
import dev.axihub.sync.Patches
import dev.axihub.sync.SyncBusy
import dev.axihub.sync.SyncState
import dev.axihub.sync.Transfers
import dev.axihub.ui.LocalEnv
import dev.axihub.ui.LocalForm
import dev.axihub.ui.copied
import dev.axihub.ui.rememberNow
import dev.axihub.ui.components.ButtonKind
import dev.axihub.ui.components.ButtonSize
import dev.axihub.ui.components.ListRow
import dev.axihub.ui.components.PaperList
import dev.axihub.ui.components.Section
import dev.axihub.ui.components.SwitchRow
import dev.axihub.ui.components.TtButton
import dev.axihub.ui.components.TtIconButton
import dev.axihub.ui.components.TtTextField
import dev.axihub.ui.device.BandItem
import dev.axihub.ui.device.DeskBand
import dev.axihub.ui.device.FaceLogic
import dev.axihub.ui.device.FaceMode
import dev.axihub.ui.format.Format
import dev.axihub.ui.nav.Destination
import dev.axihub.ui.theme.Tt
import dev.axihub.ui.theme.TtIcons
import java.util.Calendar

/**
 * The page of the device in your hand (DESIGN.md decision 8): its face on the desk, its name,
 * what it shares, what it received today, its key, and a way to Settings.
 */
@Composable
fun ThisDeviceScreen(hub: HubState, ss: SyncState) {
    val env = LocalEnv.current
    val form = LocalForm.current
    val context = LocalContext.current
    val now = rememberNow()
    val self = hub.self
    val ready = (hub.running && ss.available) || ss.demo
    ScrollPage(
        title = env.selfWord, onBack = env.back, readingWidth = 760.dp,
        actions = { TtIconButton(TtIcons.Settings, "Settings", { env.open(Destination.Settings) }) },
        header = {
            val selfData = FaceLogic.forSelf(env.selfWord, ss, self?.id, self?.status)
            DeskBand(
                listOf(BandItem("self", env.selfModel(self?.id), selfData, if (hub.running || ss.demo) FaceMode.Idle else FaceMode.Asleep, tag = env.selfWord, label = "${env.selfWord}. ${FaceLogic.describe(selfData, FaceMode.Idle)}")),
                height = if (form.tablet) 260.dp else 250.dp, objectHeight = if (form.tablet) 170.dp else 176.dp, horizon = if (form.tablet) 190.dp else 196.dp,
                pad = 40.dp, gap = 72.dp, centerTags = true, edge = true, modifier = Modifier.padding(bottom = 4.dp),
            )
        },
    ) {

        Section("Its name") {
            NameField(hub, env.controller, "Your other devices show it as")
        }

        Section("What it shares") {
            val clip = ss.clipboardSettings
            PaperList(
                rows = listOf(
                    {
                        SwitchRow(
                            "Its notifications",
                            if (ss.listener.granted) "Shown on your other devices, with reply" else "Needs notification access first",
                            checked = env.prefs.forwardNotifications && ss.listener.granted,
                            onChange = { on ->
                                if (!ss.listener.granted) env.open(Destination.Setup("notifications", flow = false)) else env.prefs.forwardNotifications = on
                            },
                        )
                    },
                    {
                        SwitchRow(
                            "What you copy", if (ss.automaticClipboard) "Sent to your devices that are awake" else "Sent when you use the tile or share it",
                            checked = clip?.autoSend ?: true, enabled = ready && clip != null && !ss.isBusy(SyncBusy.CLIPBOARD_SETTINGS),
                            onChange = { env.sync.updateClipboardSettings(Patches.clipboard(autoSend = it)) },
                        )
                    },
                    {
                        SwitchRow(
                            "What they copy", "Lands on this ${env.selfKind}'s clipboard",
                            checked = clip?.autoApply ?: true, enabled = ready && clip != null && !ss.isBusy(SyncBusy.CLIPBOARD_SETTINGS),
                            onChange = { env.sync.updateClipboardSettings(Patches.clipboard(autoApply = it)) },
                        )
                    },
                    { ListRow("App by app", "Sync, No history or Off for each app", onClick = { env.open(Destination.AppModes) }) },
                    { ListRow("Its notification history", "What this ${env.selfKind} showed, kept here", onClick = { self?.id?.let { env.open(Destination.History(it)) } }) },
                ),
            )
        }

        Section("Received today") {
            val start = Calendar.getInstance().apply { timeInMillis = now; set(Calendar.HOUR_OF_DAY, 0); set(Calendar.MINUTE, 0); set(Calendar.SECOND, 0) }.timeInMillis
            val today = ss.transfers.values.filter { it.direction == TransferDirection.INCOMING && it.state == TransferState.DONE && it.startedAt.toLong() >= start }
                .sortedByDescending { it.startedAt }
            if (today.isEmpty()) {
                PaperList(rows = listOf { ListRow("Nothing yet today.", null) })
            } else {
                PaperList(rows = today.map { t -> { ListRow(Transfers.what(t), "From ${hub.pairedDevice(t.peer)?.name ?: "a device"} · ${Format.hm(t.startedAt.toLong())} · Downloads/AxiHub", icon = TtIcons.Folder) } })
            }
        }

        Section("Its key") {
            PaperList(
                rows = listOf {
                    ListRow(
                        self?.id?.let { Format.deviceId(it).uppercase() } ?: "Known once AxiHub runs",
                        "Your other devices check this when they connect. Compare it if you are asked to.",
                        icon = TtIcons.Hub, wrap = true,
                    ) {
                        if (self != null) TtButton("Copy", { env.copied(context, "Device key", self.id, "Key") }, size = ButtonSize.SMALL, onPaper = true)
                    }
                },
            )
        }

        MetaNote(
            "${Build.MANUFACTURER.replaceFirstChar { it.uppercase() }} ${Build.MODEL} · Android ${Build.VERSION.RELEASE} · AxiHub ${self?.appVersion?.ifEmpty { null } ?: BuildConfig.VERSION_NAME}",
            Modifier.padding(top = 20.dp),
        )
        if (!hub.running && !env.demo) {
            Row(Modifier.fillMaxWidth().padding(top = 12.dp), horizontalArrangement = Arrangement.End) {
                TtButton("Turn AxiHub on", { env.prefs.hubEnabled = true; HubService.start(context) }, kind = ButtonKind.PRIMARY, size = ButtonSize.SMALL)
            }
        }
    }
}

/** The device's name, as the other devices show it; saved with Done or Save. */
@Composable
fun NameField(hub: HubState, controller: HubController, label: String) {
    val env = LocalEnv.current
    val settings = hub.settings
    var name by rememberSaveable { mutableStateOf(settings?.deviceName ?: hub.self?.name ?: "") }
    LaunchedEffect(settings?.deviceName) { settings?.deviceName?.let { name = it } }
    val valid = name.trim().isNotEmpty() && name.trim().toByteArray().size <= 200 && name.none { it.isISOControl() }
    val changed = settings != null && name.trim() != settings.deviceName
    TtTextField(
        name, { name = it }, label, enabled = settings != null || env.demo,
        capitalization = KeyboardCapitalization.Words, imeAction = ImeAction.Done,
        onIme = { if (valid && changed) env.real { controller.rename(name) } },
        isError = name.isNotEmpty() && !valid,
        trailing = if (changed) ({
            TtButton("Save", { env.real { controller.rename(name) } }, kind = ButtonKind.PRIMARY, size = ButtonSize.SMALL, enabled = valid && hub.running, busy = hub.isBusy(Busy.SETTINGS), modifier = Modifier.padding(end = 4.dp))
        }) else null,
    )
    if (settings == null && !env.demo) Text("Start AxiHub to change the name.", style = Tt.type.meta, color = Tt.colors.ink2, modifier = Modifier.padding(top = 8.dp))
}
