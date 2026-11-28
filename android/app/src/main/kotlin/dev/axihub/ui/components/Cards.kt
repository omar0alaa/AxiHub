package dev.axihub.ui.components

import androidx.compose.animation.animateContentSize
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import dev.axihub.core.NotificationItem
import dev.axihub.core.Transfer
import dev.axihub.core.TransferDirection
import dev.axihub.core.TransferState
import dev.axihub.sync.History
import dev.axihub.sync.SyncBusy
import dev.axihub.sync.SyncController
import dev.axihub.sync.SyncState
import dev.axihub.sync.Transfers
import dev.axihub.ui.device.AppTile
import dev.axihub.ui.format.Format
import dev.axihub.ui.format.Words
import dev.axihub.ui.theme.LocalReducedMotion
import dev.axihub.ui.theme.Springs
import dev.axihub.ui.theme.Tt
import dev.axihub.ui.theme.TtIcons
import kotlinx.coroutines.launch

/** Marks [query] in [text] with the accent-soft background (search matches). */
@Composable
fun highlighted(text: String, query: String): AnnotatedString {
    val soft = Tt.colors.accentSoft
    val q = query.trim()
    if (q.isEmpty()) return AnnotatedString(text)
    return buildAnnotatedString {
        var i = 0
        while (i < text.length) {
            val at = text.indexOf(q, i, ignoreCase = true)
            if (at < 0) { append(text.substring(i)); break }
            append(text.substring(i, at))
            withStyle(SpanStyle(background = soft)) { append(text.substring(at, at + q.length)) }
            i = at + q.length
        }
    }
}

/**
 * A notification card (spec/android.md section 5): paper, 18 dp radius, a 36 dp app tile, the
 * meta line, the title (650), the text, then actions in a wrapping row of 40 dp pills: Reply
 * (opens an inline 48 dp field with a send button), Copy code for one-time codes, the app's own
 * actions, Dismiss. Dismissing slides it 40 dp right and fades (snappy). Read-only in history.
 */
@Composable
fun NotificationCard(
    item: NotificationItem,
    deviceName: String,
    sync: SyncController,
    ss: SyncState,
    modifier: Modifier = Modifier,
    online: Boolean = true,
    readOnly: Boolean = false,
    stillActive: Boolean = false,
    query: String = "",
    showDismiss: Boolean = true,
    onCopy: (String) -> Unit = {},
) {
    val c = Tt.colors
    val t = Tt.type
    val reduced = LocalReducedMotion.current
    val scope = rememberCoroutineScope()
    var replying by rememberSaveable(item.source, item.key) { mutableStateOf(false) }
    var reply by rememberSaveable(item.source, item.key) { mutableStateOf("") }
    var replied by rememberSaveable(item.source, item.key) { mutableStateOf<String?>(null) }
    val gone = remember(item.key) { Animatable(0f) }
    val busy = ss.isBusy(SyncBusy.action(item.source, item.key)) || ss.isBusy(SyncBusy.dismiss(item.source, item.key))
    val replyAction = History.replyAction(item)
    val code = Words.oneTimeCode(item.title, item.text)
    val focus = remember { FocusRequester() }

    fun send() {
        val text = reply.trim()
        if (text.isEmpty() || replyAction == null) return
        sync.notificationAction(item.source, item.key, replyAction.id, text)
        replied = text
        reply = ""
        replying = false
    }

    Column(
        modifier
            .fillMaxWidth()
            .graphicsLayer { translationX = gone.value * 40.dp.toPx(); alpha = 1f - gone.value }
            .clip(Tt.r18)
            .background(c.paper)
            .animateContentSize(animationSpec = if (reduced) tween(0) else Springs.smooth())
            .padding(16.dp),
    ) {
        Row(
            verticalAlignment = Alignment.Top,
            modifier = Modifier.semantics(mergeDescendants = true) { },
        ) {
            AppTile(item.appId, item.appName, item.icon, 36.dp, radius = 11.dp)
            Spacer(Modifier.width(12.dp))
            Column(Modifier.weight(1f)) {
                Text(
                    highlighted(item.appName + "  ·  " + Format.hm(item.time.toLong()) + if (stillActive) "  ·  not cleared yet" else "", query),
                    style = t.meta.copy(fontFeatureSettings = "tnum"), color = c.ink2, maxLines = 1, overflow = TextOverflow.Ellipsis,
                )
                if (item.title.isNotBlank()) {
                    Text(highlighted(item.title, query), style = t.bodyStrong.copy(fontWeight = androidx.compose.ui.text.font.FontWeight(650)), color = c.ink, modifier = Modifier.padding(top = 2.dp))
                }
                if (item.text.isNotBlank()) {
                    Text(highlighted(item.text, query), style = t.body, color = if (readOnly) c.ink2 else c.ink, modifier = Modifier.padding(top = 2.dp))
                }
            }
        }
        if (replied != null) {
            Row(Modifier.padding(start = 48.dp, top = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                Icon(TtIcons.Check, null, tint = c.ink2, modifier = Modifier.size(16.dp))
                Spacer(Modifier.width(6.dp))
                Text("You replied: “$replied”", style = t.meta, color = c.ink2, maxLines = 2, overflow = TextOverflow.Ellipsis)
            }
        }
        if (!readOnly && replying && replyAction != null) {
            LaunchedEffect(Unit) { runCatching { focus.requestFocus() } }
            Row(Modifier.fillMaxWidth().padding(top = 12.dp), verticalAlignment = Alignment.CenterVertically) {
                Box(
                    Modifier.weight(1f).height(48.dp).clip(Tt.pill).background(c.paper2).padding(horizontal = 18.dp),
                    contentAlignment = Alignment.CenterStart,
                ) {
                    if (reply.isEmpty()) Text("Reply to ${item.title.ifBlank { item.appName }}", style = t.bodyLarge, color = c.ink3, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    BasicTextField(
                        value = reply, onValueChange = { reply = it }, singleLine = true,
                        textStyle = t.bodyLarge.copy(color = c.ink), cursorBrush = SolidColor(c.accent),
                        keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences, imeAction = ImeAction.Send),
                        keyboardActions = KeyboardActions(onSend = { send() }),
                        modifier = Modifier.fillMaxWidth().focusRequester(focus).semantics { contentDescription = "Reply to ${item.title}" },
                    )
                }
                Spacer(Modifier.width(8.dp))
                TtIconButton(
                    TtIcons.Send, "Send reply", { send() },
                    tint = c.onAccent, background = c.accent, enabled = reply.isNotBlank() && online && !busy,
                )
            }
        } else if (!readOnly && replied == null) {
            val plain = History.plainActions(item)
            if (replyAction != null || code != null || plain.isNotEmpty() || showDismiss) {
                FlowRow(
                    Modifier.padding(start = 48.dp, top = 10.dp),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    if (replyAction != null) {
                        TtButton(
                            "Reply", { replying = true }, size = ButtonSize.SMALL, icon = TtIcons.Reply, onPaper = true,
                            enabled = online && !busy, disabledReason = "$deviceName is asleep: replies work once it is back",
                        )
                    }
                    if (code != null) TtButton("Copy code", { onCopy(code) }, size = ButtonSize.SMALL, icon = TtIcons.Copy, onPaper = true)
                    for (a in plain.take(2)) {
                        TtButton(a.label, { sync.notificationAction(item.source, item.key, a.id, null) }, size = ButtonSize.SMALL, onPaper = true, enabled = online && !busy)
                    }
                    if (showDismiss) {
                        TtButton(
                            "Dismiss",
                            {
                                scope.launch {
                                    if (!reduced) gone.animateTo(1f, Springs.snappy())
                                    sync.notificationDismiss(item.source, item.key)
                                }
                            },
                            size = ButtonSize.SMALL, onPaper = true, enabled = !busy,
                        )
                    }
                }
            }
        }
    }
}

/** A clipboard slip: "Copied on X · time", the text (links in accent ink), a trailing button. */
@Composable
fun ClipSlip(
    from: String,
    text: String,
    isLink: Boolean,
    action: String,
    icon: ImageVector,
    onAction: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    done: Boolean = false,
    doneText: String = "Done",
) {
    val c = Tt.colors
    Row(
        modifier.fillMaxWidth().clip(Tt.r18).background(c.paper).padding(start = 16.dp, end = 14.dp, top = 14.dp, bottom = 14.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f)) {
            Text(from, style = Tt.type.meta.copy(fontFeatureSettings = "tnum"), color = c.ink2, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(
                text, style = Tt.type.bodyStrong.copy(fontWeight = androidx.compose.ui.text.font.FontWeight(560)),
                color = if (isLink) c.accentInk else c.ink, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(top = 4.dp),
            )
        }
        Spacer(Modifier.width(12.dp))
        TtButton(if (done) doneText else action, onAction, size = ButtonSize.SMALL, icon = if (done) TtIcons.Check else icon, onPaper = true, enabled = enabled)
    }
}

/**
 * An action tile: 64 dp tall, 18 dp radius, paper, a 36 dp round icon well, the label (600) and
 * a caption. While ringing: ink fill, inverse text.
 */
@Composable
fun ActionTile(
    icon: ImageVector,
    label: String,
    caption: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    inverted: Boolean = false,
    busy: Boolean = false,
) {
    val c = Tt.colors
    val interaction = remember { MutableInteractionSource() }
    val bg = if (inverted) c.ink else c.paper
    val fg = if (inverted) c.inkInv else c.ink
    Row(
        modifier
            .heightIn(min = 64.dp)
            .alpha(if (enabled) 1f else 0.5f)
            .pressScale(interaction)
            .clip(Tt.r18)
            .background(bg)
            .clickable(interaction, indication = null, enabled = enabled && !busy, role = Role.Button, onClick = onClick)
            .semantics(mergeDescendants = true) { contentDescription = "$label. $caption" }
            .padding(horizontal = 12.dp, vertical = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(
            Modifier.size(36.dp).clip(CircleShape).background(if (inverted) Color.White.copy(alpha = 0.14f) else c.paper2),
            contentAlignment = Alignment.Center,
        ) { Icon(icon, null, tint = fg, modifier = Modifier.size(20.dp)) }
        Spacer(Modifier.width(10.dp))
        Column(Modifier.weight(1f)) {
            Text(label, style = Tt.type.bodyStrong, color = fg, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(caption, style = Tt.type.meta.copy(fontWeight = androidx.compose.ui.text.font.FontWeight(500)), color = if (inverted) fg.copy(alpha = 0.7f) else c.ink2, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
    }
}

/**
 * A transfer row: direction, name, "Sent 21:33 · 0.4 MB" (or the progress, or why it failed in
 * danger red), and what can be done: Open a received file, Cancel a running one, Accept or
 * Decline an offer.
 */
@Composable
fun TransferRow(
    t: Transfer,
    peerName: String,
    sync: SyncController,
    ss: SyncState,
    onOpen: (Transfer) -> Unit,
    modifier: Modifier = Modifier,
    showPeer: Boolean = false,
) {
    val c = Tt.colors
    val incoming = t.direction == TransferDirection.INCOMING
    val busy = ss.isBusy(SyncBusy.transfer(t.id))
    val failed = t.state == TransferState.FAILED
    Column(modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 12.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            IconWell(if (incoming) TtIcons.In else TtIcons.Out)
            Spacer(Modifier.width(14.dp))
            val line = (if (showPeer) (if (incoming) "From $peerName · " else "To $peerName · ") else "") + Words.transferLine(t, peerName)
            RowText(Transfers.what(t), line, Modifier.weight(1f), subColor = if (failed) c.danger else c.ink2, wrap = failed)
            Spacer(Modifier.width(12.dp))
            when {
                t.state == TransferState.OFFERED && incoming -> Unit
                t.state == TransferState.TRANSFERRING || t.state == TransferState.OFFERED ->
                    TtButton("Cancel", { sync.cancelTransfer(t.id) }, size = ButtonSize.SMALL, onPaper = true, busy = busy)
                t.state == TransferState.DONE && incoming && t.savedPaths.size == 1 ->
                    TtButton("Open", { onOpen(t) }, size = ButtonSize.SMALL, onPaper = true)
                else -> Unit
            }
        }
        if (t.state == TransferState.TRANSFERRING) {
            ProgressLine(Transfers.fraction(t), Modifier.padding(start = 54.dp, top = 10.dp))
        }
        if (t.state == TransferState.OFFERED && incoming) {
            Row(Modifier.padding(start = 54.dp, top = 10.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                TtButton("Decline", { sync.declineTransfer(t.id) }, size = ButtonSize.SMALL, onPaper = true, enabled = !busy)
                TtButton("Save", { sync.acceptTransfer(t.id) }, size = ButtonSize.SMALL, kind = ButtonKind.PRIMARY, busy = busy)
            }
        }
    }
}

/**
 * A new arrival (a notification that just came): it drops in from 14 dp above with the bouncy
 * spring, while the list around it makes room (animateContentSize on the list).
 */
@Composable
fun Modifier.dropIn(): Modifier {
    val reduced = LocalReducedMotion.current
    val v = remember { Animatable(if (reduced) 1f else 0f) }
    LaunchedEffect(Unit) { if (!reduced) v.animateTo(1f, Springs.bouncy()) }
    return graphicsLayer {
        alpha = v.value.coerceIn(0f, 1f)
        translationY = (1f - v.value) * -14.dp.toPx()
    }
}

/** The progress of [p] (0..1) animated, for a placard's bar. */
@Composable
fun animatedProgress(p: Float): Float {
    val reduced = LocalReducedMotion.current
    val v by animateFloatAsState(p, tween(if (reduced) 0 else 240), label = "p")
    return v
}
