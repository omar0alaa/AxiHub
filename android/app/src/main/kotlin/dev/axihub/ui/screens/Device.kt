package dev.axihub.ui.screens

import android.content.ClipboardManager
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.axihub.AxiHubApp
import dev.axihub.core.ClipboardKind
import dev.axihub.core.ConnectionState
import dev.axihub.core.DeviceType
import dev.axihub.core.PairedDevice
import dev.axihub.hub.HubState
import dev.axihub.sync.Availability
import dev.axihub.sync.Caps
import dev.axihub.sync.Features
import dev.axihub.sync.Links
import dev.axihub.sync.SyncBusy
import dev.axihub.sync.SyncState
import dev.axihub.sync.Transfers
import dev.axihub.ui.Env
import dev.axihub.ui.LocalEnv
import dev.axihub.ui.LocalForm
import dev.axihub.ui.LocalSentFlashes
import dev.axihub.ui.SystemBarIcons
import dev.axihub.ui.copied
import dev.axihub.ui.faceOf
import dev.axihub.ui.online
import dev.axihub.ui.openTransfer
import dev.axihub.ui.rememberNow
import dev.axihub.ui.rememberObjectMotion
import dev.axihub.ui.rise
import dev.axihub.ui.sharedDevice
import dev.axihub.ui.components.ActionTile
import dev.axihub.ui.components.ButtonKind
import dev.axihub.ui.components.ButtonSize
import dev.axihub.ui.components.ClipSlip
import dev.axihub.ui.components.dropIn
import androidx.compose.animation.animateContentSize
import dev.axihub.ui.components.DotKind
import dev.axihub.ui.components.ListRow
import dev.axihub.ui.components.NotificationCard
import dev.axihub.ui.components.Paper
import dev.axihub.ui.components.PaperList
import dev.axihub.ui.components.SectionHeading
import dev.axihub.ui.components.StateDot
import dev.axihub.ui.components.StateNote
import dev.axihub.ui.components.TransferRow
import dev.axihub.ui.components.TtAppBar
import dev.axihub.ui.components.TtButton
import dev.axihub.ui.components.TtDialog
import dev.axihub.ui.components.TtIconButton
import dev.axihub.ui.components.TtTextField
import dev.axihub.ui.device.DeviceObject
import dev.axihub.ui.device.Face
import dev.axihub.ui.device.FaceData
import dev.axihub.ui.device.FaceLogic
import dev.axihub.ui.device.FaceMode
import dev.axihub.ui.device.Kind
import dev.axihub.ui.device.ModelSpec
import dev.axihub.ui.device.Models
import dev.axihub.ui.format.Format
import dev.axihub.ui.format.Words
import dev.axihub.ui.nav.Destination
import dev.axihub.ui.theme.Tt
import dev.axihub.ui.theme.TtIcons
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.snap
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.graphicsLayer
import dev.axihub.sync.Paper
import dev.axihub.sync.PhoneState
import dev.axihub.ui.components.PaperSwitcher
import dev.axihub.ui.theme.LocalReducedMotion
import dev.axihub.ui.theme.Springs

/**
 * A device page (spec/android.md 4.3, spec/phase3.md 1): the device picked up and drawn large on
 * a slice of desk, its name and state, the action tiles (with "See its screen" for a device whose
 * screen can be asked for), then what is new on it (unread texts, missed calls, what plays), its
 * notifications (when it is a source), the clipboard both ways, the files with it, its status.
 *
 * On the tablet its papers lie beside it (Messages, Calls, Files: the switcher in the app bar);
 * with a paper open the device's pane narrows to 320 dp and keeps the now-playing strip. On the
 * phone a paper is its own pushed page ([Destination.Device] with that paper).
 */
@Composable
fun DeviceScreen(d: PairedDevice, hub: HubState, ss: SyncState, ps: PhoneState, dest: Destination.Device) {
    val form = LocalForm.current
    val features = remember(ss, hub.self?.capabilities, d) { Features.forDevice(ss, hub.self?.capabilities, d) }
    val papers = Features.papers(features)
    if (form.tablet) {
        TabletDevice(d, hub, ss, ps, dest, features, papers)
    } else {
        when (val p = Paper.of(dest.paper).takeIf { it in papers } ?: Paper.OVERVIEW) {
            Paper.OVERVIEW -> PhoneDevice(d, hub, ss, ps, features)
            else -> PhonePaper(d, hub, ss, ps, p, dest.thread)
        }
    }
}

@Composable
private fun TabletDevice(d: PairedDevice, hub: HubState, ss: SyncState, ps: PhoneState, dest: Destination.Device, features: Map<String, Availability>, papers: List<Paper>) {
    val env = LocalEnv.current
    val c = Tt.colors
    val now = rememberNow()
    val (data, mode) = faceOf(d, hub, ss, now)
    val sendFiles = rememberSendFiles(d)
    var linkOpen by rememberSaveable { mutableStateOf(false) }
    var paper by rememberSaveable(d.id) { mutableStateOf(Paper.of(dest.paper)) }
    var thread by rememberSaveable(d.id) { mutableStateOf(dest.thread) }
    LaunchedEffect(dest) { paper = Paper.of(dest.paper); thread = dest.thread }
    val shown = paper.takeIf { it in papers } ?: Paper.OVERVIEW
    LaunchedEffect(shown) { if (shown == Paper.CALLS) env.phone.callsSeen(d.id) }
    val reduced = LocalReducedMotion.current
    val pane by animateDpAsState(if (shown == Paper.OVERVIEW) 440.dp else 320.dp, if (reduced) snap() else Springs.smooth(), label = "pane")
    SystemBarIcons(lightIcons = c.isDark)

    Column(Modifier.fillMaxSize().background(c.wall)) {
        Box(Modifier.fillMaxWidth()) {
            TtAppBar(onBack = env.back, background = c.wall, actions = { MoreButton(d) })
            if (papers.size > 1) {
                PaperSwitcher(
                    papers, shown, label = { it.label },
                    count = { p ->
                        when (p) {
                            Paper.MESSAGES -> ps.unreadCount(d.id)
                            Paper.CALLS -> if (shown == Paper.CALLS) 0 else ps.missedUnseen(d.id).size
                            else -> 0
                        }
                    },
                    onSelect = { paper = it; if (it != Paper.MESSAGES) thread = null },
                    modifier = Modifier.align(Alignment.Center).windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Top)),
                )
            }
        }
        Row(Modifier.fillMaxSize()) {
            Column(Modifier.width(pane).fillMaxHeight().background(c.desk).verticalScroll(rememberScrollState())) {
                if (shown == Paper.OVERVIEW) {
                    Hero(d, env.model(d), data, mode, hub, ss, now, maxW = 360.dp, maxH = 380.dp, objectsTop = 16.dp)
                    Column(Modifier.padding(horizontal = 32.dp)) {
                        AsleepNote(d, now)
                        Box(Modifier.padding(top = 20.dp).rise(1)) { Tiles(d, hub, ss, features, sendFiles, onLink = { linkOpen = true }) }
                        Box(Modifier.rise(4)) { StatusSection(d, now, env) }
                        BottomSpace()
                    }
                } else {
                    val landscape = d.deviceType != DeviceType.PHONE
                    Hero(d, env.model(d), data, mode, hub, ss, now, maxW = 240.dp, maxH = if (landscape) 170.dp else 380.dp, objectsTop = 16.dp)
                    Column(Modifier.padding(horizontal = 24.dp, vertical = 16.dp)) {
                        NowPlayingStrip(d, ps)
                    }
                }
            }
            if (shown == Paper.OVERVIEW) {
                Column(Modifier.weight(1f).fillMaxHeight().verticalScroll(rememberScrollState()).padding(horizontal = 32.dp)) {
                    Box(Modifier.rise(2)) { MessagesCard(d, hub, ss, ps, onOpen = { t -> thread = t; paper = Paper.MESSAGES }) }
                    Box(Modifier.rise(2)) { MissedCallsCard(d, hub, ss, ps, onAll = { paper = Paper.CALLS }) }
                    Box(Modifier.rise(3)) { PlayingSection(d, hub, ss, ps) }
                    if (isSource(features)) Box(Modifier.rise(3)) { NotificationsSection(d, hub, ss) }
                    Box(Modifier.rise(4)) { ClipboardSection(d, hub, ss, ps, features) }
                    Box(Modifier.rise(4)) { FilesSection(d, hub, ss) }
                    BottomSpace()
                }
            } else {
                Box(
                    Modifier.weight(1f).fillMaxHeight()
                        .padding(end = 32.dp, bottom = 16.dp)
                        .windowInsetsPadding(WindowInsets.navigationBars)
                        .paperRise(shown)
                        // Calls lie on the desk as cards (the log by day, the dial pad); the others are one sheet.
                        .then(if (shown == Paper.CALLS) Modifier else Modifier.clip(Tt.r18).background(c.paper)),
                ) {
                    when (shown) {
                        Paper.MESSAGES -> MessagesPaper(d, hub, ss, ps, thread, onThread = { thread = it })
                        Paper.CALLS -> CallsPaper(d, hub, ss, ps, onText = { t -> thread = t; paper = Paper.MESSAGES })
                        Paper.FILES -> FilesPaper(d, hub, ss, ps)
                        Paper.OVERVIEW -> Unit
                    }
                }
            }
        }
    }
    if (linkOpen) SendLinkDialog(d, onClose = { linkOpen = false })
}

/** Switching papers: the paper rises 12 dp into place (smooth); reduced motion only fades. */
@Composable
private fun Modifier.paperRise(key: Paper): Modifier {
    val reduced = LocalReducedMotion.current
    val v = remember(key) { Animatable(if (reduced) 1f else 0f) }
    LaunchedEffect(key) { if (!reduced) v.animateTo(1f, Springs.smooth()) }
    return graphicsLayer { translationY = (1f - v.value) * 12.dp.toPx(); alpha = v.value.coerceIn(0f, 1f) }
}

@Composable
private fun PhoneDevice(d: PairedDevice, hub: HubState, ss: SyncState, ps: PhoneState, features: Map<String, Availability>) {
    val env = LocalEnv.current
    val c = Tt.colors
    val now = rememberNow()
    val (data, mode) = faceOf(d, hub, ss, now)
    val sendFiles = rememberSendFiles(d)
    var linkOpen by rememberSaveable { mutableStateOf(false) }
    SystemBarIcons(lightIcons = c.isDark)
    val scroll = rememberScrollState()
    val maxH = if (d.deviceType == DeviceType.PHONE) 330.dp else 230.dp
    val pastHero = scroll.value > with(androidx.compose.ui.platform.LocalDensity.current) { (maxH + 60.dp).toPx() }
    Column(Modifier.fillMaxSize().background(c.desk)) {
        TtAppBar(
            title = d.name, showTitle = pastHero, onBack = env.back, background = if (scroll.value > 4) c.desk else c.wall,
            actions = { MoreButton(d) },
        )
        Column(Modifier.fillMaxSize().verticalScroll(scroll)) {
            Hero(d, env.model(d), data, mode, hub, ss, now, maxW = 360.dp, maxH = maxH, objectsTop = 16.dp)
            Column(Modifier.gutter()) {
                AsleepNote(d, now)
                Box(Modifier.padding(top = 20.dp).rise(1)) { Tiles(d, hub, ss, features, sendFiles, onLink = { linkOpen = true }) }
                Box(Modifier.rise(2)) { PlayingSection(d, hub, ss, ps) }
                Box(Modifier.rise(2)) { PhonePapersRows(d, ps, features) }
                if (isSource(features)) Box(Modifier.rise(3)) { NotificationsSection(d, hub, ss) }
                Box(Modifier.rise(3)) { ClipboardSection(d, hub, ss, ps, features) }
                Box(Modifier.rise(4)) { FilesSection(d, hub, ss) }
                Box(Modifier.rise(5)) { StatusSection(d, now, env) }
                BottomSpace()
            }
        }
    }
    if (linkOpen) SendLinkDialog(d, onClose = { linkOpen = false })
}

/**
 * On the phone, the device's papers are rows that open their own pages (spec/phase3.md 5.9):
 * "Files on Study PC · Browse its folders", and for another phone its messages and calls.
 */
@Composable
private fun PhonePapersRows(d: PairedDevice, ps: PhoneState, features: Map<String, Availability>) {
    val env = LocalEnv.current
    val rows = mutableListOf<@Composable () -> Unit>()
    if (Features.shows(features, Caps.SMS)) rows += {
        val n = ps.unreadCount(d.id)
        ListRow("Messages on ${d.name}", if (n > 0) "$n unread" else "Its conversations", icon = TtIcons.Message, onClick = { env.open(Destination.Device(d.id, Paper.MESSAGES.code)) })
    }
    if (Features.shows(features, Caps.CALLS)) rows += {
        val n = ps.missedUnseen(d.id).size
        ListRow("Calls on ${d.name}", if (n > 0) "$n missed" else "Call history and the dial pad", icon = TtIcons.Phone, onClick = { env.open(Destination.Device(d.id, Paper.CALLS.code)) })
    }
    if (features[Caps.STORAGE] == Availability.Ready) rows += {
        ListRow("Files on ${d.name}", "Browse its folders", icon = TtIcons.Folder, onClick = { env.open(Destination.Device(d.id, Paper.FILES.code)) })
    }
    if (rows.isNotEmpty()) PaperList(Modifier.padding(top = 28.dp), rows = rows)
}

/** A paper as its own page on the phone: Messages, Calls or Files of [d]. */
@Composable
private fun PhonePaper(d: PairedDevice, hub: HubState, ss: SyncState, ps: PhoneState, paper: Paper, thread: String?) {
    val env = LocalEnv.current
    val c = Tt.colors
    var openThread by rememberSaveable(d.id) { mutableStateOf(thread) }
    LaunchedEffect(paper) { if (paper == Paper.CALLS) env.phone.callsSeen(d.id) }
    SystemBarIcons(lightIcons = c.isDark)
    // In a conversation, system back returns to the list first.
    androidx.activity.compose.BackHandler(enabled = paper == Paper.MESSAGES && openThread != null) { openThread = null }
    val ground = if (paper == Paper.MESSAGES) c.paper else c.desk
    Column(Modifier.fillMaxSize().background(ground)) {
        if (!(paper == Paper.MESSAGES && openThread != null)) {
            TtAppBar(
                title = when (paper) {
                    Paper.MESSAGES -> "Messages on ${d.name}"
                    Paper.CALLS -> "Calls on ${d.name}"
                    else -> "Files on ${d.name}"
                },
                h1 = true, onBack = env.back, background = ground,
            )
        }
        Box(Modifier.weight(1f).fillMaxWidth()) {
            when (paper) {
                Paper.MESSAGES -> MessagesPaper(d, hub, ss, ps, openThread, onThread = { openThread = it }, onePane = true)
                Paper.CALLS -> CallsPaper(d, hub, ss, ps, onText = { t -> openThread = t; env.replace(Destination.Device(d.id, Paper.MESSAGES.code, t)) })
                else -> FilesPaper(d, hub, ss, ps)
            }
        }
    }
}

@Composable
private fun AsleepNote(d: PairedDevice, now: Long) {
    val env = LocalEnv.current
    if (d.state == ConnectionState.OFFLINE) {
        StateNote(
            TtIcons.Moon, "${d.name} is asleep" + (d.lastSeen?.let { " since ${FaceLogic.since(it.toLong(), now)}." } ?: "."),
            "Sending needs it awake; it reconnects by itself when it wakes. What you see here is this ${env.selfKind}'s copy.",
            Modifier.padding(top = 16.dp),
        )
    }
}

private fun usable(a: Availability?) = a == Availability.Ready || a == Availability.Off

private fun isSource(features: Map<String, Availability>) = usable(features[Caps.NOTIFICATIONS])

@Composable
private fun MoreButton(d: PairedDevice) {
    val env = LocalEnv.current
    TtIconButton(TtIcons.More, "More about ${d.name}: details, what it shares, unpair", { env.open(Destination.Details(d.id)) })
}

/**
 * The device, large, standing on a slice of desk with the wall running up behind it, and its
 * placard: the name as the page's h1 and the state line.
 */
@Composable
fun Hero(
    d: PairedDevice?,
    spec: ModelSpec,
    data: FaceData,
    mode: FaceMode,
    hub: HubState,
    ss: SyncState,
    now: Long,
    maxW: Dp,
    maxH: Dp,
    objectsTop: Dp,
    name: String = d?.name ?: "",
    state: String? = d?.let { Words.stateLine(it, now) },
    dot: DotKind? = d?.let { if (it.state == ConnectionState.ONLINE) DotKind.LIVE else if (it.state == ConnectionState.CONNECTING) DotKind.CONNECTING else DotKind.OFF },
    sharedKey: String? = d?.id,
) {
    val c = Tt.colors
    val g = remember(spec, maxW, maxH) { Models.fit(spec, maxW.value, maxH.value) }
    // It rocks while it rings: rung from here, or its own line ringing (a call).
    val ringing = d != null && (ss.ringingOut.containsKey(d.id) || mode is FaceMode.Call)
    val motion = rememberObjectMotion(d?.id ?: "self", ringing, d != null && LocalSentFlashes.current.containsKey(d.id))
    val label = if (d != null) "$name, ${state.orEmpty()}. ${FaceLogic.describe(data, mode)}" else "$name. ${FaceLogic.describe(data, mode)}"
    Column(Modifier.fillMaxWidth()) {
        Box(Modifier.fillMaxWidth().height(objectsTop + g.h.dp + 8.dp)) {
            // The wall behind, the desk the device stands on, its lip of light.
            Canvas(Modifier.matchParentSize()) {
                val deskTop = (objectsTop + g.h.dp - 8.dp).toPx()
                drawRect(c.wall)
                drawRect(c.desk, Offset(0f, deskTop), Size(size.width, size.height - deskTop))
                drawRect(c.deskLip, Offset(0f, deskTop), Size(size.width, 1.dp.toPx()))
            }
            Box(
                Modifier.align(Alignment.BottomCenter).padding(bottom = 8.dp).size(g.w.dp, g.h.dp)
                    .semantics { contentDescription = label },
            ) {
                DeviceObject(
                    spec, (if (sharedKey != null) Modifier.sharedDevice(sharedKey) else Modifier).size(g.w.dp, g.h.dp).clearAndSetSemantics { },
                    asleep = mode == FaceMode.Asleep, lift = { motion.lift.value }, rock = { motion.rock.value },
                ) { glass -> Face(data, mode, glass) }
            }
        }
        Column(
            Modifier.fillMaxWidth().background(c.desk).padding(top = 14.dp, start = 16.dp, end = 16.dp, bottom = 4.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Text(name, style = Tt.type.head, color = c.ink, textAlign = TextAlign.Center, maxLines = 2, overflow = TextOverflow.Ellipsis, modifier = Modifier.semantics { heading() })
            if (state != null) {
                Row(Modifier.padding(top = 3.dp), verticalAlignment = Alignment.CenterVertically) {
                    if (dot != null) { StateDot(dot); Spacer(Modifier.width(6.dp)) }
                    Text(state, style = Tt.type.body, color = c.ink2, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
            }
        }
    }
}

/** The four action tiles: send a file, send the clipboard, send a link, ring. */
@Composable
private fun Tiles(d: PairedDevice, hub: HubState, ss: SyncState, features: Map<String, Availability>, sendFiles: () -> Unit, onLink: () -> Unit) {
    val env = LocalEnv.current
    val context = LocalContext.current
    val app = context.applicationContext as AxiHubApp
    val online = d.online(hub, ss)
    val asleep = d.state == ConnectionState.OFFLINE
    val ringing = ss.ringingOut.containsKey(d.id)
    fun caption(cap: String, ready: String): String = when {
        features[cap] != Availability.Ready -> when (val a = features[cap]) {
            Availability.Off -> "Switched off"
            is Availability.NoPeer -> if (a.known) "Not offered" else "Not known yet"
            else -> "Not available"
        }
        asleep -> "Needs it awake"
        !online -> "Connecting"
        else -> ready
    }
    fun ok(cap: String) = features[cap] == Availability.Ready && online
    val selfClip = ss.lastClipboard?.takeIf { it.origin.isEmpty() || it.origin == hub.self?.id }
    val clipCaption = selfClip?.let { FaceLogic.clip(it).short } ?: clipboardHint(context)
    Column(verticalArrangement = Arrangement.spacedBy(10.dp), modifier = Modifier.semantics { contentDescription = "Actions" }) {
        // Its screen, when it lets devices ask (spec/phase3.md 6.7): a wide tile above the four.
        if (features[Caps.SCREEN] == Availability.Ready) {
            ActionTile(
                TtIcons.Screen, "See its screen",
                if (online) "${d.name} asks you to allow it. Touch only." else caption(Caps.SCREEN, ""),
                { env.open(Destination.Screen(d.id)) }, Modifier.fillMaxWidth(), enabled = online,
            )
        }
        Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            ActionTile(TtIcons.Send, "Send a file", caption(Caps.FILES, "Any file"), sendFiles, Modifier.weight(1f), enabled = ok(Caps.FILES), busy = ss.isBusy(SyncBusy.sendFiles(d.id)))
            ActionTile(
                TtIcons.Clip, "Send clipboard", caption(Caps.CLIPBOARD, clipCaption),
                {
                    // On screen, so the clipboard may be read.
                    val read = app.platform.clipboard.read((ss.clipboardSettings?.maxImageBytes ?: (10uL * 1024u * 1024u)).toLong())
                    if (read == null) env.snack.show("The clipboard is empty") else env.sync.sendClipboard(d.id, read.content, read.sensitive, via = "device page")
                },
                Modifier.weight(1f), enabled = ok(Caps.CLIPBOARD), busy = ss.isBusy(SyncBusy.sendClipboard(d.id)),
            )
        }
        Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            ActionTile(TtIcons.Link, "Send a link", caption(Caps.LINK, "Opens there"), onLink, Modifier.weight(1f), enabled = ok(Caps.LINK))
            ActionTile(
                if (ringing) TtIcons.BellOff else TtIcons.Bell,
                if (ringing) "Stop ringing" else "Ring",
                if (ringing) "Ringing now" else caption(Caps.RING, "Even on silent"),
                {
                    if (ringing) env.sync.stopRing(d.id) else {
                        env.sync.ring(d.id)
                        env.snack.show("Ringing ${d.name}", "Stop") { env.sync.stopRing(d.id) }
                    }
                },
                Modifier.weight(1f), enabled = ringing || ok(Caps.RING), inverted = ringing, busy = ss.isBusy(SyncBusy.ring(d.id)),
            )
        }
    }
}

/** What is on this device's clipboard, from its description only (reading it would show Android's "pasted" notice). */
private fun clipboardHint(context: android.content.Context): String {
    val cm = context.getSystemService(ClipboardManager::class.java) ?: return "What you copied"
    val desc = runCatching { cm.primaryClipDescription }.getOrNull() ?: return "Nothing copied yet"
    return when {
        desc.hasMimeType("image/*") -> "An image"
        desc.hasMimeType("text/uri-list") -> "A link"
        else -> "What you copied"
    }
}

/** Its notifications now: the cards with reply, copy code and dismiss, and the history link. */
@Composable
private fun NotificationsSection(d: PairedDevice, hub: HubState, ss: SyncState) {
    val env = LocalEnv.current
    val context = LocalContext.current
    val active = dev.axihub.ui.LocalPhone.current.shownNotifications(d.id, ss.activeFor(d.id))
    // Those showing when the page opened sit still; later arrivals drop in.
    val seen = remember(d.id) { active.map { it.key }.toSet() }
    val asleep = d.state == ConnectionState.OFFLINE
    val off = Features.availability(ss, hub.self?.capabilities, d, Caps.NOTIFICATIONS) == Availability.Off
    Column(Modifier.padding(top = 28.dp)) {
        SectionHeading(
            "Notifications",
            meta = when {
                off -> "Switched off"
                asleep -> "This ${env.selfKind}'s copy"
                else -> "${active.size} on the ${Words.kindWord(d.deviceType)} now"
            },
            trailing = { TtButton("History", { env.open(Destination.History(d.id)) }, kind = ButtonKind.QUIET, size = ButtonSize.SMALL, icon = TtIcons.Clock) },
        )
        when {
            off -> Paper { Text("You switched notifications off for ${d.name}. Its history from before is kept.", style = Tt.type.body, color = Tt.colors.ink2) }
            active.isEmpty() -> Paper { Text("Nothing new.", style = Tt.type.body, color = Tt.colors.ink2) }
            else -> Column(
                verticalArrangement = Arrangement.spacedBy(10.dp),
                modifier = Modifier.animateContentSize(animationSpec = if (dev.axihub.ui.theme.LocalReducedMotion.current) androidx.compose.animation.core.snap() else dev.axihub.ui.theme.Springs.smooth()),
            ) {
                for (n in active) {
                    androidx.compose.runtime.key(n.key) {
                        NotificationCard(
                            n, d.name, env.sync, ss, online = d.online(hub, ss), onCopy = { code -> env.copied(context, "Code", code, "Code") },
                            modifier = if (n.key in seen) Modifier else Modifier.dropIn(),
                        )
                    }
                }
            }
        }
    }
}

/** The clipboard both ways: what was copied on it (Copy here), and here (Send). */
@Composable
private fun ClipboardSection(d: PairedDevice, hub: HubState, ss: SyncState, ps: PhoneState, features: Map<String, Availability>) {
    val env = LocalEnv.current
    val context = LocalContext.current
    val app = context.applicationContext as AxiHubApp
    val selfId = hub.self?.id
    val last = ss.lastClipboard
    // The last thing copied with this device, either way, from the core (spec/phase3.md 7.5).
    val record = ps.lastClip[d.id]
    val theirs = record?.takeIf { it.direction == dev.axihub.core.ClipboardDirection.RECEIVED }?.content ?: last?.takeIf { it.origin == d.id }
    val mine = last?.takeIf { it.origin.isEmpty() || it.origin == selfId }
    val online = d.online(hub, ss)
    val ready = features[Caps.CLIPBOARD] == Availability.Ready
    var copiedHere by remember(theirs?.time) { mutableStateOf(false) }
    Column(Modifier.padding(top = 28.dp)) {
        SectionHeading("Clipboard", meta = if (ss.automaticClipboard) "Copies sync by themselves" else null)
        if (features[Caps.CLIPBOARD] == Availability.Off) {
            Paper { Text("You switched the clipboard off for ${d.name}.", style = Tt.type.body, color = Tt.colors.ink2) }
            return@Column
        }
        Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
            if (theirs != null) {
                val text = if (theirs.kind == ClipboardKind.TEXT) theirs.text.orEmpty() else "Image · ${Transfers.size(theirs.size.toLong())}"
                ClipSlip(
                    (if (record != null) "Last copied with ${d.name} · from it, " else "Copied on ${d.name} · ") + Format.hm(theirs.time.toLong()), FaceLogic.short(text, 200), Links.asUrl(text) != null,
                    "Copy here", TtIcons.Copy,
                    {
                        if (theirs.kind == ClipboardKind.TEXT) {
                            env.copied(context, "Copied on ${d.name}", theirs.text.orEmpty(), "Text")
                            copiedHere = true
                        } else env.snack.show("Images from ${d.name} land on this clipboard by themselves")
                    },
                    done = copiedHere, doneText = "Copied",
                )
            }
            if (mine != null) {
                val text = if (mine.kind == ClipboardKind.TEXT) mine.text.orEmpty() else "Image · ${Transfers.size(mine.size.toLong())}"
                ClipSlip(
                    "Copied on ${env.selfWord.lowercase()} · ${Format.hm(mine.time.toLong())}", FaceLogic.short(text, 200), Links.asUrl(text) != null,
                    "Send", TtIcons.Send, { env.sync.sendClipboard(d.id, mine, false, via = "device page") },
                    enabled = online && ready,
                )
            } else {
                ClipSlip(
                    "On ${env.selfWord.lowercase()}", "What you copy here", false, "Send", TtIcons.Send,
                    {
                        val read = app.platform.clipboard.read((ss.clipboardSettings?.maxImageBytes ?: (10uL * 1024u * 1024u)).toLong())
                        if (read == null) env.snack.show("The clipboard is empty") else env.sync.sendClipboard(d.id, read.content, read.sensitive, via = "device page")
                    },
                    enabled = online && ready,
                )
            }
        }
        if (!ss.automaticClipboard) {
            MetaNote("Copies from ${d.name} arrive here by themselves. Yours go when you tap Send, use the AxiHub tile in Quick Settings, or share text to AxiHub.")
        }
    }
}

/** The transfers with this device: the last three, and all of them on the Transfers page. */
@Composable
private fun FilesSection(d: PairedDevice, hub: HubState, ss: SyncState) {
    val env = LocalEnv.current
    val context = LocalContext.current
    val list = Transfers.ordered(ss.transfersWith(d.id)).take(3)
    Column(Modifier.padding(top = 28.dp)) {
        SectionHeading(
            "Files", meta = "Saved to Downloads/AxiHub",
            trailing = { TtButton("All", { env.open(Destination.Transfers) }, kind = ButtonKind.QUIET, size = ButtonSize.SMALL) },
        )
        if (list.isEmpty()) {
            Paper { Text("Nothing sent or received yet.", style = Tt.type.body, color = Tt.colors.ink2) }
        } else {
            PaperList(rows = list.map { t -> { TransferRow(t, d.name, env.sync, ss, onOpen = { openTransfer(context, it) { m -> env.snack.show(m) } }) } })
        }
    }
}

/** Battery, connection, and what it is. */
@Composable
private fun StatusSection(d: PairedDevice, now: Long, env: Env) {
    val asleep = d.state == ConnectionState.OFFLINE
    val battery = Words.battery(d)
    val spec = env.model(d)
    Column(Modifier.padding(top = 28.dp)) {
        SectionHeading("Status")
        val rows = mutableListOf<@Composable () -> Unit>()
        if (battery != null) rows += {
            ListRow(
                if (asleep) "$battery% when last seen" else "$battery%" + if (d.status?.charging == true) ", charging" else "",
                "Battery", icon = TtIcons.Battery,
            )
        }
        rows += { ListRow(Words.connection(d, now), "Connection", icon = if (d.state == ConnectionState.OFFLINE) TtIcons.Moon else TtIcons.Wifi) }
        rows += {
            // The model as the device reports it (docs/10 model), else what it is drawn as.
            ListRow(Words.what(d, if (spec.generic) Format.deviceType(d.deviceType) else spec.name), "Device", icon = TtIcons.Info)
        }
        PaperList(rows = rows)
    }
}

/** Opens the system file picker and sends what was chosen to [d]. */
@Composable
fun rememberSendFiles(d: PairedDevice): () -> Unit {
    val env = LocalEnv.current
    val context = LocalContext.current
    val app = context.applicationContext as AxiHubApp
    val scope = rememberCoroutineScope()
    val launcher = rememberLauncherForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) { uris ->
        if (uris.isEmpty()) return@rememberLauncherForActivityResult
        scope.launch {
            // Opened now, while the picker's read grant is certainly valid.
            val items = withContext(Dispatchers.IO) { uris.mapNotNull { app.transferIo.register(it) } }
            if (items.isEmpty()) {
                env.snack.show("AxiHub could not open the chosen files")
                return@launch
            }
            env.sync.sendContent(d.id, items, onFailed = { items.forEach { app.transferIo.close(it.id) } })
        }
    }
    return { launcher.launch(arrayOf("*/*")) }
}

@Composable
private fun SendLinkDialog(d: PairedDevice, onClose: () -> Unit) {
    val env = LocalEnv.current
    var text by rememberSaveable { mutableStateOf("") }
    TtDialog(onDismiss = onClose, title = "Send a link to ${d.name}") {
        Text("Send a link to ${d.name}", style = Tt.type.head, color = Tt.colors.ink)
        Text("It opens there, or waits in a notification. Short text arrives as a notification you can copy from.", style = Tt.type.body, color = Tt.colors.ink2, modifier = Modifier.padding(top = 10.dp))
        TtTextField(
            text, { text = it }, "Link or text", Modifier.padding(top = 16.dp), placeholder = "https://", singleLine = false, minLines = 2,
            keyboardType = KeyboardType.Uri, autoCorrect = false, onPaper = true,
        )
        Row(Modifier.fillMaxWidth().padding(top = 24.dp), horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.End)) {
            TtButton("Cancel", onClose, kind = ButtonKind.QUIET)
            TtButton("Send", { env.sync.sendLink(d.id, text); onClose() }, kind = ButtonKind.PRIMARY, icon = TtIcons.Send, enabled = text.isNotBlank())
        }
    }
}
