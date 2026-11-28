package dev.axihub.ui.screens

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.axihub.AxiHubApp
import dev.axihub.core.ClipboardKind
import dev.axihub.core.ConnectionState
import dev.axihub.core.DeviceType
import dev.axihub.core.PairedDevice
import dev.axihub.core.TransferDirection
import dev.axihub.core.TransferState
import dev.axihub.hub.HubPhase
import dev.axihub.hub.HubService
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
import dev.axihub.ui.PickSource
import dev.axihub.ui.SystemBarIcons
import dev.axihub.ui.copied
import dev.axihub.ui.faceOf
import dev.axihub.ui.online
import dev.axihub.ui.openTransfer
import dev.axihub.ui.rememberNow
import dev.axihub.ui.rememberObjectMotion
import dev.axihub.ui.sharedDevice
import dev.axihub.ui.components.ButtonKind
import dev.axihub.ui.components.ButtonSize
import dev.axihub.ui.components.DotKind
import dev.axihub.ui.components.IconWell
import dev.axihub.ui.components.LargeTitle
import dev.axihub.ui.components.NotificationCard
import dev.axihub.ui.components.Paper
import dev.axihub.ui.components.PaperList
import dev.axihub.ui.components.RowText
import dev.axihub.ui.components.SectionHeading
import dev.axihub.ui.components.StateDot
import dev.axihub.ui.components.StateNote
import dev.axihub.ui.components.TtAppBar
import dev.axihub.ui.components.TtButton
import dev.axihub.ui.components.TtIconButton
import dev.axihub.ui.components.pressScale
import dev.axihub.ui.device.BandItem
import dev.axihub.ui.device.DeskBand
import dev.axihub.ui.device.DeviceObject
import dev.axihub.ui.device.Face
import dev.axihub.ui.device.FaceLogic
import dev.axihub.ui.device.FaceMode
import dev.axihub.ui.device.Footprint
import dev.axihub.ui.device.Models
import dev.axihub.ui.device.bandTagsHidden
import dev.axihub.ui.format.Words
import dev.axihub.ui.nav.Destination
import dev.axihub.ui.theme.Tt
import dev.axihub.ui.theme.TtIcons

/** Desk order (spec/android.md 3): this device, the computers, the other phones and tablets, then the asleep ones. */
fun deskOrder(devices: List<PairedDevice>): List<PairedDevice> = devices.sortedWith(
    compareBy<PairedDevice> { if (it.state == ConnectionState.OFFLINE) 1 else 0 }
        .thenBy { if (it.deviceType == DeviceType.DESKTOP || it.deviceType == DeviceType.LAPTOP) 0 else 1 },
)

/** The devices standing on the home desk band, this device first, then the footprint. */
@Composable
fun homeBand(hub: HubState, ss: SyncState, env: Env, now: Long, tablet: Boolean): List<BandItem> {
    val selfId = hub.self?.id
    val selfData = FaceLogic.forSelf(env.selfWord, ss, selfId, hub.self?.status)
    val flashes = LocalSentFlashes.current
    val self = BandItem(
        key = "self", spec = env.selfModel(selfId), data = selfData,
        mode = if (hub.running || ss.demo) FaceMode.Idle else FaceMode.Asleep,
        tag = env.selfWord,
        onClick = { env.open(Destination.ThisDevice) },
        label = "${env.selfWord}: its own page", clickLabel = "Open",
    )
    return listOf(self) + deskOrder(hub.paired).map { d ->
        val (data, mode) = faceOf(d, hub, ss, now)
        // It rocks while it rings: rung from here, or its own line ringing.
        val motion = rememberObjectMotion(d.id, ss.ringingOut.containsKey(d.id) || mode is FaceMode.Call, flashes.containsKey(d.id))
        BandItem(
            key = d.id, spec = env.model(d), data = data, mode = mode,
            tag = d.name, sub = if (tablet) Words.placard(d) else null,
            onClick = { PickSource.set(d.id, "band"); env.open(Destination.Device(d.id)) },
            label = "${d.name}, ${Words.stateLine(d, now)}. ${FaceLogic.describe(data, mode)}",
            clickLabel = "Open",
            objectModifier = Modifier.sharedDevice(d.id, "band"),
            arrive = d.id == Arrivals.justPaired,
            lift = { motion.lift.value }, rock = { motion.rock.value },
        )
    }
}

/**
 * Home: your devices on the desk (spec/android.md 4.2). On the phone a large title, the desk band,
 * then a card per device lying on the desk and "Just now". On the tablet the band runs across the
 * whole width with placards, and two columns under it: the phone's notifications now, and
 * "Just now".
 */
@Composable
fun HomeScreen(hub: HubState, ss: SyncState) {
    val env = LocalEnv.current
    val form = LocalForm.current
    val c = Tt.colors
    val now = rememberNow()
    val scroll = rememberScrollState()
    val s = scroll.scrolled()
    SystemBarIcons(lightIcons = c.isDark)
    // A device just paired drops onto the desk once.
    LaunchedEffect(Arrivals.justPaired) { if (Arrivals.justPaired != null) { kotlinx.coroutines.delay(2_000); Arrivals.justPaired = null } }
    val staying = rememberStayingConnected(hub, env.prefs)

    val sending = ss.transfers.values.firstOrNull { it.state == TransferState.TRANSFERRING && it.direction == TransferDirection.OUTGOING }
        ?.let { t -> Transfers.what(t) to (hub.pairedDevice(t.peer)?.name ?: "a device") }
    val finding = when (hub.phase) {
        HubPhase.Starting -> "Starting…"
        else -> Words.finding(hub.paired, sending, hub.running || ss.demo, 0, env.selfKind)
    }

    Column(Modifier.fillMaxSize().background(c.desk)) {
        TtAppBar(
            title = "Your devices", showTitle = s.pastTitle, brand = true,
            background = if (s.lifted) c.desk else c.wall,
            actions = {
                if (env.demo) DemoPill { env.sync.setDemo(false); env.phone.setDemo(null) }
                TtIconButton(TtIcons.Settings, "Settings", { env.open(Destination.Settings) })
            },
        )
        Column(Modifier.fillMaxSize().verticalScroll(scroll)) {
            Box(Modifier.fillMaxWidth().background(c.wall)) {
                LargeTitle("Your devices", finding, Modifier.gutter())
            }
            val items = homeBand(hub, ss, env, now, form.tablet)
            val hide = bandTagsHidden()
            val empty = hub.paired.isEmpty()
            val footprint = Footprint(
                label = if (empty) (if (form.tablet) "Your computer goes here" else "Add your computer") else if (form.tablet) "Add a device" else "Add",
                onClick = { env.open(Destination.AddDevice) },
            )
            if (form.tablet) {
                DeskBand(
                    items, height = 330.dp, objectHeight = 210.dp, horizon = 238.dp, pad = 40.dp, gap = 52.dp,
                    footprint = footprint, centerTags = true, largeTags = true, hideTags = hide, keepTag = "self",
                )
            } else {
                DeskBand(
                    items, height = 168.dp, objectHeight = 116.dp, horizon = 112.dp, pad = 16.dp, gap = 12.dp,
                    footprint = footprint, hideTags = hide, keepTag = "self",
                )
            }
            Column(Modifier.fillMaxWidth().background(c.desk).gutter().padding(top = 4.dp)) {
                HubNotes(hub, staying)
                if (empty) {
                    EmptyDesk()
                } else if (form.tablet) {
                    Row(Modifier.fillMaxWidth().padding(top = 24.dp), horizontalArrangement = Arrangement.spacedBy(20.dp)) {
                        Column(Modifier.weight(1f)) { PhoneNow(hub, ss, now) }
                        Column(Modifier.weight(1f)) { JustNow(hub, ss) }
                    }
                } else {
                    Column(verticalArrangement = Arrangement.spacedBy(10.dp), modifier = Modifier.padding(top = 4.dp).semantics { contentDescription = "Devices" }) {
                        for (d in deskOrder(hub.paired)) DeviceCard(d, hub, ss, now)
                    }
                    Column(Modifier.padding(top = 24.dp)) { JustNow(hub, ss) }
                }
                BottomSpace()
            }
        }
    }
}

/** The hub not running, or likely to be stopped in the background: said plainly, with the fix. */
@Composable
private fun HubNotes(hub: HubState, staying: StayingConnected) {
    val env = LocalEnv.current
    val context = LocalContext.current
    val app = context.applicationContext as AxiHubApp
    val gap = Modifier.padding(top = 12.dp)
    when (val p = hub.phase) {
        HubPhase.Off -> if (!env.demo) NoteWithAction(TtIcons.Power, "AxiHub is off.", "Your other devices can't reach this ${env.selfKind}.", "Turn on", gap) {
            app.prefs.hubEnabled = true
            HubService.start(context)
        }
        is HubPhase.Failed -> if (!env.demo) NoteWithAction(TtIcons.Alert, "AxiHub could not start.", p.message, "Try again", gap) {
            HubService.stop(context)
            HubService.start(context)
        }
        else -> Unit
    }
    if (!env.demo && staying.restricted) {
        val first = staying.issues.first()
        NoteWithAction(TtIcons.Shield, first.title + ".", first.detail, "Fix it", gap) { env.open(Destination.Setup(stepFor(first), flow = false)) }
    }
}

@Composable
private fun NoteWithAction(icon: androidx.compose.ui.graphics.vector.ImageVector, lead: String, rest: String, action: String, modifier: Modifier, onAction: () -> Unit) {
    Column(modifier.fillMaxWidth()) {
        StateNote(icon, lead, rest)
        Row(Modifier.fillMaxWidth().padding(top = 8.dp), horizontalArrangement = Arrangement.End) {
            TtButton(action, onAction, size = ButtonSize.SMALL, kind = ButtonKind.PRIMARY)
        }
    }
}

/** No devices yet: where to start. */
@Composable
private fun EmptyDesk() {
    val env = LocalEnv.current
    Paper(Modifier.padding(top = 16.dp), padding = 20.dp) {
        Text("Put your computer on the desk", style = Tt.type.title, color = Tt.colors.ink)
        Text(
            "Install AxiHub on your computer, open it and choose Add a device. Then scan the code it shows, and it stands here beside this ${env.selfKind}.",
            style = Tt.type.body, color = Tt.colors.ink2, modifier = Modifier.padding(top = 6.dp),
        )
        Row(Modifier.padding(top = 16.dp), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            TtButton("Scan the code", { env.open(Destination.AddDevice) }, kind = ButtonKind.PRIMARY, icon = TtIcons.Qr)
        }
    }
}

/**
 * A device card (phone home): paper, at least 112 dp, the device drawn at card size with its face,
 * the name, a state line with its dot, one "latest" line, and one trailing 48 dp action (send my
 * clipboard to a computer, ring a phone or tablet). The card opens the device; the action is a
 * separate button, so the card is not a button that contains a button.
 */
@Composable
fun DeviceCard(d: PairedDevice, hub: HubState, ss: SyncState, now: Long) {
    val env = LocalEnv.current
    val c = Tt.colors
    val context = LocalContext.current
    val app = context.applicationContext as AxiHubApp
    val interaction = remember { MutableInteractionSource() }
    val (data, mode) = faceOf(d, hub, ss, now)
    val asleep = d.state == ConnectionState.OFFLINE
    val online = d.online(hub, ss)
    val features = Features.forDevice(ss, hub.self?.capabilities, d)
    val computer = d.deviceType == DeviceType.DESKTOP || d.deviceType == DeviceType.LAPTOP
    val ringing = ss.ringingOut.containsKey(d.id)
    val motion = rememberObjectMotion(d.id, ringing, LocalSentFlashes.current.containsKey(d.id))
    val clip = ss.lastClipboard?.takeIf { it.origin == d.id }
    val latest = when {
        asleep -> TtIcons.Battery to (Words.battery(d)?.let { "$it% when last seen" } ?: (d.lastSeen?.let { "Last seen ${Words.lastSeen(it.toLong(), now)}" } ?: "Not seen yet"))
        clip != null -> (if (clip.kind == ClipboardKind.IMAGE) TtIcons.Image else TtIcons.Copy) to "Copied ${dev.axihub.ui.format.Format.hm(clip.time.toLong())} · ${FaceLogic.clip(clip).short}"
        else -> null
    }
    Row(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 112.dp)
            .pressScale(interaction, 0.985f)
            .clip(Tt.r18)
            .background(c.paper),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Row(
            Modifier
                .weight(1f)
                .heightIn(min = 112.dp)
                .clickable(interaction, indication = null, role = Role.Button, onClickLabel = "Open") {
                    PickSource.set(d.id, "card"); env.open(Destination.Device(d.id))
                }
                .semantics(mergeDescendants = true) { contentDescription = "${d.name}, ${Words.stateLine(d, now)}. ${FaceLogic.describe(data, mode)}" }
                .padding(start = 14.dp, top = 14.dp, bottom = 14.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Box(Modifier.size(92.dp, 90.dp), contentAlignment = Alignment.BottomCenter) {
                DeviceObject(
                    env.model(d), Modifier.sharedDevice(d.id, "card").size(92.dp, 90.dp).clearAndSetSemantics { },
                    shadow = false, asleep = asleep, lift = { motion.lift.value }, rock = { motion.rock.value },
                ) { glass -> Face(data, mode, glass) }
            }
            Spacer(Modifier.width(14.dp))
            Column(Modifier.weight(1f).clearAndSetSemantics { }) {
                Text(d.name, style = Tt.type.title, color = if (asleep) c.ink2 else c.ink, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Row(Modifier.padding(top = 3.dp), verticalAlignment = Alignment.CenterVertically) {
                    StateDot(if (d.state == ConnectionState.ONLINE) DotKind.LIVE else if (d.state == ConnectionState.CONNECTING) DotKind.CONNECTING else DotKind.OFF)
                    Spacer(Modifier.width(7.dp))
                    Text(Words.cardState(d, now), style = Tt.type.body, color = c.ink2, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
                if (latest != null) {
                    Row(Modifier.padding(top = 6.dp), verticalAlignment = Alignment.CenterVertically) {
                        Icon(latest.first, null, tint = c.ink2, modifier = Modifier.size(16.dp))
                        Spacer(Modifier.width(6.dp))
                        Text(latest.second, style = Tt.type.meta, color = c.ink2, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    }
                }
            }
        }
        Box(Modifier.padding(end = 12.dp, start = 8.dp)) {
            when {
                !online -> Spacer(Modifier.size(48.dp))
                computer && features[Caps.CLIPBOARD] == Availability.Ready -> TtIconButton(
                    TtIcons.Clip, "Send my clipboard to ${d.name}",
                    {
                        val read = app.platform.clipboard.read((ss.clipboardSettings?.maxImageBytes ?: (10uL * 1024u * 1024u)).toLong())
                        if (read == null) env.snack.show("The clipboard is empty") else env.sync.sendClipboard(d.id, read.content, read.sensitive, via = "home")
                    },
                    background = c.paper2, enabled = !ss.isBusy(SyncBusy.sendClipboard(d.id)),
                )
                !computer && features[Caps.RING] == Availability.Ready -> TtIconButton(
                    if (ringing) TtIcons.BellOff else TtIcons.Bell, if (ringing) "Stop ringing ${d.name}" else "Ring ${d.name}",
                    {
                        if (ringing) env.sync.stopRing(d.id) else {
                            env.sync.ring(d.id)
                            env.snack.show("Ringing ${d.name}", "Stop") { env.sync.stopRing(d.id) }
                        }
                    },
                    background = if (ringing) c.ink else c.paper2, tint = if (ringing) c.inkInv else c.ink,
                )
                else -> Spacer(Modifier.size(48.dp))
            }
        }
    }
}

/**
 * "Just now": the last thing copied on another device (Copy) and the last file that arrived
 * (Open), from the real state.
 */
@Composable
fun JustNow(hub: HubState, ss: SyncState) {
    val env = LocalEnv.current
    val context = LocalContext.current
    val selfId = hub.self?.id
    val clip = ss.lastClipboard?.takeIf { it.origin.isNotEmpty() && it.origin != selfId }
    val file = ss.transfers.values.filter { it.direction == TransferDirection.INCOMING && it.state == TransferState.DONE }.maxByOrNull { it.startedAt }
    SectionHeading("Just now", trailing = { TtButton("All transfers", { env.open(Destination.Transfers) }, kind = ButtonKind.QUIET, size = ButtonSize.SMALL) })
    val rows = mutableListOf<@Composable () -> Unit>()
    if (clip != null) rows += {
        val from = hub.pairedDevice(clip.origin)?.name ?: "another device"
        val text = if (clip.kind == ClipboardKind.TEXT) clip.text.orEmpty() else "Image · ${Transfers.size(clip.size.toLong())}"
        dev.axihub.ui.components.ListRow(
            title = FaceLogic.short(text, 80), sub = "Copied on $from · ${dev.axihub.ui.format.Format.hm(clip.time.toLong())}",
            icon = if (clip.kind == ClipboardKind.IMAGE) TtIcons.Image else if (Links.asUrl(text) != null) TtIcons.Link else TtIcons.Copy,
        ) {
            if (clip.kind == ClipboardKind.TEXT) TtButton("Copy", { env.copied(context, "Copied on $from", clip.text.orEmpty(), "Text") }, size = ButtonSize.SMALL, onPaper = true)
        }
    }
    if (file != null) rows += {
        val from = hub.pairedDevice(file.peer)?.name ?: "another device"
        dev.axihub.ui.components.ListRow(
            title = Transfers.what(file),
            sub = "From $from · ${dev.axihub.ui.format.Format.hm(file.startedAt.toLong())} · ${Transfers.size(file.bytesTotal.toLong())}",
            icon = if (file.items.singleOrNull()?.mime?.startsWith("image/") == true) TtIcons.Image else TtIcons.File,
        ) {
            if (file.savedPaths.size == 1) TtButton("Open", { openTransfer(context, file) { env.snack.show(it) } }, size = ButtonSize.SMALL, onPaper = true)
        }
    }
    if (rows.isEmpty()) {
        Paper { Text("Nothing yet. What your devices copy and send shows up here.", style = Tt.type.body, color = Tt.colors.ink2) }
    } else {
        PaperList(rows = rows)
    }
}

/** Tablet home: the phone's notifications now, from the first device that is a source. */
@Composable
private fun PhoneNow(hub: HubState, ss: SyncState, now: Long) {
    val env = LocalEnv.current
    val context = LocalContext.current
    val source = hub.paired.firstOrNull { Features.availability(ss, hub.self?.capabilities, it, Caps.NOTIFICATIONS).let { a -> a == Availability.Ready || a == Availability.Off } }
    if (source == null) {
        SectionHeading("Notifications")
        Paper { Text("When your phone is paired and shares its notifications, they show here, with reply.", style = Tt.type.body, color = Tt.colors.ink2) }
        return
    }
    val active = dev.axihub.ui.LocalPhone.current.shownNotifications(source.id, ss.activeFor(source.id))
    val asleep = source.state == ConnectionState.OFFLINE
    if (asleep) {
        SectionHeading(source.name, meta = "Asleep", trailing = { TtButton("History", { env.open(Destination.History(source.id)) }, kind = ButtonKind.QUIET, size = ButtonSize.SMALL, icon = TtIcons.Clock) })
        StateNote(TtIcons.Moon, "${source.name} is away.", "Its history is still here, in this ${env.selfKind}'s copy.")
        return
    }
    // The newest unread text lies on top (spec/phase3.md 1.6, Android 3), counted with the notifications.
    val ps = dev.axihub.ui.LocalPhone.current
    val text = ps.unreadThreads(source.id).firstOrNull()
    val texts = ps.unreadCount(source.id)
    val meta = listOfNotNull(
        texts.takeIf { it > 0 }?.let { "$it ${if (it == 1) "message" else "messages"}" },
        "${active.size} ${if (active.size == 1) "notification" else "notifications"}",
    ).joinToString(" · ")
    SectionHeading(
        "On ${source.name} now", meta = meta,
        trailing = { TtButton("Open", { PickSource.set(source.id, "band"); env.open(Destination.Device(source.id)) }, kind = ButtonKind.QUIET, size = ButtonSize.SMALL) },
    )
    if (active.isEmpty() && text == null) {
        Paper { Text("Nothing new on ${source.name}.", style = Tt.type.body, color = Tt.colors.ink2) }
    } else {
        Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
            if (text != null) TextSlip(text, now) { env.open(Destination.Device(source.id, dev.axihub.sync.Paper.MESSAGES.code, text.thread)) }
            for (n in active.take(if (text != null) 1 else 2)) {
                NotificationCard(
                    n, source.name, env.sync, ss, online = source.online(hub, ss), showDismiss = false,
                    onCopy = { code -> env.copied(context, "Code", code, "Code") },
                )
            }
        }
    }
}

/** Debug demo: a small ink pill in the app bar; tap to turn the demo off. */
@Composable
private fun DemoPill(onOff: () -> Unit) {
    val c = Tt.colors
    Text(
        "Demo", style = Tt.type.metaStrong.copy(fontWeight = FontWeight(650)), color = c.inkInv,
        modifier = Modifier
            .padding(end = 4.dp)
            .heightIn(min = 48.dp)
            .clickable(role = Role.Button, onClickLabel = "Turn the demo off") { onOff() }
            .padding(vertical = 12.dp)
            .clip(Tt.pill)
            .background(c.ink)
            .padding(horizontal = 10.dp, vertical = 3.dp),
    )
}
