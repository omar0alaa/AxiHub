package dev.axihub.ui

import dev.axihub.core.ClipboardContent
import dev.axihub.core.ClipboardKind
import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.provider.OpenableColumns
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.core.content.IntentCompat
import dev.axihub.AxiHubApp
import dev.axihub.core.ConnectionState
import dev.axihub.core.PairedDevice
import dev.axihub.sync.Availability
import dev.axihub.sync.Caps
import dev.axihub.sync.Features
import dev.axihub.sync.Links
import dev.axihub.sync.Transfers
import dev.axihub.ui.components.AxiButton
import dev.axihub.ui.components.ButtonKind
import dev.axihub.ui.components.DeviceIcon
import dev.axihub.ui.components.Hairline
import dev.axihub.ui.components.Lamp
import dev.axihub.ui.components.Segmented
import dev.axihub.ui.format.Format
import dev.axihub.ui.theme.Axi
import dev.axihub.ui.theme.AxiHubTheme
import dev.axihub.ui.theme.AxiIcons
import dev.axihub.ui.theme.tabular
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/**
 * The share-sheet target: what was shared, then the paired devices to send it to. Files go as a
 * transfer; text can go to the other device's clipboard or arrive there as a link or text.
 * Shared files are opened as soon as a device is chosen, so the read grant of the share cannot
 * lapse while the transfer runs.
 */
class ShareActivity : ComponentActivity() {
    override fun onStart() {
        super.onStart()
        // Shared from another app while AxiHub was closed: start the hub as opening the app does.
        val app = application as AxiHubApp
        if (app.prefs.hubEnabled) runCatching { dev.axihub.hub.HubService.start(this) }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        val shared = Shared.from(intent)
        setContent {
            val dark by DebugInbox.darkTheme.collectAsState()
            AxiHubTheme(darkTheme = dark ?: isSystemInDarkTheme()) {
                ShareSheet(shared, onClose = { finish() })
            }
        }
    }
}

/** What arrived from the share sheet. */
internal data class Shared(val uris: List<Uri>, val text: String?) {
    val isFiles get() = uris.isNotEmpty()

    companion object {
        fun from(intent: Intent?): Shared {
            if (intent == null) return Shared(emptyList(), null)
            val uris = when (intent.action) {
                Intent.ACTION_SEND -> listOfNotNull(IntentCompat.getParcelableExtra(intent, Intent.EXTRA_STREAM, Uri::class.java))
                Intent.ACTION_SEND_MULTIPLE -> IntentCompat.getParcelableArrayListExtra(intent, Intent.EXTRA_STREAM, Uri::class.java).orEmpty()
                else -> emptyList()
            }
            val text = intent.getCharSequenceExtra(Intent.EXTRA_TEXT)?.toString()?.takeIf { it.isNotBlank() }
            return Shared(uris, text)
        }
    }
}

private enum class TextAs(val label: String) { CLIPBOARD("Clipboard"), LINK("Link"), TEXT("Text") }

@Composable
internal fun ShareSheet(shared: Shared, onClose: () -> Unit) {
    val context = androidx.compose.ui.platform.LocalContext.current
    val app = context.applicationContext as AxiHubApp
    val hub by app.controller.state.collectAsState()
    val sync by app.sync.state.collectAsState()
    val scope = rememberCoroutineScope()
    val c = Axi.colors
    val url = shared.text?.let { Links.asUrl(it) }
    var textAs by remember { mutableStateOf(if (url != null) TextAs.LINK else TextAs.CLIPBOARD) }
    var summary by remember { mutableStateOf(if (shared.isFiles) "${shared.uris.size} ${if (shared.uris.size == 1) "file" else "files"}" else "") }
    LaunchedEffect(shared) {
        if (shared.isFiles) summary = withContext(Dispatchers.IO) { describeFiles(context, shared.uris) }
    }
    val capability = when {
        shared.isFiles -> Caps.FILES
        textAs == TextAs.CLIPBOARD -> Caps.CLIPBOARD
        else -> Caps.LINK
    }

    fun send(d: PairedDevice) {
        when {
            shared.isFiles -> scope.launch {
                val items = withContext(Dispatchers.IO) { shared.uris.mapNotNull { app.transferIo.register(it) } }
                if (items.isEmpty()) {
                    Toast.makeText(context, "AxiHub could not open what was shared", Toast.LENGTH_SHORT).show()
                } else {
                    app.sync.sendContent(d.id, items, onFailed = { items.forEach { app.transferIo.close(it.id) } })
                    Toast.makeText(context, "Sending to ${d.name}", Toast.LENGTH_SHORT).show()
                }
                onClose()
            }
            textAs == TextAs.CLIPBOARD -> {
                val t = shared.text.orEmpty()
                app.sync.sendClipboard(d.id, ClipboardContent(ClipboardKind.TEXT, "text/plain", t, null, t.toByteArray().size.toULong(), "", System.currentTimeMillis().toULong()), false, "share")
                onClose()
            }
            else -> {
                app.sync.sendLink(d.id, shared.text.orEmpty())
                onClose()
            }
        }
    }

    BoxWithConstraints(
        Modifier.fillMaxSize().background(c.scrim).clickable(remember { MutableInteractionSource() }, indication = null, onClick = onClose),
    ) {
        val wide = maxWidth >= 600.dp
        val panelMax = maxHeight * 0.85f
        Box(Modifier.fillMaxSize(), contentAlignment = if (wide) Alignment.Center else Alignment.BottomCenter) {
        Column(
            Modifier
                .widthIn(max = 520.dp)
                .fillMaxWidth()
                .heightIn(max = panelMax)
                .shadow(16.dp, if (wide) Axi.lg else RoundedCornerShape(topStart = 12.dp, topEnd = 12.dp))
                .background(c.surface, if (wide) Axi.lg else RoundedCornerShape(topStart = 12.dp, topEnd = 12.dp))
                .clickable(remember { MutableInteractionSource() }, indication = null) { }
                .windowInsetsPadding(WindowInsets.navigationBars)
                .verticalScroll(rememberScrollState())
                .padding(24.dp),
        ) {
            Text("Send with AxiHub", style = Axi.type.heading, color = c.ink)
            Spacer(Modifier.height(12.dp))
            Row(verticalAlignment = Alignment.CenterVertically) {
                Icon(if (shared.isFiles) AxiIcons.File else if (url != null) AxiIcons.Link else AxiIcons.Clipboard, null, tint = c.inkMuted, modifier = Modifier.size(20.dp))
                Spacer(Modifier.width(10.dp))
                Text(
                    when {
                        shared.isFiles -> summary
                        url != null -> url
                        else -> "Text · ${shared.text?.length ?: 0} characters"
                    },
                    style = Axi.type.bodyMedium.tabular(), color = c.ink, maxLines = 2, overflow = TextOverflow.Ellipsis,
                )
            }
            if (!shared.isFiles && shared.text != null) {
                Spacer(Modifier.height(16.dp))
                Text("Arrives as", style = Axi.type.bodySmall, color = c.inkMuted)
                Spacer(Modifier.height(6.dp))
                Segmented(
                    options = if (url != null) listOf(TextAs.LINK, TextAs.CLIPBOARD) else listOf(TextAs.CLIPBOARD, TextAs.TEXT),
                    selected = textAs, label = { it.label }, onSelect = { textAs = it },
                )
                Text(
                    when (textAs) {
                        TextAs.CLIPBOARD -> "Put on the other device's clipboard, ready to paste."
                        TextAs.LINK -> "Opens there, or waits in a notification."
                        TextAs.TEXT -> "Shows there as a notification you can copy from."
                    },
                    style = Axi.type.bodySmall, color = c.inkMuted, modifier = Modifier.padding(top = 6.dp),
                )
            }
            Spacer(Modifier.height(20.dp))
            Text("To", style = Axi.type.title, color = c.ink)
            Spacer(Modifier.height(8.dp))
            Hairline()
            if (shared.uris.isEmpty() && shared.text == null) {
                Text("Nothing AxiHub can send was shared.", style = Axi.type.bodySmall, color = c.inkMuted, modifier = Modifier.padding(vertical = 12.dp))
            } else if (!hub.running) {
                Text("AxiHub is not running. Open it and turn the hub on, then share again.", style = Axi.type.bodySmall, color = c.inkMuted, modifier = Modifier.padding(vertical = 12.dp))
            } else if (hub.paired.isEmpty()) {
                Text("No paired devices yet. Add one in AxiHub first.", style = Axi.type.bodySmall, color = c.inkMuted, modifier = Modifier.padding(vertical = 12.dp))
            } else {
                for (d in hub.paired) {
                    val a = Features.availability(sync, hub.self?.capabilities, d, capability)
                    val online = d.state == ConnectionState.ONLINE
                    val reason = Features.unavailableReason(a, d.name, if (shared.isFiles) "Sending files" else if (capability == Caps.CLIPBOARD) "Clipboard sync" else "Sending links")
                    val enabled = a == Availability.Ready && online
                    Row(
                        Modifier
                            .fillMaxWidth()
                            .heightIn(min = 60.dp)
                            .clickable(enabled = enabled, role = Role.Button, onClickLabel = "Send to ${d.name}") { send(d) }
                            .padding(vertical = 10.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        DeviceIcon(d.deviceType, size = 24.dp, tint = if (enabled) c.inkMuted else c.inkFaint)
                        Spacer(Modifier.width(14.dp))
                        Column(Modifier.weight(1f)) {
                            Text(d.name, style = Axi.type.bodyMedium, color = if (enabled) c.ink else c.inkFaint, maxLines = 1, overflow = TextOverflow.Ellipsis)
                            Text(
                                reason ?: if (!online) "Offline. Sending works while it is online." else Format.slotLine(d, System.currentTimeMillis()),
                                style = Axi.type.label, color = c.inkMuted, maxLines = 2,
                            )
                        }
                        Spacer(Modifier.width(12.dp))
                        Lamp(d.state, size = 10.dp)
                    }
                    Hairline()
                }
            }
            Spacer(Modifier.height(20.dp))
            Box(Modifier.fillMaxWidth(), contentAlignment = Alignment.CenterEnd) {
                AxiButton("Cancel", onClick = onClose, kind = ButtonKind.GHOST)
            }
        }
        }
    }
}

private fun describeFiles(context: android.content.Context, uris: List<Uri>): String {
    var total = 0L
    var firstName: String? = null
    for (u in uris) {
        runCatching {
            context.contentResolver.query(u, arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE), null, null, null)?.use { c ->
                if (c.moveToFirst()) {
                    if (firstName == null) firstName = c.getString(0)
                    if (!c.isNull(1)) total += c.getLong(1)
                }
            }
        }
    }
    val what = if (uris.size == 1) firstName ?: "1 file" else "${uris.size} files"
    return if (total > 0) "$what · ${Transfers.size(total)}" else what
}
