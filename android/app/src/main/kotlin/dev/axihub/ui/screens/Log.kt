package dev.axihub.ui.screens

import android.content.Intent
import android.os.Build
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import androidx.core.content.FileProvider
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.axihub.core.LogLevel
import dev.axihub.hub.Busy
import dev.axihub.hub.HubState
import dev.axihub.sync.History
import dev.axihub.ui.LocalEnv
import dev.axihub.ui.LocalForm
import dev.axihub.ui.LocalPhone
import dev.axihub.ui.copied
import dev.axihub.ui.rememberNow
import dev.axihub.ui.components.ButtonKind
import dev.axihub.ui.components.IconWell
import dev.axihub.ui.components.Segmented
import dev.axihub.ui.components.TtAppBar
import dev.axihub.ui.components.TtButton
import dev.axihub.ui.components.TtDialog
import dev.axihub.ui.components.TtIconButton
import dev.axihub.ui.components.boldMarked
import dev.axihub.ui.format.ActivityWords
import dev.axihub.ui.format.Format
import dev.axihub.ui.theme.Tt
import dev.axihub.ui.theme.TtIcons
import kotlinx.coroutines.launch
import java.io.File

/**
 * Activity (spec/phase3.md 7.4): what happened between this device and the others, from the
 * core's record (kept across restarts), in sentences; and, for a bug report, the technical log
 * of the hub and this app (Copy and Share). Neither holds what you copied, sent, texted or said.
 */
@Composable
fun LogScreen(hub: HubState) {
    val env = LocalEnv.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val c = Tt.colors
    val ps = LocalPhone.current
    var view by rememberSaveable { mutableStateOf(if (ps.available) "activity" else "log") }
    var confirm by rememberSaveable { mutableStateOf(false) }
    val logs by env.controller.logs.collectAsStateWithLifecycle()
    Column(Modifier.fillMaxSize().background(c.desk)) {
        TtAppBar(title = "Activity", h1 = true, onBack = env.back, background = c.desk, actions = {
            if (view == "activity") {
                TtIconButton(TtIcons.Trash, "Clear activity", { confirm = true }, enabled = ps.activity.isNotEmpty())
            } else {
                TtIconButton(TtIcons.Copy, "Copy the log", {
                    env.copied(context, "AxiHub log", logs.joinToString("\n") { "${Format.clock(it.time.toLong())} ${it.level.name.lowercase()} ${it.message}" }, "Log")
                })
                TtIconButton(TtIcons.Share, "Share the log", {
                    scope.launch {
                        val path = env.controller.exportLogs() ?: return@launch
                        share(context, File(path))
                    }
                }, enabled = hub.running && !hub.isBusy(Busy.EXPORT))
            }
        })
        Column(Modifier.gutter().fillMaxWidth()) {
            Segmented(listOf("activity", "log"), view, label = { if (it == "activity") "What happened" else "Details for a bug report" }, onSelect = { view = it }, fill = !LocalForm.current.tablet)
            Text(
                if (view == "activity") "What happened between this ${env.selfKind} and your other devices, kept as long as your notification history."
                else "What AxiHub did, for finding out why a device did not connect. Share it with whoever helps you; it holds no contents of what you copied or sent.",
                style = Tt.type.meta, color = c.ink2, modifier = Modifier.padding(top = 10.dp, bottom = 12.dp),
            )
        }
        Box(Modifier.weight(1f).gutter().padding(bottom = 16.dp)) {
            if (view == "activity") ActivityList(hub) else RawLog(logs)
        }
        BottomSpace(0.dp)
    }
    if (confirm) {
        TtDialog(onDismiss = { confirm = false }, title = "Clear activity on this ${env.selfKind}?") {
            Text("Clear activity on this ${env.selfKind}?", style = Tt.type.head, color = c.ink)
            Text("The record of what happened between your devices is deleted here. Your devices keep their own records.", style = Tt.type.body, color = c.ink2, modifier = Modifier.padding(top = 10.dp))
            Row(Modifier.fillMaxWidth().padding(top = 24.dp), horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.End)) {
                TtButton("Cancel", { confirm = false }, kind = ButtonKind.QUIET)
                TtButton("Clear", { env.phone.clearActivity(); confirm = false }, kind = ButtonKind.DANGER)
            }
        }
    }
}

@Composable
private fun ActivityList(hub: HubState) {
    val env = LocalEnv.current
    val c = Tt.colors
    val ps = LocalPhone.current
    val now = rememberNow()
    val entries = ps.activity
    LazyColumn(Modifier.fillMaxSize().clip(Tt.r18).background(c.paper), contentPadding = PaddingValues(vertical = 8.dp)) {
        if (entries.isEmpty()) item {
            Text("Nothing yet. Pairing, copies, files, texts, calls and screens shared between your devices show here.", style = Tt.type.body, color = c.ink2, modifier = Modifier.padding(16.dp))
        }
        var lastDay: String? = null
        for (e in entries) {
            val day = History.dayKey(e.time.toLong(), java.util.TimeZone.getDefault())
            if (day != lastDay) {
                lastDay = day
                item(key = "day:$day") {
                    Text(History.dayLabel(e.time.toLong(), now), style = Tt.type.metaStrong, color = c.ink2, modifier = Modifier.padding(start = 16.dp, top = 12.dp, bottom = 4.dp).semantics { heading() })
                }
            }
            item(key = "a:${e.id}") {
                val s = ActivityWords.sentence(e, e.device?.let { id -> hub.pairedDevice(id)?.name }, env.selfKind)
                Row(Modifier.fillMaxWidth().heightIn(min = 64.dp).padding(horizontal = 16.dp, vertical = 10.dp), verticalAlignment = Alignment.CenterVertically) {
                    IconWell(
                        when (s.glyph) {
                            ActivityWords.Glyph.DEVICE -> TtIcons.Device
                            ActivityWords.Glyph.CLIPBOARD -> TtIcons.Clip
                            ActivityWords.Glyph.FILE -> TtIcons.File
                            ActivityWords.Glyph.LINK -> TtIcons.Link
                            ActivityWords.Glyph.RING -> TtIcons.Bell
                            ActivityWords.Glyph.MESSAGE -> TtIcons.Message
                            ActivityWords.Glyph.CALL -> TtIcons.Phone
                            ActivityWords.Glyph.SCREEN -> TtIcons.Screen
                        },
                        tint = if (s.problem) c.danger else c.ink2,
                    )
                    Spacer(Modifier.width(14.dp))
                    Column(Modifier.weight(1f)) {
                        Text(boldMarked(s.lead), style = Tt.type.body, color = c.ink)
                        if (s.detail != null) Text(s.detail, style = Tt.type.meta, color = if (s.problem) c.danger else c.ink2)
                    }
                    Text(Format.hm(e.time.toLong()), style = Tt.type.meta.copy(fontFeatureSettings = "tnum"), color = c.ink2, modifier = Modifier.padding(start = 12.dp).widthIn(min = 40.dp))
                }
            }
        }
    }
}

@Composable
private fun RawLog(logs: List<dev.axihub.core.LogEntry>) {
    val c = Tt.colors
    val list = rememberLazyListState()
    LaunchedEffect(logs.size) {
        val atEnd = list.layoutInfo.visibleItemsInfo.lastOrNull()?.index?.let { it >= logs.size - 3 } ?: true
        if (atEnd && logs.isNotEmpty()) list.scrollToItem(logs.lastIndex)
    }
    SelectionContainer(Modifier.fillMaxSize()) {
        LazyColumn(
            state = list,
            modifier = Modifier.fillMaxSize().clip(Tt.r18).background(c.paper).semantics { contentDescription = "Log lines" },
            contentPadding = PaddingValues(14.dp),
        ) {
            if (logs.isEmpty()) item { Text("Nothing logged yet.", style = Tt.type.body, color = c.ink2) }
            itemsIndexed(logs, key = { i, e -> "$i:${e.time}" }) { _, e ->
                val levelColor = when (e.level) {
                    LogLevel.ERROR -> c.danger
                    LogLevel.WARN -> c.warn
                    LogLevel.INFO -> c.ink2
                    LogLevel.DEBUG -> c.ink3
                }
                Text(
                    buildAnnotatedString {
                        withStyle(SpanStyle(color = c.ink2)) { append(Format.clock(e.time.toLong())) }
                        append("  ")
                        withStyle(SpanStyle(color = levelColor, fontWeight = FontWeight(600))) { append(e.level.name.lowercase()) }
                        append("  ")
                        withStyle(SpanStyle(color = if (e.level == LogLevel.DEBUG) c.ink2 else c.ink)) { append(e.message) }
                    },
                    style = Tt.type.meta.copy(fontFeatureSettings = "tnum"),
                    modifier = Modifier.fillMaxWidth().padding(vertical = 3.dp),
                )
            }
        }
    }
}

private fun share(context: android.content.Context, file: File) {
    val uri = FileProvider.getUriForFile(context, "${context.packageName}.files", file)
    val send = Intent(Intent.ACTION_SEND)
        .setType("text/plain")
        .putExtra(Intent.EXTRA_STREAM, uri)
        .putExtra(Intent.EXTRA_SUBJECT, "AxiHub log from ${Build.MANUFACTURER} ${Build.MODEL}")
        .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
    context.startActivity(Intent.createChooser(send, "Share the AxiHub log").addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
}
