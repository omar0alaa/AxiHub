package dev.axihub.ui.screens

import dev.axihub.core.NotificationAppMode
import android.app.StatusBarManager
import android.content.ComponentName
import android.graphics.drawable.Icon as AndroidIcon
import android.os.Build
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
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import dev.axihub.AxiHubApp
import dev.axihub.R
import dev.axihub.setup.SettingsTarget
import dev.axihub.setup.SystemAccess
import dev.axihub.sync.SyncState
import dev.axihub.sync.WorkerStatus
import dev.axihub.ui.SendClipboardTile
import dev.axihub.ui.components.AxiButton
import dev.axihub.ui.components.ButtonKind
import dev.axihub.ui.components.Fact
import dev.axihub.ui.components.FactText
import dev.axihub.ui.components.Hairline
import dev.axihub.ui.components.Note
import dev.axihub.ui.components.Section
import dev.axihub.ui.components.Well
import dev.axihub.ui.format.Format
import dev.axihub.ui.nav.Destination
import dev.axihub.ui.theme.Axi
import dev.axihub.ui.theme.AxiIcons
import dev.axihub.worker.WorkerProtocol

/**
 * Notification access, in two steps on Android 13 and later for a sideloaded app: first "Allow
 * restricted settings" in App info (until then Android greys out the switch), then the switch
 * itself. Both results are detected when the user comes back; nothing to mark by hand.
 */
@Composable
fun NotificationAccessSteps(ss: SyncState, typeWord: String) {
    val context = LocalContext.current
    var tick by remember { mutableIntStateOf(0) }
    LifecycleEventEffect(Lifecycle.Event.ON_RESUME) {
        tick++
        (context.applicationContext as AxiHubApp).refreshListenerStatus()
    }
    val restricted = remember(tick) { SystemAccess.restrictedSettings(context) }
    val granted = ss.listener.granted
    if (granted) {
        StepRow(done = true, title = "Notification access is on", how = if (ss.listener.connected) "AxiHub reads this $typeWord's notifications and hands them to the hub." else "Android has not started AxiHub's listener yet. It usually does within a minute; reopening AxiHub helps.")
        return
    }
    val needsUnlock = restricted == SystemAccess.RestrictedSettings.MAYBE_BLOCKED
    var n = 1
    if (restricted != SystemAccess.RestrictedSettings.NOT_NEEDED) {
        StepRow(
            done = restricted == SystemAccess.RestrictedSettings.ALLOWED,
            title = "${n++}. Allow restricted settings",
            how = "Android keeps notification access switched off for apps installed from outside a store until you allow it. " +
                "In App info, tap ⋮ at the top right, then Allow restricted settings, and confirm.",
            note = "The menu item appears only after Android has refused the switch once. If it is not there, try step ${n} first, then come back here.",
        ) {
            AxiButton("Open app info", onClick = { SystemAccess.open(context, listOf(SettingsTarget.AppDetails)) }, icon = AxiIcons.External, kind = if (needsUnlock) ButtonKind.PRIMARY else ButtonKind.DEFAULT)
        }
    }
    StepRow(
        done = false,
        title = "${n}. Turn on notification access",
        how = "Find AxiHub and switch it on. Android warns that the app can read your notifications: that is what forwards them to your devices. They go only to your own paired devices, end-to-end encrypted.",
    ) {
        AxiButton("Open notification access", onClick = { SystemAccess.openNotificationAccess(context) }, icon = AxiIcons.External, kind = if (needsUnlock) ButtonKind.DEFAULT else ButtonKind.PRIMARY)
    }
}

@Composable
private fun StepRow(done: Boolean, title: String, how: String, note: String? = null, action: (@Composable () -> Unit)? = null) {
    Column(Modifier.fillMaxWidth().padding(vertical = 14.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            if (done) {
                Icon(AxiIcons.Check, contentDescription = "Done", tint = Axi.colors.accentInk, modifier = Modifier.size(18.dp))
                Spacer(Modifier.width(8.dp))
            }
            Text(title, style = Axi.type.title, color = if (done) Axi.colors.accentInk else Axi.colors.ink)
        }
        Text(how, style = Axi.type.body, color = Axi.colors.ink, modifier = Modifier.padding(top = 6.dp).widthIn(max = 600.dp))
        if (note != null && !done) Text(note, style = Axi.type.bodySmall, color = Axi.colors.inkMuted, modifier = Modifier.padding(top = 4.dp).widthIn(max = 600.dp))
        if (action != null && !done) {
            Spacer(Modifier.height(12.dp))
            action()
        }
    }
    Hairline()
}

/** "This device" page: this device as a notification source. */
@Composable
fun ThisDeviceNotifications(ss: SyncState, typeWord: String, available: Boolean, open: (Destination) -> Unit) {
    Section(
        "Notifications from this $typeWord",
        description = "Your other devices show this $typeWord's notifications, with reply and dismiss, and keep a history. " +
            "Texts arrive through your messaging app's notifications, so SMS is included.",
    ) {
        NotificationAccessSteps(ss, typeWord)
        if (ss.listener.granted) {
            val apps = ss.apps
            Fact("Apps", detail = "Choose per app: sync with history, sync without history, or keep it on this $typeWord.") {
                val off = apps.count { it.mode == NotificationAppMode.OFF }
                val noHistory = apps.count { it.mode == NotificationAppMode.NO_HISTORY }
                FactText(
                    when {
                        !available -> "Chosen once the hub supports it"
                        apps.isEmpty() -> "None has posted yet"
                        else -> "${apps.size} ${if (apps.size == 1) "app" else "apps"}" +
                            (if (off > 0) " · $off kept here" else "") + (if (noHistory > 0) " · $noHistory without history" else "")
                    },
                    muted = !available || apps.isEmpty(),
                )
            }
            Spacer(Modifier.height(12.dp))
            AxiButton("Choose apps", onClick = { open(Destination.NotificationApps) }, enabled = available)
            if (!available) Note("Not available yet: this version of the hub does not include notification sync. Access is ready for when it does.")
        }
        Spacer(Modifier.height(8.dp))
    }
}

/** "This device" page: how copies on this device reach the others. */
@Composable
fun ThisDeviceClipboard(ss: SyncState, typeWord: String, now: Long) {
    val context = LocalContext.current
    val app = context.applicationContext as AxiHubApp
    Section(
        "Clipboard on this $typeWord",
        description = "Android lets apps read the clipboard only while they are on screen. A small helper started from a computer gets around that; without it, you send by hand.",
    ) {
        when (val w = ss.worker) {
            is WorkerStatus.Connected -> {
                Fact("Sending copies", detail = "The helper runs until this $typeWord restarts. Copies marked sensitive (passwords) are never sent.") {
                    FactText("Automatic · helper running since ${Format.hm(w.since)}")
                }
                if (w.otherVersion) Note("The helper was started from another version of AxiHub. Start it again from the computer to update it.")
                Spacer(Modifier.height(12.dp))
                AxiButton("Stop the helper", onClick = { app.worker?.stopWorker() }, kind = ButtonKind.DEFAULT)
                Spacer(Modifier.height(12.dp))
            }
            else -> {
                Fact("Sending copies", detail = "Use the Send clipboard tile in quick settings, or share text to AxiHub. Copies marked sensitive are never sent.") {
                    FactText("By hand")
                }
                if (w is WorkerStatus.Rejected) Note(w.reason, color = Axi.colors.danger)
                Column(Modifier.fillMaxWidth().padding(vertical = 12.dp)) {
                    Text("Automatic sending", style = Axi.type.bodyMedium, color = Axi.colors.ink)
                    Text(
                        "AxiHub on a computer can start the helper over USB or wireless debugging. It runs until this $typeWord restarts. " +
                            "To start it yourself, run this with adb from a computer:",
                        style = Axi.type.bodySmall, color = Axi.colors.inkMuted, modifier = Modifier.widthIn(max = 600.dp),
                    )
                    Spacer(Modifier.height(8.dp))
                    Well("adb shell '${WorkerProtocol.START_COMMAND}'", copyLabel = "command")
                }
                Hairline()
            }
        }
        FlowRow(Modifier.padding(top = 12.dp), horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            if (Build.VERSION.SDK_INT >= 33) {
                AxiButton("Add the quick-settings tile", icon = AxiIcons.Plus, onClick = {
                    runCatching {
                        context.getSystemService(StatusBarManager::class.java).requestAddTileService(
                            ComponentName(context, SendClipboardTile::class.java),
                            context.getString(R.string.tile_send_clipboard),
                            AndroidIcon.createWithResource(context, R.drawable.ic_tile_clipboard),
                            context.mainExecutor,
                        ) { }
                    }
                })
            }
        }
        if (Build.VERSION.SDK_INT < 33) Note("Add the Send clipboard tile from the quick-settings editor (the pencil in quick settings).")
        Spacer(Modifier.height(8.dp))
    }
}
