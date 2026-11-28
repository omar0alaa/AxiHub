package dev.axihub.ui.screens

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.axihub.core.ConnectionState
import dev.axihub.core.PairedDevice
import dev.axihub.core.SimInfo
import dev.axihub.core.SmsDirection
import dev.axihub.core.SmsKind
import dev.axihub.core.SmsMessage
import dev.axihub.core.SmsSendRequest
import dev.axihub.core.SmsSendState
import dev.axihub.core.SmsThread
import dev.axihub.hub.HubState
import dev.axihub.sync.Availability
import dev.axihub.sync.Caps
import dev.axihub.sync.CallWords
import dev.axihub.sync.Features
import dev.axihub.sync.PhoneState
import dev.axihub.sync.SyncState
import dev.axihub.sync.Texts
import dev.axihub.ui.LocalEnv
import dev.axihub.ui.copied
import dev.axihub.ui.online
import dev.axihub.ui.rememberNow
import dev.axihub.ui.components.Avatar
import dev.axihub.ui.components.ButtonKind
import dev.axihub.ui.components.ButtonSize
import dev.axihub.ui.components.CountPill
import dev.axihub.ui.components.SectionHeading
import dev.axihub.ui.components.Segmented
import dev.axihub.ui.components.StateNote
import dev.axihub.ui.components.TtButton
import dev.axihub.ui.components.TtIconButton
import dev.axihub.ui.components.highlighted
import dev.axihub.ui.components.pressScale
import dev.axihub.ui.format.Format
import dev.axihub.ui.format.Words
import dev.axihub.ui.theme.LocalReducedMotion
import dev.axihub.ui.theme.Springs
import dev.axihub.ui.theme.Tt
import dev.axihub.ui.theme.TtIcons
import kotlinx.coroutines.launch

/**
 * The overview's Messages card (spec/phase3.md 1.3), only with unread conversations: "2 unread",
 * "All messages", and one row per unread conversation with its newest text.
 */
@Composable
fun MessagesCard(d: PairedDevice, hub: HubState, ss: SyncState, ps: PhoneState, onOpen: (String) -> Unit) {
    val unread = ps.unreadThreads(d.id)
    if (unread.isEmpty()) return
    val n = ps.unreadCount(d.id)
    val now = rememberNow()
    Column(Modifier.padding(top = 28.dp)) {
        SectionHeading("Messages", meta = "$n unread", trailing = { TtButton("All messages", { onOpen(unread.first().thread) }, kind = ButtonKind.QUIET, size = ButtonSize.SMALL) })
        Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
            for (t in unread.take(3)) TextSlip(t, now) { onOpen(t.thread) }
        }
    }
}

/** A text lying as a slip (the overview, the tablet's home): avatar, "Message · 21:44", the name, the text. */
@Composable
fun TextSlip(t: SmsThread, now: Long, modifier: Modifier = Modifier, onOpen: () -> Unit) {
    val c = Tt.colors
    Row(
        modifier.fillMaxWidth().clip(Tt.r18).background(c.paper).clickable(role = Role.Button, onClickLabel = "Open the conversation", onClick = onOpen).padding(16.dp),
        verticalAlignment = Alignment.Top,
    ) {
        Avatar(Texts.initials(t.contactName), 36.dp)
        Spacer(Modifier.width(12.dp))
        Column(Modifier.weight(1f)) {
            Text("Message  ·  ${Texts.listTime(t.last.time.toLong(), now)}", style = Tt.type.meta.copy(fontFeatureSettings = "tnum"), color = c.ink2, maxLines = 1)
            Text(Texts.threadName(t), style = Tt.type.bodyStrong.copy(fontWeight = FontWeight(650)), color = c.ink, modifier = Modifier.padding(top = 2.dp), maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(t.last.body, style = Tt.type.body, color = c.ink, modifier = Modifier.padding(top = 2.dp), maxLines = 2, overflow = TextOverflow.Ellipsis)
        }
    }
}

/**
 * The Messages paper (spec/phase3.md 2.8): the conversations (search, the first import's note,
 * rows with unread counts, New) and the conversation open beside them (bubbles, send states,
 * the composer with the SIM). On a phone, or a narrow pane ([onePane]), one at a time.
 */
@Composable
fun MessagesPaper(d: PairedDevice, hub: HubState, ss: SyncState, ps: PhoneState, thread: String?, onThread: (String?) -> Unit, onePane: Boolean = false) {
    val hints = LocalRenderHints.current
    var composing by rememberSaveable(d.id) { mutableStateOf(hints["messages.compose"] == "true") }
    val threads = ps.threadsOf(d.id)
    // Two panes start on the newest conversation.
    LaunchedEffect(threads.firstOrNull()?.thread, onePane) {
        if (!onePane && thread == null && !composing) threads.firstOrNull()?.let { onThread(it.thread) }
    }
    val list: @Composable (Modifier) -> Unit = { m ->
        ThreadList(d, hub, ss, ps, thread, m, onOpen = { composing = false; onThread(it) }, onNew = { composing = true; if (onePane) onThread(null) })
    }
    val right: @Composable (Modifier) -> Unit = { m ->
        when {
            composing -> NewMessage(d, hub, ss, ps, m, onePane, onCancel = { composing = false }, onOpen = { composing = false; onThread(it) })
            thread != null -> Conversation(d, hub, ss, ps, thread, m, onePane, onBack = { onThread(null) })
            else -> Box(m.fillMaxSize(), contentAlignment = Alignment.Center) {
                Text(if (threads.isEmpty()) "No conversations yet" else "Choose a conversation", style = Tt.type.body, color = Tt.colors.ink2)
            }
        }
    }
    if (onePane) {
        if (composing || thread != null) right(Modifier.fillMaxSize()) else list(Modifier.fillMaxSize())
    } else {
        Row(Modifier.fillMaxSize()) {
            list(Modifier.width(340.dp).fillMaxHeight())
            Box(Modifier.width(1.dp).fillMaxHeight().background(Tt.colors.paperLine))
            right(Modifier.weight(1f).fillMaxHeight())
        }
    }
}

@Composable
private fun ThreadList(d: PairedDevice, hub: HubState, ss: SyncState, ps: PhoneState, open: String?, modifier: Modifier, onOpen: (String) -> Unit, onNew: () -> Unit) {
    val env = LocalEnv.current
    val c = Tt.colors
    val now = rememberNow()
    val startQuery = LocalRenderHints.current["messages.query"].orEmpty()
    var query by rememberSaveable(d.id) { mutableStateOf(startQuery) }
    val version = ps.smsVersion[d.id] ?: 0
    val head = ps.threadsOf(d.id)
    val more = remember(d.id, query) { mutableStateListOf<SmsThread>() }
    var found by remember(d.id) { mutableStateOf<List<SmsThread>?>(null) }
    var end by remember(d.id, query) { mutableStateOf(false) }
    LaunchedEffect(query, version) {
        more.clear(); end = false
        found = if (query.isBlank()) null else env.phone.loadThreads(d.id, null, query)
    }
    val shown = (found ?: head) + more
    val listState = rememberLazyListState()
    val atEnd by remember { derivedStateOf { listState.layoutInfo.visibleItemsInfo.lastOrNull()?.index?.let { it >= listState.layoutInfo.totalItemsCount - 3 } == true } }
    LaunchedEffect(atEnd, shown.size) {
        if (atEnd && !end && shown.size >= 50) {
            val page = env.phone.loadThreads(d.id, shown.last(), query.ifBlank { null })
            if (page.isEmpty()) end = true else more += page.filter { p -> shown.none { it.thread == p.thread } }
        }
    }
    val away = d.state == ConnectionState.OFFLINE
    Box(modifier) {
        Column(Modifier.fillMaxSize()) {
            PaperSearch(query, { query = it }, "Search messages", Modifier.padding(start = 16.dp, end = 16.dp, top = 16.dp, bottom = 8.dp))
            if (ps.importing(d.id, now) && !away) ImportNote(d.name, Modifier.padding(horizontal = 16.dp, vertical = 4.dp))
            if (query.isNotBlank() && found != null) {
                Text(
                    if (shown.isEmpty()) "Nothing with “${query.trim()}”. Search looks at names, numbers and the words in messages."
                    else "${shown.size} ${if (shown.size == 1) "conversation" else "conversations"} with “${query.trim()}”",
                    style = Tt.type.meta, color = c.ink2, modifier = Modifier.padding(horizontal = 20.dp, vertical = 4.dp),
                )
            }
            LazyColumn(state = listState, contentPadding = PaddingValues(start = 8.dp, end = 8.dp, bottom = 96.dp), modifier = Modifier.fillMaxSize()) {
                if (shown.isEmpty() && query.isBlank()) item {
                    Text("No messages yet. Texts from ${d.name} appear here once it shares them.", style = Tt.type.body, color = c.ink2, modifier = Modifier.padding(16.dp))
                }
                items(shown, key = { it.thread }) { t -> ThreadRow(t, t.thread == open, query, now) { onOpen(t.thread) } }
            }
        }
        // New: the list's one primary action, an extended FAB at its bottom right.
        NewFab(onNew, enabled = !away, Modifier.align(Alignment.BottomEnd).padding(16.dp))
    }
}

@Composable
private fun NewFab(onClick: () -> Unit, enabled: Boolean, modifier: Modifier) {
    val c = Tt.colors
    val interaction = remember { MutableInteractionSource() }
    Row(
        modifier
            .alpha(if (enabled) 1f else 0.45f)
            .pressScale(interaction)
            .shadow(6.dp, Tt.r18, ambientColor = c.popShadow, spotColor = c.popShadow)
            .clip(Tt.r18)
            .background(c.accent)
            .clickable(interaction, indication = null, enabled = enabled, role = Role.Button, onClickLabel = "New message", onClick = onClick)
            .heightIn(min = 56.dp)
            .padding(horizontal = 20.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(TtIcons.Pencil, null, tint = c.onAccent, modifier = Modifier.size(20.dp))
        Spacer(Modifier.width(10.dp))
        Text("New", style = Tt.type.buttonLarge, color = c.onAccent)
    }
}

/** The first import's note (spec/phase3.md 2.6), with its bar: a real job, so the bar may loop. */
@Composable
private fun ImportNote(phone: String, modifier: Modifier) {
    val c = Tt.colors
    val reduced = LocalReducedMotion.current
    Column(modifier.fillMaxWidth().clip(Tt.r12).background(c.paper2).padding(14.dp)) {
        Text(
            androidx.compose.ui.text.buildAnnotatedString {
                pushStyle(androidx.compose.ui.text.SpanStyle(fontWeight = FontWeight(650))); append("Copying older messages from $phone."); pop()
                append(" The newest are here already.")
            },
            style = Tt.type.meta.copy(fontSize = 13.5.sp), color = c.ink,
        )
        Spacer(Modifier.height(10.dp))
        if (reduced) {
            Canvas(Modifier.fillMaxWidth().height(4.dp)) {
                drawRoundRect(c.paper3, cornerRadius = CornerRadius(2.dp.toPx()))
                drawRoundRect(c.ink2, size = Size(size.width / 2, size.height), cornerRadius = CornerRadius(2.dp.toPx()))
            }
        } else {
            val t = rememberInfiniteTransition(label = "import")
            val x by t.animateFloat(0f, 1f, infiniteRepeatable(tween(1400, easing = LinearEasing), RepeatMode.Restart), label = "import-x")
            Canvas(Modifier.fillMaxWidth().height(4.dp)) {
                drawRoundRect(c.paper3, cornerRadius = CornerRadius(2.dp.toPx()))
                val w = size.width * 0.38f
                drawRoundRect(c.ink2, Offset(-w + (size.width + w) * x, 0f), Size(w, size.height), CornerRadius(2.dp.toPx()))
            }
        }
    }
}

@Composable
private fun ThreadRow(t: SmsThread, open: Boolean, query: String, now: Long, onClick: () -> Unit) {
    val c = Tt.colors
    val unread = t.unread > 0u
    val shown = t.matched ?: t.last
    Row(
        Modifier
            .fillMaxWidth()
            .padding(vertical = 1.dp)
            .heightIn(min = 72.dp)
            .clip(Tt.r12)
            .background(if (open) c.paper3 else androidx.compose.ui.graphics.Color.Transparent)
            .clickable(role = Role.Button, onClick = onClick)
            .padding(horizontal = 10.dp, vertical = 10.dp)
            .semantics(mergeDescendants = true) { },
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Avatar(Texts.initials(t.contactName), 40.dp)
        Spacer(Modifier.width(12.dp))
        Column(Modifier.weight(1f)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(
                    highlighted(Texts.threadName(t), query), style = Tt.type.bodyStrong.copy(fontWeight = FontWeight(if (unread) 700 else 560)),
                    color = c.ink, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f),
                )
                Spacer(Modifier.width(8.dp))
                Text(
                    Texts.listTime(t.last.time.toLong(), now), style = Tt.type.meta.copy(fontFeatureSettings = "tnum", fontWeight = FontWeight(if (unread) 600 else 400)),
                    color = if (unread) c.accentInk else c.ink2, maxLines = 1,
                )
            }
            Row(Modifier.padding(top = 2.dp), verticalAlignment = Alignment.CenterVertically) {
                Text(highlighted(Texts.preview(shown), query), style = Tt.type.body, color = if (unread) c.ink else c.ink2, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
                if (unread) {
                    Spacer(Modifier.width(8.dp))
                    CountPill(t.unread.toInt(), height = 20.dp)
                }
            }
        }
    }
}

/** A search field on paper (the list's head): 48 dp pill on paper-2. */
@Composable
fun PaperSearch(value: String, onChange: (String) -> Unit, placeholder: String, modifier: Modifier = Modifier) {
    val c = Tt.colors
    var focused by remember { mutableStateOf(false) }
    Row(
        modifier.fillMaxWidth().height(48.dp).clip(Tt.pill).background(c.paper2)
            .border(2.dp, if (focused) c.focus else androidx.compose.ui.graphics.Color.Transparent, Tt.pill)
            .padding(start = 16.dp, end = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(TtIcons.Search, null, tint = c.ink, modifier = Modifier.size(20.dp))
        Spacer(Modifier.width(10.dp))
        Box(Modifier.weight(1f)) {
            if (value.isEmpty()) Text(placeholder, style = Tt.type.bodyLarge, color = c.ink2, maxLines = 1)
            BasicTextField(
                value, onChange, singleLine = true, textStyle = Tt.type.bodyLarge.copy(color = c.ink), cursorBrush = SolidColor(c.accent),
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
                modifier = Modifier.fillMaxWidth().onFocusChanged { focused = it.isFocused }.semantics { contentDescription = placeholder },
            )
        }
        if (value.isNotEmpty()) TtIconButton(TtIcons.Close, "Clear the search", { onChange("") }, tint = c.ink2, size = 40.dp, iconSize = 18.dp)
    }
}

/** One conversation: its head, the bubbles (oldest at the top, paged), the send states and the composer. */
@Composable
private fun Conversation(d: PairedDevice, hub: HubState, ss: SyncState, ps: PhoneState, thread: String, modifier: Modifier, onePane: Boolean, onBack: () -> Unit) {
    val env = LocalEnv.current
    val c = Tt.colors
    val context = LocalContext.current
    val now = rememberNow()
    val version = ps.smsVersion[d.id] ?: 0
    var messages by remember(d.id, thread) { mutableStateOf<List<SmsMessage>>(emptyList()) }
    var older by remember(d.id, thread) { mutableStateOf<List<SmsMessage>>(emptyList()) }
    var end by remember(d.id, thread) { mutableStateOf(false) }
    LaunchedEffect(d.id, thread, version) { messages = env.phone.loadMessages(d.id, thread, null) }
    val all = (messages + older.filter { o -> messages.none { it.id == o.id } }).sortedWith(compareBy<SmsMessage> { it.time }.thenBy { it.id })
    val head = ps.threadsOf(d.id).firstOrNull { it.thread == thread }
    val address = head?.addresses?.firstOrNull() ?: all.lastOrNull()?.address ?: ""
    val contact = head?.contactName ?: all.lastOrNull { it.contactName != null }?.contactName
    val name = Texts.name(contact, address)
    // Opened here: read here, and on the phone where Android allows it.
    LaunchedEffect(thread, head?.unread) { if ((head?.unread ?: 0u) > 0u) env.phone.markRead(d.id, thread) }
    val sims = ps.sims[d.id].orEmpty()
    val lastSim = all.lastOrNull()?.sim
    val away = !d.online(hub, ss)
    val features = Features.forDevice(ss, hub.self?.capabilities, d)
    val canCall = Texts.isDialable(address) && features[Caps.CALLS] == Availability.Ready
    val dismissed = remember(thread) { mutableStateListOf<String>() }
    val pending = ps.sends.values.filter { r ->
        r.source == d.id && Texts.digits(r.address).takeLast(7) == Texts.digits(address).takeLast(7) && Texts.digits(address).isNotEmpty() && r.requestId !in dismissed &&
            all.none { m -> m.id == r.messageId || (m.direction == SmsDirection.OUTGOING && m.body == r.body && m.time >= r.time - 60_000u) }
    }.sortedBy { it.time }
    val listState = rememberLazyListState()
    val atTop by remember { derivedStateOf { listState.layoutInfo.visibleItemsInfo.lastOrNull()?.index?.let { it >= listState.layoutInfo.totalItemsCount - 2 } == true } }
    LaunchedEffect(atTop, all.size) {
        if (atTop && !end && all.size >= 50) {
            val page = env.phone.loadMessages(d.id, thread, all.first())
            if (page.isEmpty()) end = true else older = older + page
        }
    }
    val scope = rememberCoroutineScope()
    fun send(text: String, sim: UInt?) { scope.launch { env.phone.sendText(d.id, address, text, sim) } }

    Column(modifier) {
        // Head: who, their number and SIM, and Call for a real number.
        Row(
            Modifier.fillMaxWidth().heightIn(min = 68.dp).then(if (onePane) Modifier.windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Top)) else Modifier)
                .padding(start = if (onePane) 4.dp else 20.dp, end = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            if (onePane) TtIconButton(TtIcons.Back, "All conversations", onBack)
            Avatar(Texts.initials(contact), 40.dp)
            Spacer(Modifier.width(12.dp))
            Column(Modifier.weight(1f)) {
                Text(name, style = Tt.type.title.copy(fontWeight = FontWeight(680)), color = c.ink, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.semantics { heading() })
                val sub = listOfNotNull(if (contact == null) (if (Texts.isDialable(address)) "Not in your contacts" else null) else address, CallWords.simName(sims, lastSim)).joinToString(" · ")
                if (sub.isNotEmpty()) Text(sub, style = Tt.type.meta, color = c.ink2, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            if (canCall) TtIconButton(TtIcons.Phone, "Call $name", { env.phone.dial(d.id, address, lastSim) }, enabled = !away, iconSize = 20.dp)
        }
        Box(Modifier.fillMaxWidth().height(1.dp).background(c.paperLine))
        val lines = Texts.lines(all, now).reversed()
        LazyColumn(
            state = listState, reverseLayout = true,
            modifier = Modifier.weight(1f).fillMaxWidth(),
            contentPadding = PaddingValues(horizontal = 24.dp, vertical = 12.dp),
        ) {
            items(pending.reversed(), key = { "send:" + it.requestId }) { r ->
                PendingBubble(r, d.name, onRetry = { dismissed += r.requestId; send(r.body, r.sim) })
            }
            items(lines.size, key = { i -> lines[i].let { if (it is Texts.Line.Bubble) "m:" + it.message.id else "day:$i:" + (it as Texts.Line.Day).label } }) { i ->
                when (val l = lines[i]) {
                    is Texts.Line.Day -> Text(
                        l.label, style = Tt.type.meta.copy(fontWeight = FontWeight(600)), color = c.ink2, textAlign = TextAlign.Center,
                        modifier = Modifier.fillMaxWidth().padding(top = 18.dp, bottom = 8.dp).semantics { heading() },
                    )
                    is Texts.Line.Bubble -> Bubble(l, d.name, onCopy = { code -> env.copied(context, "Code", code, "Code") }, onRetry = if (away) null else ({ send(l.message.body, l.message.sim) }))
                }
            }
        }
        if (away) {
            StateNote(TtIcons.Moon, "${d.name} is away.", "You can read every message here. Sending needs it back.", Modifier.padding(16.dp).windowInsetsPadding(WindowInsets.navigationBars.only(WindowInsetsSides.Bottom)))
        } else {
            Composer(sims, lastSim, "Text message", onSend = { text, sim -> send(text, sim) })
        }
    }
}

/** A bubble (spec/phase3.md 2.1): theirs on paper-2 at the left, yours in ink at the right; a run's last gets the tail corner and the time. */
@Composable
private fun Bubble(l: Texts.Line.Bubble, phone: String, onCopy: (String) -> Unit, onRetry: (() -> Unit)?) {
    val c = Tt.colors
    val m = l.message
    val mine = m.direction == SmsDirection.OUTGOING
    val failed = m.status == dev.axihub.core.SmsStatus.FAILED
    val r = 20.dp
    val tail = 6.dp
    val shape = if (mine) RoundedCornerShape(r, r, if (l.lastOfRun) tail else r, r) else RoundedCornerShape(r, r, r, if (l.lastOfRun) tail else r)
    BoxWithConstraints(Modifier.fillMaxWidth().padding(top = if (l.firstOfRun) 6.dp else 3.dp)) {
        val maxW = maxWidth
        Column(Modifier.align(if (mine) Alignment.CenterEnd else Alignment.CenterStart), horizontalAlignment = if (mine) Alignment.End else Alignment.Start) {
            Column(
                // Not sent: the whole bubble fades (a lighter grey), so it reads as not sent at a glance.
                Modifier.widthIn(max = minOf(maxW * 0.72f, 560.dp)).alpha(if (failed) 0.6f else 1f).clip(shape).background(if (mine) c.ink else c.paper2)
                    .padding(horizontal = 16.dp, vertical = 10.dp),
            ) {
                if (m.body.isNotEmpty()) Text(m.body, style = Tt.type.bodyLarge, color = if (mine) c.inkInv else c.ink)
                if (m.kind == SmsKind.MMS && m.attachments > 0u) {
                    Row(Modifier.padding(top = if (m.body.isEmpty()) 0.dp else 8.dp).clip(Tt.r12).background(c.paper).padding(horizontal = 12.dp, vertical = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                        Icon(TtIcons.Image, null, tint = c.ink2, modifier = Modifier.size(18.dp))
                        Spacer(Modifier.width(8.dp))
                        Column {
                            Text("${m.attachments} ${if (m.attachments == 1u) "attachment" else "attachments"} not shown", style = Tt.type.meta.copy(fontSize = 13.5.sp, fontWeight = FontWeight(600)), color = c.ink)
                            Text("Open them on $phone", style = Tt.type.meta, color = c.ink2)
                        }
                    }
                }
            }
            val code = if (!mine) Words.oneTimeCode("", m.body) else null
            if (code != null) TtButton("Copy $code", { onCopy(code) }, size = ButtonSize.SMALL, icon = TtIcons.Copy, onPaper = true, modifier = Modifier.padding(top = 6.dp))
            if (failed && mine) {
                Row(Modifier.padding(top = 4.dp), verticalAlignment = Alignment.CenterVertically) {
                    Icon(TtIcons.Alert, null, tint = c.danger, modifier = Modifier.size(14.dp))
                    Spacer(Modifier.width(6.dp))
                    Text("Not sent. ${Texts.failure(null, phone)}.", style = Tt.type.meta, color = c.danger)
                    if (onRetry != null) TtButton("Try again", onRetry, kind = ButtonKind.QUIET, size = ButtonSize.SMALL)
                }
            } else if (l.lastOfRun) {
                Text(
                    Format.hm(m.time.toLong()), style = Tt.type.meta.copy(fontFeatureSettings = "tnum"),
                    color = c.ink2, modifier = Modifier.padding(top = 4.dp, start = 4.dp, end = 4.dp),
                )
            }
        }
    }
}

/** A text being sent from here: the bubble at once, and under it where it is (spec/phase3.md 2.2). */
@Composable
private fun PendingBubble(r: SmsSendRequest, phone: String, onRetry: () -> Unit) {
    val c = Tt.colors
    val reduced = LocalReducedMotion.current
    val rise = remember(r.requestId) { Animatable(if (reduced) 1f else 0f) }
    LaunchedEffect(r.requestId) { if (!reduced) rise.animateTo(1f, Springs.smooth()) }
    val failed = r.state == SmsSendState.FAILED
    BoxWithConstraints(Modifier.fillMaxWidth().padding(top = 6.dp).graphicsLayer { translationY = (1f - rise.value) * 12.dp.toPx(); alpha = rise.value; val s = 0.98f + 0.02f * rise.value; scaleX = s; scaleY = s }) {
        val maxW = maxWidth
        Column(Modifier.align(Alignment.CenterEnd), horizontalAlignment = Alignment.End) {
            Text(
                r.body, style = Tt.type.bodyLarge, color = c.inkInv,
                modifier = Modifier.widthIn(max = minOf(maxW * 0.72f, 560.dp)).alpha(if (failed) 0.6f else 1f)
                    .clip(RoundedCornerShape(20.dp, 20.dp, 6.dp, 20.dp)).background(c.ink).padding(horizontal = 16.dp, vertical = 10.dp),
            )
            Row(Modifier.padding(top = 4.dp).semantics(mergeDescendants = true) { liveRegion = LiveRegionMode.Polite }, verticalAlignment = Alignment.CenterVertically) {
                when (r.state) {
                    SmsSendState.QUEUED -> { Icon(TtIcons.Clock, null, tint = c.ink2, modifier = Modifier.size(14.dp)); Spacer(Modifier.width(6.dp)) }
                    SmsSendState.SENDING -> { dev.axihub.ui.components.SearchSpinner(size = 12.dp); Spacer(Modifier.width(6.dp)) }
                    SmsSendState.FAILED -> { Icon(TtIcons.Alert, null, tint = c.danger, modifier = Modifier.size(14.dp)); Spacer(Modifier.width(6.dp)) }
                    SmsSendState.SENT -> Unit
                }
                Text(
                    when (r.state) {
                        SmsSendState.FAILED -> "Not sent. ${Texts.failure(r.error, phone)}."
                        SmsSendState.SENT -> "Sent ${Format.hm(r.time.toLong())}"
                        else -> Texts.sendLine(r.state, phone).orEmpty()
                    },
                    style = Tt.type.meta, color = if (failed) c.danger else c.ink2,
                )
                if (failed) TtButton("Try again", onRetry, kind = ButtonKind.QUIET, size = ButtonSize.SMALL)
            }
        }
    }
}

/**
 * The composer (spec/phase3.md 2.3, 2.8): the SIM chip when the phone has two (its menu marks
 * the one in use), the field (48 dp pill, up to six lines), and Send (48 dp accent circle).
 */
@Composable
private fun Composer(sims: List<SimInfo>, defaultSim: UInt?, placeholder: String, showSim: Boolean = true, chosenSim: UInt? = null, enabled: Boolean = true, onSend: (String, UInt?) -> Unit) {
    val c = Tt.colors
    var text by rememberSaveable { mutableStateOf("") }
    var sim by remember(defaultSim, chosenSim) { mutableStateOf(chosenSim ?: defaultSim ?: sims.firstOrNull()?.slot) }
    var menu by remember { mutableStateOf(false) }
    fun send() {
        val t = text.trim()
        if (t.isEmpty() || !enabled) return
        onSend(t, if (sims.size >= 2) sim else null)
        text = ""
    }
    Column {
        Box(Modifier.fillMaxWidth().height(1.dp).background(c.paperLine))
        Row(
            Modifier.fillMaxWidth().windowInsetsPadding(WindowInsets.ime.only(WindowInsetsSides.Bottom)).padding(start = 16.dp, end = 16.dp, top = 12.dp, bottom = 16.dp),
            verticalAlignment = Alignment.Bottom,
        ) {
            if (showSim && sims.size >= 2) {
                Box {
                    Row(
                        Modifier.height(48.dp).clip(Tt.pill).background(c.paper2).clickable(role = Role.Button, onClickLabel = "Change the SIM") { menu = true }
                            .semantics { contentDescription = "Sends from the ${CallWords.simName(sims, sim) ?: "phone's"} SIM. Change" }
                            .padding(horizontal = 16.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Icon(TtIcons.Sim, null, tint = c.ink2, modifier = Modifier.size(18.dp))
                        Spacer(Modifier.width(8.dp))
                        Text(CallWords.simLabel(sims, sim) ?: "SIM", style = Tt.type.bodyStrong, color = c.ink, maxLines = 1)
                    }
                    DropdownMenu(menu, { menu = false }) {
                        for (s in sims) DropdownMenuItem(
                            text = { Text("${s.label} SIM" + if (s.slot == sim) "  ·  Now" else "", style = Tt.type.body) },
                            onClick = { sim = s.slot; menu = false },
                        )
                    }
                }
                Spacer(Modifier.width(8.dp))
            }
            Box(
                Modifier.weight(1f).heightIn(min = 48.dp).clip(RoundedCornerShape(24.dp)).background(c.paper2).padding(horizontal = 18.dp, vertical = 12.dp),
                contentAlignment = Alignment.CenterStart,
            ) {
                if (text.isEmpty()) Text(placeholder, style = Tt.type.bodyLarge, color = c.ink2, maxLines = 1, overflow = TextOverflow.Ellipsis)
                BasicTextField(
                    text, { text = it }, maxLines = 6, enabled = enabled,
                    textStyle = Tt.type.bodyLarge.copy(color = c.ink), cursorBrush = SolidColor(c.accent),
                    keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences, imeAction = ImeAction.Send),
                    keyboardActions = KeyboardActions(onSend = { send() }),
                    modifier = Modifier.fillMaxWidth().semantics { contentDescription = placeholder },
                )
            }
            Spacer(Modifier.width(8.dp))
            TtIconButton(TtIcons.PaperPlane, "Send", { send() }, tint = c.onAccent, background = c.accent, enabled = enabled && text.isNotBlank(), iconSize = 20.dp)
        }
    }
}

/**
 * A new message (spec/phase3.md 2.4, designed here for the tablet): "New message · From Pixel
 * phone" with Cancel; To, with the people the phone has texted or called (there is no contact
 * list), a typed number as "A new number"; Send from (two SIMs); the composer.
 */
@Composable
private fun NewMessage(d: PairedDevice, hub: HubState, ss: SyncState, ps: PhoneState, modifier: Modifier, onePane: Boolean, onCancel: () -> Unit, onOpen: (String) -> Unit) {
    val env = LocalEnv.current
    val c = Tt.colors
    val scope = rememberCoroutineScope()
    val startTo = LocalRenderHints.current["messages.to"].orEmpty()
    var to by rememberSaveable { mutableStateOf(startTo) }
    var chosen by rememberSaveable { mutableStateOf<String?>(null) }
    val sims = ps.sims[d.id].orEmpty()
    var sim by remember { mutableStateOf(sims.firstOrNull()?.slot) }
    val people = Texts.people(ps.threadsOf(d.id), ps.callLog[d.id].orEmpty(), to)
    val number = to.trim().takeIf { Texts.looksLikeNumber(it) }
    val sent = remember { mutableStateListOf<String>() }
    // Once the phone reports the conversation the new text started, open it.
    LaunchedEffect(ps.threadsOf(d.id), sent.size) {
        val target = chosen ?: return@LaunchedEffect
        if (sent.isEmpty()) return@LaunchedEffect
        ps.threadsOf(d.id).firstOrNull { t -> t.addresses.any { Texts.digits(it).takeLast(7) == Texts.digits(target).takeLast(7) } }?.let { onOpen(it.thread) }
    }
    Column(modifier) {
        Row(
            Modifier.fillMaxWidth().heightIn(min = 68.dp).then(if (onePane) Modifier.windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Top)) else Modifier)
                .padding(start = 20.dp, end = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Column(Modifier.weight(1f)) {
                Text("New message", style = Tt.type.title.copy(fontWeight = FontWeight(680)), color = c.ink, modifier = Modifier.semantics { heading() })
                Text("From ${d.name}", style = Tt.type.meta, color = c.ink2)
            }
            TtButton("Cancel", onCancel, kind = ButtonKind.QUIET)
        }
        Box(Modifier.fillMaxWidth().height(1.dp).background(c.paperLine))
        Column(Modifier.weight(1f).fillMaxWidth().padding(horizontal = 20.dp, vertical = 16.dp)) {
            if (chosen == null) {
                dev.axihub.ui.components.TtTextField(
                    to, { to = it }, "To", placeholder = "A name or a number", onPaper = true, keyboardType = KeyboardType.Text,
                    imeAction = ImeAction.Next, onIme = { number?.let { chosen = it } },
                )
                Text(if (to.isBlank()) "People you've texted or called" else "Matches", style = Tt.type.meta.copy(fontWeight = FontWeight(600)), color = c.ink2, modifier = Modifier.padding(top = 18.dp, bottom = 6.dp))
                LazyColumn(Modifier.weight(1f)) {
                    if (number != null && people.none { Texts.digits(it.address) == Texts.digits(number) }) item {
                        PersonRow(number, "A new number", null) { chosen = number }
                    }
                    items(people, key = { it.address }) { p ->
                        PersonRow(p.name, if (p.name != p.address) p.address else null, Texts.initials(p.name.takeIf { n -> n != p.address })) {
                            if (p.thread != null) onOpen(p.thread) else chosen = p.address
                        }
                    }
                    if (people.isEmpty() && number == null && to.isNotBlank()) item {
                        Text("No one called “${to.trim()}” has texted or called ${d.name}. Type their number instead.", style = Tt.type.body, color = c.ink2, modifier = Modifier.padding(vertical = 8.dp))
                    }
                }
            } else {
                Row(Modifier.fillMaxWidth().clip(Tt.r12).background(c.paper2).padding(horizontal = 14.dp, vertical = 10.dp), verticalAlignment = Alignment.CenterVertically) {
                    Text("To", style = Tt.type.meta, color = c.ink2)
                    Spacer(Modifier.width(12.dp))
                    Text(chosen!!, style = Tt.type.bodyStrong, color = c.ink, modifier = Modifier.weight(1f))
                    TtIconButton(TtIcons.Close, "Change who it goes to", { chosen = null; sent.clear() }, size = 40.dp, iconSize = 18.dp, tint = c.ink2)
                }
                if (sims.size >= 2) {
                    Text("Send from", style = Tt.type.meta.copy(fontWeight = FontWeight(600)), color = c.ink2, modifier = Modifier.padding(top = 18.dp, bottom = 8.dp))
                    Segmented(sims.map { it.slot }, sim ?: sims.first().slot, label = { s -> sims.firstOrNull { it.slot == s }?.label ?: "SIM" }, onSelect = { sim = it })
                }
                Spacer(Modifier.weight(1f))
                for (body in sent) {
                    Text(body, style = Tt.type.bodyLarge, color = c.inkInv, modifier = Modifier.align(Alignment.End).padding(top = 6.dp).clip(RoundedCornerShape(20.dp, 20.dp, 6.dp, 20.dp)).background(c.ink).padding(horizontal = 16.dp, vertical = 10.dp))
                }
            }
        }
        if (chosen != null) {
            Composer(sims, sim, "Text message to ${chosen}", showSim = false, chosenSim = sim) { text, s ->
                sent += text
                scope.launch { env.phone.sendText(d.id, chosen!!, text, s) }
            }
        }
    }
}

@Composable
private fun PersonRow(name: String, sub: String?, initials: String?, onClick: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().heightIn(min = 60.dp).clip(Tt.r12).clickable(role = Role.Button, onClick = onClick).padding(horizontal = 8.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Avatar(initials, 40.dp)
        Spacer(Modifier.width(12.dp))
        Column {
            Text(name, style = Tt.type.bodyStrong, color = Tt.colors.ink, maxLines = 1, overflow = TextOverflow.Ellipsis)
            if (sub != null) Text(sub, style = Tt.type.meta, color = Tt.colors.ink2, maxLines = 1)
        }
    }
}

