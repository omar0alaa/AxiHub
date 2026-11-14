package dev.axihub.ui.screens

import android.content.Intent
import android.os.Build
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import androidx.core.content.FileProvider
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.axihub.core.LogLevel
import dev.axihub.hub.Busy
import dev.axihub.hub.HubController
import dev.axihub.ui.components.AxiButton
import dev.axihub.ui.components.ButtonKind
import dev.axihub.ui.components.LocalExpanded
import dev.axihub.ui.components.PageTitle
import dev.axihub.ui.components.Well
import dev.axihub.ui.components.copyText
import dev.axihub.ui.format.Format
import dev.axihub.ui.theme.Axi
import dev.axihub.ui.theme.AxiIcons
import kotlinx.coroutines.launch
import java.io.File

/** The activity log: what the core and this app reported, with export and share. */
@Composable
fun LogPage(controller: HubController) {
    val context = LocalContext.current
    val logs by controller.logs.collectAsStateWithLifecycle()
    val state by controller.state.collectAsStateWithLifecycle()
    val scope = rememberCoroutineScope()
    val list = rememberLazyListState()
    var exported by remember { mutableStateOf<String?>(null) }
    val expanded = LocalExpanded.current

    // Follow new lines while the view is at the bottom.
    LaunchedEffect(logs.size) {
        val atEnd = list.layoutInfo.visibleItemsInfo.lastOrNull()?.index?.let { it >= logs.size - 3 } ?: true
        if (atEnd && logs.isNotEmpty()) list.scrollToItem(logs.lastIndex)
    }

    Column(
        Modifier
            .fillMaxSize()
            .background(Axi.colors.ground)
            .windowInsetsPadding(WindowInsets.safeDrawing.only(if (expanded) WindowInsetsSides.Bottom + WindowInsetsSides.End else WindowInsetsSides.Bottom + WindowInsetsSides.Horizontal))
            .padding(horizontal = if (expanded) 40.dp else 20.dp, vertical = if (expanded) 32.dp else 8.dp),
    ) {
        PageTitle("Activity log")
        Text(
            "What the hub did, for finding out why a device did not connect. Share it with whoever helps you.",
            style = Axi.type.bodySmall, color = Axi.colors.inkMuted, modifier = Modifier.padding(top = 4.dp),
        )
        Spacer(Modifier.height(16.dp))
        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            AxiButton(
                "Share log", icon = AxiIcons.Share, kind = ButtonKind.PRIMARY, busy = state.isBusy(Busy.EXPORT), enabled = state.running,
                onClick = {
                    scope.launch {
                        val path = controller.exportLogs() ?: return@launch
                        exported = path
                        share(context, File(path))
                    }
                },
            )
            AxiButton("Copy all", icon = AxiIcons.Copy, onClick = {
                copyText(context, "AxiHub log", logs.joinToString("\n") { "${Format.clock(it.time.toLong())} ${it.level.name.lowercase()} ${it.message}" })
            })
        }
        exported?.let {
            Spacer(Modifier.height(12.dp))
            Text("Saved to", style = Axi.type.label, color = Axi.colors.inkMuted)
            Well(it, copyLabel = "log path")
        }
        Spacer(Modifier.height(16.dp))
        SelectionContainer(Modifier.weight(1f)) {
            LazyColumn(
                state = list,
                modifier = Modifier
                    .fillMaxSize()
                    .background(Axi.colors.surface, Axi.md)
                    .border(1.dp, Axi.colors.line, Axi.md)
                    .semantics { contentDescription = "Log lines" },
                contentPadding = androidx.compose.foundation.layout.PaddingValues(12.dp),
            ) {
                if (logs.isEmpty()) {
                    item { Text("Nothing logged yet.", style = Axi.type.mono, color = Axi.colors.inkFaint) }
                }
                itemsIndexed(logs, key = { i, e -> "$i:${e.time}" }) { _, e ->
                    val levelColor = when (e.level) {
                        LogLevel.ERROR -> Axi.colors.danger
                        LogLevel.WARN -> Axi.colors.warn
                        LogLevel.INFO -> Axi.colors.inkMuted
                        LogLevel.DEBUG -> Axi.colors.inkFaint
                    }
                    Row(Modifier.fillMaxWidth().padding(vertical = 2.dp)) {
                        Text(
                            buildAnnotatedString {
                                withStyle(SpanStyle(color = Axi.colors.inkFaint)) { append(Format.clock(e.time.toLong())) }
                                append("  ")
                                withStyle(SpanStyle(color = levelColor)) { append(e.level.name.lowercase().padEnd(5)) }
                                append("  ")
                                withStyle(SpanStyle(color = if (e.level == LogLevel.DEBUG) Axi.colors.inkFaint else Axi.colors.ink)) { append(e.message) }
                            },
                            style = Axi.type.mono,
                        )
                        Spacer(Modifier.width(4.dp))
                    }
                }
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
