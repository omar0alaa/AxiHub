package dev.axihub.ui.screens

import dev.axihub.core.NotificationApp
import dev.axihub.core.NotificationAppMode
import android.graphics.Bitmap
import android.graphics.Canvas
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.axihub.sync.SyncBusy
import dev.axihub.sync.SyncController
import dev.axihub.sync.SyncState
import dev.axihub.ui.PageColumn
import dev.axihub.ui.components.AppGlyph
import dev.axihub.ui.components.AxiButton
import dev.axihub.ui.components.Hairline
import dev.axihub.ui.components.Note
import dev.axihub.ui.components.PageTitle
import dev.axihub.ui.components.SearchField
import dev.axihub.ui.components.Section
import dev.axihub.ui.format.Format
import dev.axihub.ui.rememberNow
import dev.axihub.ui.theme.Axi
import dev.axihub.ui.theme.AxiIcons
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

private fun modeLabel(m: NotificationAppMode) = when (m) {
    NotificationAppMode.SYNC -> "Sync"
    NotificationAppMode.NO_HISTORY -> "No history"
    NotificationAppMode.OFF -> "Off"
}

private fun modeDetail(m: NotificationAppMode) = when (m) {
    NotificationAppMode.SYNC -> "Shown on your other devices and kept in their history."
    NotificationAppMode.NO_HISTORY -> "Shown on your other devices, gone from them once dismissed."
    NotificationAppMode.OFF -> "Never leaves this device."
}

/** The apps that posted notifications here, each with its mode (contract: sync, no_history, off). */
@Composable
fun NotificationAppsPage(ss: SyncState, sync: SyncController) {
    val now = rememberNow()
    var query by rememberSaveable { mutableStateOf("") }
    LaunchedEffect(Unit) { sync.refreshApps() }
    val apps = ss.apps.filter { query.isBlank() || it.appName.contains(query.trim(), ignoreCase = true) || it.appId.contains(query.trim(), ignoreCase = true) }
    PageColumn {
        PageTitle("Apps that notify", Modifier.padding(top = 8.dp))
        Text(
            "Choose which apps' notifications your other devices see. A new app syncs until you change it here; the choice applies on every device.",
            style = Axi.type.bodySmall, color = Axi.colors.inkMuted, modifier = Modifier.padding(top = 4.dp),
        )
        Section("Modes") {
            for (m in NotificationAppMode.entries) {
                Row(Modifier.fillMaxWidth().padding(vertical = 8.dp)) {
                    Text(modeLabel(m), style = Axi.type.bodyMedium, color = Axi.colors.ink, modifier = Modifier.width(110.dp))
                    Text(modeDetail(m), style = Axi.type.bodySmall, color = Axi.colors.inkMuted, modifier = Modifier.weight(1f))
                }
            }
        }
        Section("Apps") {
            if (ss.apps.size > 8) {
                SearchField(query, { query = it }, "Find an app", Modifier.fillMaxWidth().padding(top = 12.dp, bottom = 4.dp))
            }
            if (ss.apps.isEmpty()) {
                Note(if (!ss.available) "Not available yet: this version of the hub does not include notification sync." else "No app has posted a notification since access was turned on.")
            }
            for (app in apps) AppRow(app, now, ss.isBusy(SyncBusy.appMode(app.appId))) { sync.setAppMode(app.appId, it) }
        }
    }
}

@Composable
private fun AppRow(app: NotificationApp, now: Long, busy: Boolean, onMode: (NotificationAppMode) -> Unit) {
    val context = LocalContext.current
    var icon by remember(app.appId) { mutableStateOf<ImageBitmap?>(null) }
    LaunchedEffect(app.appId) {
        icon = withContext(Dispatchers.IO) {
            runCatching {
                val d = context.packageManager.getApplicationIcon(app.appId)
                val bmp = Bitmap.createBitmap(96, 96, Bitmap.Config.ARGB_8888)
                d.setBounds(0, 0, 96, 96)
                d.draw(Canvas(bmp))
                bmp.asImageBitmap()
            }.getOrNull()
        }
    }
    var open by remember { mutableStateOf(false) }
    Row(Modifier.fillMaxWidth().heightIn(min = 64.dp).padding(vertical = 10.dp), verticalAlignment = Alignment.CenterVertically) {
        AppGlyph(app.appName, null, null, bitmap = icon)
        Spacer(Modifier.width(12.dp))
        Column(Modifier.weight(1f)) {
            Text(app.appName, style = Axi.type.bodyMedium, color = Axi.colors.ink, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(
                app.lastSeen?.let { "Last notified ${Format.relative(it.toLong(), now)}" } ?: "Has not notified recently",
                style = Axi.type.label, color = Axi.colors.inkMuted,
            )
        }
        Spacer(Modifier.width(12.dp))
        Box {
            AxiButton(modeLabel(app.mode), onClick = { open = true }, icon = AxiIcons.ChevronDown, small = true, busy = busy)
            DropdownMenu(expanded = open, onDismissRequest = { open = false }, containerColor = Axi.colors.surface) {
                for (m in NotificationAppMode.entries) {
                    DropdownMenuItem(
                        text = {
                            Column(Modifier.padding(vertical = 4.dp)) {
                                Text(modeLabel(m), style = Axi.type.bodyMedium, color = Axi.colors.ink)
                                Text(modeDetail(m), style = Axi.type.label, color = Axi.colors.inkMuted)
                            }
                        },
                        leadingIcon = if (m == app.mode) ({ androidx.compose.material3.Icon(AxiIcons.Check, null, tint = Axi.colors.accentInk) }) else null,
                        onClick = {
                            open = false
                            if (m != app.mode) onMode(m)
                        },
                    )
                }
            }
        }
    }
    Hairline()
}
