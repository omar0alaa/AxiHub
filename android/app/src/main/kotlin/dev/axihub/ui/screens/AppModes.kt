package dev.axihub.ui.screens

import android.graphics.Bitmap
import android.graphics.Canvas
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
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
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import dev.axihub.core.NotificationApp
import dev.axihub.core.NotificationAppMode
import dev.axihub.sync.SyncBusy
import dev.axihub.sync.SyncState
import dev.axihub.ui.LocalEnv
import dev.axihub.ui.rememberNow
import dev.axihub.ui.components.Paper
import dev.axihub.ui.components.PaperList
import dev.axihub.ui.components.RowText
import dev.axihub.ui.components.SearchField
import dev.axihub.ui.components.Section
import dev.axihub.ui.components.Segmented
import dev.axihub.ui.device.AppTile
import dev.axihub.ui.format.Format
import dev.axihub.ui.theme.Tt
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

private fun modeLabel(m: NotificationAppMode) = when (m) {
    NotificationAppMode.SYNC -> "Sync"
    NotificationAppMode.NO_HISTORY -> "No history"
    NotificationAppMode.OFF -> "Off"
}

/**
 * This device's apps and how their notifications travel (spec/android.md 4.8). The modes are the
 * hub's: Sync (shown on your other devices, with reply, and kept in their history), No history
 * (shown there while active, not kept once cleared) and Off (stays here). A change applies at
 * once on every device.
 */
@Composable
fun AppModesScreen(ss: SyncState) {
    val env = LocalEnv.current
    val now = rememberNow()
    var query by rememberSaveable { mutableStateOf("") }
    LaunchedEffect(Unit) { env.sync.refreshApps() }
    val apps = ss.apps
        .filter { query.isBlank() || it.appName.contains(query.trim(), ignoreCase = true) }
        .sortedBy { it.appName.lowercase() }
    ScrollPage(title = "Notifications from this ${env.selfKind}", onBack = env.back, readingWidth = 760.dp) {
        Paper(Modifier.padding(top = 4.dp)) {
            for ((word, rest) in listOf(
                "Sync" to "shows on your other devices, with reply, and stays in their history.",
                "No history" to "shows there while it is active, and is gone once cleared.",
                "Off" to "stays on this ${env.selfKind} only.",
            )) {
                Text(
                    buildAnnotatedString {
                        withStyle(SpanStyle(fontWeight = FontWeight(650))) { append(word) }
                        withStyle(SpanStyle(color = Tt.colors.ink2)) { append(" $rest") }
                    },
                    style = Tt.type.body, color = Tt.colors.ink, modifier = Modifier.padding(vertical = 4.dp),
                )
            }
        }
        Section("Apps", meta = if (ss.apps.isEmpty()) null else "${ss.apps.size} have posted here") {
            if (ss.apps.size > 8) SearchField(query, { query = it }, "Find an app", Modifier.padding(bottom = 12.dp))
            if (ss.apps.isEmpty()) {
                Paper {
                    Text(
                        if (!ss.available && !ss.demo) "Not available: this version of the hub does not sync notifications." else "No app has posted a notification since notification access was turned on.",
                        style = Tt.type.body, color = Tt.colors.ink2,
                    )
                }
            } else {
                PaperList(rows = apps.map { a -> { AppRow(a, now, ss.isBusy(SyncBusy.appMode(a.appId))) { m -> env.sync.setAppMode(a.appId, m); env.snack.show("${a.appName}: ${modeLabel(m)} on every device") } } })
            }
        }
        MetaNote("A change applies at once, on every device. Off also takes the app out of their history.")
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
    FlowRow(
        Modifier.fillMaxWidth().heightIn(min = 64.dp).padding(horizontal = 16.dp, vertical = 12.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp),
        itemVerticalAlignment = Alignment.CenterVertically,
    ) {
        Row(Modifier.widthIn(min = 150.dp).weight(1f), verticalAlignment = Alignment.CenterVertically) {
            AppTile(app.appId, app.appName, null, 40.dp, radius = 12.dp, bitmap = icon)
            Spacer(Modifier.width(14.dp))
            RowText(app.appName, app.lastSeen?.let { "Last notified ${Format.relative(it.toLong(), now)}" } ?: "Has not notified lately")
        }
        Segmented(
            NotificationAppMode.entries, app.mode, ::modeLabel,
            onSelect = { if (it != app.mode) onMode(it) }, enabled = !busy,
        )
    }
}
