package dev.axihub.ui

import android.content.Intent
import android.graphics.Bitmap
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.provider.OpenableColumns
import android.util.Size
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.core.content.IntentCompat
import dev.axihub.AxiHubApp
import dev.axihub.core.ClipboardContent
import dev.axihub.core.ClipboardKind
import dev.axihub.core.ConnectionState
import dev.axihub.core.DeviceType
import dev.axihub.core.PairedDevice
import dev.axihub.core.Platform
import dev.axihub.core.TransferDirection
import dev.axihub.core.TransferState
import dev.axihub.hub.HubService
import dev.axihub.sync.Availability
import dev.axihub.sync.Caps
import dev.axihub.sync.Features
import dev.axihub.sync.Links
import dev.axihub.sync.Transfers
import dev.axihub.ui.components.ButtonKind
import dev.axihub.ui.components.Segmented
import dev.axihub.ui.components.SnackHost
import dev.axihub.ui.components.SnackState
import dev.axihub.ui.components.TtButton
import dev.axihub.ui.components.TtSheet
import dev.axihub.ui.device.BandItem
import dev.axihub.ui.device.DeskBand
import dev.axihub.ui.device.FaceLogic
import dev.axihub.ui.device.FaceMode
import dev.axihub.ui.device.Models
import dev.axihub.ui.format.Format
import dev.axihub.ui.theme.TabletopTheme
import dev.axihub.ui.theme.Tt
import dev.axihub.ui.theme.TtIcons
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/**
 * The share-sheet target ("Send to device", and a Direct Share shortcut per awake device): a
 * sheet over the sharing app with the desk of devices that can receive. Awake ones say "Drop to
 * send" and are buttons; asleep ones say why not. Tapping one sends; its face then shows the
 * progress and "Sent". Shared files are opened as soon as a device is chosen, so the share's read
 * grant cannot lapse while the transfer runs; the transfer carries on in the background.
 */
class ShareActivity : ComponentActivity() {
    override fun onStart() {
        super.onStart()
        // Shared from another app while AxiHub was closed: start the hub as opening the app does.
        val app = application as AxiHubApp
        if (app.prefs.hubEnabled) runCatching { HubService.start(this) }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        val shared = Shared.from(intent)
        val direct = intent.getStringExtra(Intent.EXTRA_SHORTCUT_ID)?.removePrefix(ShareTargets.PREFIX)
        val app = application as AxiHubApp
        setContent {
            val dark by DebugInbox.darkTheme.collectAsState()
            val choice by DebugInbox.themeChanged.collectAsState()
            val mode = choice ?: app.prefs.theme
            TabletopTheme(darkTheme = dark ?: when (mode) { "light" -> false; "dark" -> true; else -> isSystemInDarkTheme() }) {
                SystemBarIcons(lightIcons = true)
                ShareSheet(shared, direct, onClose = { finish() })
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

private sealed interface Step {
    data object Pick : Step
    data class Sending(val deviceId: String, val since: Long) : Step
    data class Sent(val deviceId: String) : Step
}

@Composable
internal fun ShareSheet(shared: Shared, direct: String?, onClose: () -> Unit, initial: Pair<String, String>? = null) {
    val context = LocalContext.current
    val app = context.applicationContext as AxiHubApp
    val real by app.controller.state.collectAsState()
    val sync by app.sync.state.collectAsState()
    val selfType = real.self?.deviceType ?: HubService.deviceType(context)
    val hub = if (sync.demo) Demo.hub(real, selfType) else real
    val scope = rememberCoroutineScope()
    val c = Tt.colors
    val url = shared.text?.let { Links.asUrl(it) }
    var textAs by remember { mutableStateOf(if (url != null) TextAs.LINK else TextAs.CLIPBOARD) }
    var summary by remember { mutableStateOf(if (shared.isFiles) "${shared.uris.size} ${if (shared.uris.size == 1) "file" else "files"}" else "") }
    var thumb by remember { mutableStateOf<ImageBitmap?>(null) }
    // [initial] ("sending" or "sent", and a device id) only for the screen renders.
    var step by remember {
        mutableStateOf<Step>(
            when (initial?.first) {
                "sending" -> Step.Sending(initial.second, System.currentTimeMillis() - 60_000)
                "sent" -> Step.Sent(initial.second)
                else -> Step.Pick
            },
        )
    }
    val snack = remember { SnackState() }
    LaunchedEffect(shared) {
        if (shared.isFiles) {
            summary = withContext(Dispatchers.IO) { describeFiles(context, shared.uris) }
            thumb = withContext(Dispatchers.IO) { thumbnail(context, shared.uris.first()) }
        }
    }
    val capability = when {
        shared.isFiles -> Caps.FILES
        textAs == TextAs.CLIPBOARD -> Caps.CLIPBOARD
        else -> Caps.LINK
    }
    val wide = androidx.compose.ui.platform.LocalConfiguration.current.screenWidthDp >= 840

    fun send(d: PairedDevice) {
        when {
            shared.isFiles -> scope.launch {
                val items = withContext(Dispatchers.IO) { shared.uris.mapNotNull { app.transferIo.register(it) } }
                if (items.isEmpty()) {
                    snack.show("AxiHub could not open what was shared")
                } else {
                    step = Step.Sending(d.id, System.currentTimeMillis() - 2_000)
                    app.sync.sendContent(d.id, items, onFailed = { items.forEach { app.transferIo.close(it.id) }; step = Step.Pick })
                }
            }
            textAs == TextAs.CLIPBOARD -> {
                val t = shared.text.orEmpty()
                app.sync.sendClipboard(d.id, ClipboardContent(ClipboardKind.TEXT, "text/plain", t, null, t.toByteArray().size.toULong(), "", System.currentTimeMillis().toULong()), false, "share")
                step = Step.Sent(d.id)
            }
            else -> {
                app.sync.sendLink(d.id, shared.text.orEmpty())
                step = Step.Sent(d.id)
            }
        }
    }

    // A Direct Share shortcut goes straight to sending.
    LaunchedEffect(direct, hub.paired) {
        if (direct != null && step == Step.Pick) hub.paired.firstOrNull { it.id == direct && it.state == ConnectionState.ONLINE }?.let { send(it) }
    }

    val transfer = (step as? Step.Sending)?.let { s ->
        sync.transfers.values.filter { it.peer == s.deviceId && it.direction == TransferDirection.OUTGOING && it.startedAt.toLong() >= s.since }.maxByOrNull { it.startedAt }
    }
    LaunchedEffect(transfer?.state) {
        val s = step
        if (s is Step.Sending && transfer?.state == TransferState.DONE) step = Step.Sent(s.deviceId)
    }
    val failed = transfer?.takeIf { it.state == TransferState.FAILED || it.state == TransferState.DECLINED || it.state == TransferState.CANCELLED }

    Box(Modifier.fillMaxSize()) {
        TtSheet(onDismiss = onClose, title = "Send to a device", wide = wide) {
            Column(Modifier.fillMaxWidth().padding(horizontal = 20.dp)) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    val t = thumb
                    if (t != null) {
                        Image(t, null, contentScale = ContentScale.Crop, modifier = Modifier.size(48.dp).clip(Tt.r11))
                    } else {
                        dev.axihub.ui.components.IconWell(if (shared.isFiles) TtIcons.File else if (url != null) TtIcons.Link else TtIcons.Copy, size = 48.dp)
                    }
                    Spacer(Modifier.width(12.dp))
                    Column(Modifier.weight(1f)) {
                        val target = when (val s = step) {
                            is Step.Sending -> hub.pairedDevice(s.deviceId)?.name
                            is Step.Sent -> hub.pairedDevice(s.deviceId)?.name
                            Step.Pick -> null
                        }
                        Text(
                            when (step) {
                                Step.Pick -> "Send to"
                                is Step.Sending -> if (failed != null) "Not sent to ${target.orEmpty()}" else "Sending to ${target.orEmpty()}"
                                is Step.Sent -> "Sent to ${target.orEmpty()}"
                            },
                            style = Tt.type.head, color = c.ink, maxLines = 1, overflow = TextOverflow.Ellipsis,
                            modifier = Modifier.semantics { heading(); liveRegion = LiveRegionMode.Polite },
                        )
                        Text(
                            when {
                                shared.isFiles -> summary
                                url != null -> url
                                else -> "Text · ${shared.text?.length ?: 0} characters"
                            },
                            style = Tt.type.meta.copy(fontFeatureSettings = "tnum"), color = c.ink2, maxLines = 1, overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
                if (!shared.isFiles && shared.text != null && step == Step.Pick) {
                    Segmented(
                        if (url != null) listOf(TextAs.LINK, TextAs.CLIPBOARD) else listOf(TextAs.CLIPBOARD, TextAs.TEXT),
                        textAs, { it.label }, { textAs = it }, modifier = Modifier.padding(top = 14.dp),
                    )
                    Text(
                        when (textAs) {
                            TextAs.CLIPBOARD -> "Lands on its clipboard, ready to paste."
                            TextAs.LINK -> "Opens there, or waits in a notification."
                            TextAs.TEXT -> "Shows there as a notification you can copy from."
                        },
                        style = Tt.type.meta, color = c.ink2, modifier = Modifier.padding(top = 6.dp),
                    )
                }
            }
            Spacer(Modifier.size(14.dp))
            when {
                shared.uris.isEmpty() && shared.text == null -> Note("Nothing AxiHub can send was shared.")
                !hub.running && !sync.demo -> Note("AxiHub is not running. Open it, then share again.")
                hub.paired.isEmpty() -> Note("No devices on your desk yet. Add one in AxiHub first.")
                else -> {
                    val sendingTo = (step as? Step.Sending)?.deviceId
                    val sentTo = (step as? Step.Sent)?.deviceId
                    val items = hub.paired.sortedBy { if (it.state == ConnectionState.ONLINE) 0 else 1 }.map { d ->
                        val a = Features.availability(sync, hub.self?.capabilities, d, capability)
                        val online = d.state == ConnectionState.ONLINE
                        val can = a == Availability.Ready && online
                        val mode = when {
                            d.id == sentTo -> FaceMode.Sent(FaceLogic.shortFile(if (shared.isFiles) summary.substringBefore(" ·") else "the link"))
                            d.id == sendingTo -> FaceMode.Receiving(transfer?.let { Transfers.fraction(it) } ?: 0f, FaceLogic.shortFile(summary.substringBefore(" ·")))
                            step != Step.Pick -> if (online) FaceMode.Idle else FaceMode.Asleep
                            can -> FaceMode.Drop()
                            else -> FaceMode.Refuse(if (!online) "Asleep" else "Can't receive")
                        }
                        val data = FaceLogic.forPaired(d, sync, System.currentTimeMillis())
                        val spec = Models.select(d.deviceType, d.platform, d.name, null, app.prefs.drawings[d.id] ?: if (sync.demo) Demo.drawings[d.id] else null)
                        BandItem(
                            d.id, spec, data, mode, tag = d.name,
                            onClick = if (step == Step.Pick && can) ({ send(d) }) else null,
                            disabled = step == Step.Pick && !can,
                            label = if (can) "Send to ${d.name}" else "${d.name}: ${if (!online) "asleep" else "can't receive this"}",
                        )
                    }
                    DeskBand(
                        items, height = if (wide) 250.dp else 210.dp, objectHeight = if (wide) 160.dp else 118.dp, horizon = if (wide) 176.dp else 146.dp,
                        pad = 20.dp, gap = if (wide) 40.dp else 18.dp, centerTags = wide,
                    )
                    val line = when (val s = step) {
                        Step.Pick -> "Choose a device on your desk."
                        is Step.Sending -> failed?.let { f -> f.error ?: "The transfer stopped." }
                            ?: transfer?.let { "${Transfers.progressLine(it)} · keep going, it carries on in the background" } ?: "Starting…"
                        is Step.Sent -> {
                            val d = hub.pairedDevice(s.deviceId)
                            if (!shared.isFiles) "It's on ${d?.name ?: "the device"}."
                            else if (d?.platform == Platform.WINDOWS) "Saved in Downloads\\AxiHub on ${d.name}."
                            else "Saved in Downloads/AxiHub on ${d?.name ?: "the device"}."
                        }
                    }
                    Text(
                        line, style = Tt.type.body, color = if (failed != null) c.danger else c.ink2, textAlign = TextAlign.Center,
                        modifier = Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 12.dp).semantics { liveRegion = LiveRegionMode.Polite },
                    )
                    when (step) {
                        Step.Pick -> Unit
                        is Step.Sending -> Row(Modifier.fillMaxWidth().padding(horizontal = 20.dp), horizontalArrangement = Arrangement.Center) {
                            if (failed != null) TtButton("Try again", { step = Step.Pick }, kind = ButtonKind.PRIMARY)
                            else TtButton("Cancel", { transfer?.let { app.sync.cancelTransfer(it.id) }; step = Step.Pick }, onPaper = true)
                        }
                        is Step.Sent -> Row(Modifier.fillMaxWidth().padding(horizontal = 20.dp), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                            TtButton("Send another", { step = Step.Pick }, modifier = Modifier.weight(1f), onPaper = true)
                            TtButton("Done", onClose, kind = ButtonKind.PRIMARY, modifier = Modifier.weight(1f))
                        }
                    }
                }
            }
        }
        SnackHost(snack, wide)
    }
}

@Composable
private fun Note(text: String) {
    Text(text, style = Tt.type.body, color = Tt.colors.ink2, modifier = Modifier.padding(horizontal = 20.dp, vertical = 12.dp))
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

private fun thumbnail(context: android.content.Context, uri: Uri): ImageBitmap? = runCatching {
    val bmp: Bitmap = context.contentResolver.loadThumbnail(uri, Size(144, 144), null)
    bmp.asImageBitmap()
}.getOrNull()
