package dev.axihub.ui.screens

import dev.axihub.core.NotificationItem
import dev.axihub.core.NotificationState
import androidx.compose.animation.animateContentSize
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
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
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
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
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.axihub.core.PairedDevice
import dev.axihub.sync.Availability
import dev.axihub.sync.Caps
import dev.axihub.sync.Features
import dev.axihub.sync.History
import dev.axihub.sync.SyncBusy
import dev.axihub.sync.SyncBusy.CLEAR_HISTORY
import dev.axihub.sync.SyncController
import dev.axihub.sync.SyncState
import dev.axihub.ui.components.AppGlyph
import dev.axihub.ui.components.AxiButton
import dev.axihub.ui.components.AxiIconButton
import dev.axihub.ui.components.ButtonKind
import dev.axihub.ui.components.GroupLabel
import dev.axihub.ui.components.Hairline
import dev.axihub.ui.components.Note
import dev.axihub.ui.components.SearchField
import dev.axihub.ui.components.Section
import dev.axihub.ui.components.StateNote
import dev.axihub.ui.components.SwitchRow
import dev.axihub.ui.components.TextLink
import dev.axihub.ui.format.Format
import dev.axihub.ui.theme.Axi
import dev.axihub.ui.theme.AxiIcons
import dev.axihub.ui.theme.tabular
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** Items per page of history. */
private const val PAGE = 50

/**
 * A device's notifications: those still showing on it, then its history, searchable, filtered by
 * app, grouped by day and paged. Read from this device's own copy, so it works while the device
 * is off; replies and actions need it online and say so. On a wide page the app filter is a
 * column of its own.
 */
@Composable
fun DeviceNotifications(device: PairedDevice, features: Map<String, Availability>, ss: SyncState, sync: SyncController, now: Long, online: Boolean) {
    val a = features[Caps.NOTIFICATIONS]
    var query by rememberSaveable(device.id) { mutableStateOf("") }
    var appId by rememberSaveable(device.id) { mutableStateOf<String?>(null) }
    var items by remember(device.id) { mutableStateOf(emptyList<NotificationItem>()) }
    var loading by remember(device.id) { mutableStateOf(true) }
    var exhausted by remember(device.id) { mutableStateOf(false) }
    var apps by remember(device.id) { mutableStateOf(emptyList<History.AppEntry>()) }
    var confirmClear by remember { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    val filter = History.Filter(query, appId)
    val version = ss.historyVersion[device.id] ?: 0

    // Reload when the filter or the stored history changes, keeping as many items as were shown.
    LaunchedEffect(device.id, filter, version) {
        if (query.isNotBlank()) delay(250)
        loading = true
        val limit = maxOf(PAGE, items.size)
        val page = sync.loadNotifications(device.id, all = true, filter = filter, beforeSeq = null, limit = limit)
        items = page
        exhausted = page.size < limit
        loading = false
    }

    // The app filter comes from the core: the apps in this device's stored copy, with counts.
    LaunchedEffect(device.id, version) {
        apps = sync.loadHistoryApps(device.id).map { History.AppEntry(it.appId, it.appName, it.count.toInt()) }
    }

    fun loadOlder() = scope.launch {
        loading = true
        val more = sync.loadNotifications(device.id, all = true, filter = filter, beforeSeq = History.oldestSeq(items), limit = PAGE)
        items = History.merge(items, more)
        exhausted = more.size < PAGE
        loading = false
    }

    val active = ss.activeFor(device.id).filter { History.matches(it, filter) }
    val activeKeys = active.map { it.key }.toSet()
    val history = items.filter { it.state == NotificationState.DISMISSED && it.key !in activeKeys }
    val days = ss.notificationSettings?.historyDays?.toInt() ?: 30

    BoxWithConstraints(Modifier.fillMaxWidth()) {
        val wide = maxWidth >= 760.dp
        val content: @Composable () -> Unit = {
            Column(Modifier.fillMaxWidth()) {
                if (!online) {
                    StateNote(
                        "${device.name} is offline. This is the copy kept on this device; replies and actions work once it is back, dismissals are passed on then.",
                        modifier = Modifier.padding(top = 12.dp), icon = AxiIcons.Clock,
                    )
                }
                if (a == Availability.Off) StateNote("${Features.unavailableReason(a, device.name, "Notification sync")} What was kept before is below.")

                SwitchRow(
                    title = "Keep ${device.name}'s notifications quiet here",
                    description = "They are still received and kept in the history, but not shown as notifications on this device.",
                    checked = ss.notificationSettings?.silentDevices?.contains(device.id) == true,
                    enabled = ss.notificationSettings != null && !ss.isBusy(SyncBusy.NOTIFICATION_SETTINGS),
                ) { sync.setDeviceSilent(device.id, it) }

                Section("Active", trailing = { Text("${active.size}", style = Axi.type.bodySmall.tabular(), color = Axi.colors.inkFaint) }) {
                    if (active.isEmpty()) {
                        Note(if (filter.isEmpty) "Nothing is showing on ${device.name}${if (online) " right now" else " as far as this device knows"}." else "No active notification matches.")
                    } else {
                        for (item in active) NotificationRow(item, device.name, online, active = true, now = now, sync = sync, ss = ss)
                    }
                }

                Section(
                    "History",
                    trailing = { TextLink("Clear…", onClick = { confirmClear = true }, enabled = items.isNotEmpty() && !ss.isBusy(CLEAR_HISTORY)) },
                    description = "Kept on this device for $days days, so it is readable while ${device.name} is off.",
                ) {
                    if (history.isEmpty() && !loading) {
                        Note(if (filter.isEmpty) "Nothing in the history yet." else "Nothing in the history matches.")
                    }
                    for (group in History.groupByDay(history, now)) {
                        GroupLabel(group.label)
                        Hairline()
                        for (item in group.items) NotificationRow(item, device.name, online, active = false, now = now, sync = sync, ss = ss)
                    }
                    Spacer(Modifier.height(12.dp))
                    when {
                        loading -> Row(Modifier.fillMaxWidth().padding(vertical = 8.dp), horizontalArrangement = Arrangement.Center) {
                            CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp, color = Axi.colors.inkMuted)
                        }
                        !exhausted && items.isNotEmpty() -> AxiButton("Show older", onClick = { loadOlder() }, kind = ButtonKind.DEFAULT, small = true)
                    }
                }
            }
        }

        if (wide) {
            Row(Modifier.fillMaxWidth().padding(top = 24.dp)) {
                Column(Modifier.width(220.dp)) {
                    SearchField(query, { query = it }, "Search", Modifier.fillMaxWidth())
                    Spacer(Modifier.height(16.dp))
                    AppFilterList(apps, appId) { appId = it }
                }
                Spacer(Modifier.width(32.dp))
                Box(Modifier.weight(1f).padding(top = 0.dp)) { Column { content() } }
            }
        } else {
            Column(Modifier.fillMaxWidth().padding(top = 16.dp)) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    SearchField(query, { query = it }, "Search ${device.name}'s notifications", Modifier.weight(1f))
                    Spacer(Modifier.width(8.dp))
                    AppFilterMenu(apps, appId) { appId = it }
                }
                content()
            }
        }
    }

    if (confirmClear) {
        AlertDialog(
            onDismissRequest = { confirmClear = false },
            containerColor = Axi.colors.surface,
            shape = Axi.lg,
            title = { Text("Clear ${device.name}'s history here?", style = Axi.type.heading, color = Axi.colors.ink) },
            text = { Text("Deletes the copy kept on this device. ${device.name} and your other devices keep theirs. Notifications still showing stay.", style = Axi.type.body, color = Axi.colors.inkMuted) },
            confirmButton = {
                AxiButton("Clear", kind = ButtonKind.DANGER, onClick = {
                    confirmClear = false
                    sync.clearHistory(device.id)
                })
            },
            dismissButton = { AxiButton("Keep", onClick = { confirmClear = false }) },
        )
    }
}

/** The app filter as a column (wide pages): All apps, then each app with its count. */
@Composable
private fun AppFilterList(apps: List<History.AppEntry>, selected: String?, onSelect: (String?) -> Unit) {
    Text("Apps", style = Axi.type.title, color = Axi.colors.ink, modifier = Modifier.padding(bottom = 8.dp))
    Hairline()
    FilterRow("All apps", null, selected == null) { onSelect(null) }
    for (app in apps) FilterRow(app.appName, app.count, selected == app.appId) { onSelect(app.appId) }
}

@Composable
private fun FilterRow(label: String, count: Int?, on: Boolean, onClick: () -> Unit) {
    val c = Axi.colors
    Row(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 44.dp)
            .then(if (on) Modifier.background(c.accentSoft, Axi.sm) else Modifier)
            .selectable(selected = on, role = Role.RadioButton, onClick = onClick)
            .padding(horizontal = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(label, style = if (on) Axi.type.bodyMedium else Axi.type.body, color = c.ink, modifier = Modifier.weight(1f), maxLines = 1, overflow = TextOverflow.Ellipsis)
        if (count != null) Text("$count", style = Axi.type.label.tabular(), color = c.inkFaint)
    }
}

/** The app filter as a button with a menu (narrow pages). */
@Composable
private fun AppFilterMenu(apps: List<History.AppEntry>, selected: String?, onSelect: (String?) -> Unit) {
    var open by remember { mutableStateOf(false) }
    val name = apps.firstOrNull { it.appId == selected }?.appName ?: "All apps"
    Box {
        AxiButton(name.take(14), onClick = { open = true }, icon = AxiIcons.ChevronDown, small = true)
        DropdownMenu(expanded = open, onDismissRequest = { open = false }, containerColor = Axi.colors.surface) {
            DropdownMenuItem(text = { Text("All apps", style = Axi.type.body, color = Axi.colors.ink) }, onClick = { onSelect(null); open = false })
            for (app in apps) {
                DropdownMenuItem(
                    text = { Text("${app.appName}  ·  ${app.count}", style = Axi.type.body, color = Axi.colors.ink) },
                    onClick = { onSelect(app.appId); open = false },
                )
            }
        }
    }
}

/**
 * One notification. Tap to open it: the whole text, then its actions (reply, the app's own
 * actions, dismiss) for one that is still showing. History rows say when they were dismissed.
 */
@Composable
fun NotificationRow(item: NotificationItem, deviceName: String, online: Boolean, active: Boolean, now: Long, sync: SyncController, ss: SyncState) {
    val c = Axi.colors
    var open by rememberSaveable(item.source, item.key) { mutableStateOf(false) }
    val busy = ss.isBusy(SyncBusy.action(item.source, item.key)) || ss.isBusy(SyncBusy.dismiss(item.source, item.key))
    Column(
        Modifier
            .fillMaxWidth()
            .clickable(onClickLabel = if (open) "Close" else "Open") { open = !open }
            .semantics { stateDescription = if (open) "Open" else "Closed" }
            .animateContentSize()
            .padding(vertical = 12.dp),
    ) {
        Row(verticalAlignment = Alignment.Top) {
            AppGlyph(item.appName, item.icon, sync::iconPath, size = 32.dp)
            Spacer(Modifier.width(12.dp))
            Column(Modifier.weight(1f)) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(item.appName, style = Axi.type.label, color = c.inkMuted, modifier = Modifier.weight(1f), maxLines = 1, overflow = TextOverflow.Ellipsis)
                    Text(
                        if (active) Format.relative(item.time.toLong(), now) else Format.hm(item.time.toLong()),
                        style = Axi.type.label.tabular(), color = c.inkFaint,
                    )
                }
                if (item.title.isNotBlank()) {
                    Text(item.title, style = Axi.type.bodyMedium, color = c.ink, maxLines = if (open) 3 else 1, overflow = TextOverflow.Ellipsis)
                }
                if (item.text.isNotBlank()) {
                    Text(item.text, style = Axi.type.bodySmall, color = c.inkMuted, maxLines = if (open) 40 else 2, overflow = TextOverflow.Ellipsis)
                }
                if (!active && item.dismissedAt != null) {
                    Text("Dismissed ${Format.hm(item.dismissedAt!!.toLong())}", style = Axi.type.label.tabular(), color = c.inkFaint, modifier = Modifier.padding(top = 2.dp))
                }
                if (open && active) NotificationActions(item, deviceName, online, busy, sync)
            }
        }
    }
    Hairline()
}

@Composable
private fun NotificationActions(item: NotificationItem, deviceName: String, online: Boolean, busy: Boolean, sync: SyncController) {
    val reply = History.replyAction(item)
    var text by rememberSaveable(item.key) { mutableStateOf("") }
    Spacer(Modifier.height(10.dp))
    if (!online && (reply != null || History.plainActions(item).isNotEmpty())) {
        Text("$deviceName is offline: replies and actions work once it is back.", style = Axi.type.label, color = Axi.colors.inkMuted, modifier = Modifier.padding(bottom = 8.dp))
    }
    if (reply != null) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            OutlinedTextField(
                value = text, onValueChange = { text = it }, enabled = online && !busy, maxLines = 4,
                placeholder = { Text(reply.label, style = Axi.type.body, color = Axi.colors.inkFaint) },
                textStyle = Axi.type.body.copy(color = Axi.colors.ink),
                keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences, imeAction = ImeAction.Send),
                keyboardActions = KeyboardActions(onSend = {
                    if (text.isNotBlank()) {
                        sync.notificationAction(item.source, item.key, reply.id, text.trim())
                        text = ""
                    }
                }),
                shape = Axi.md,
                colors = OutlinedTextFieldDefaults.colors(
                    focusedBorderColor = Axi.colors.brass, unfocusedBorderColor = Axi.colors.lineStrong,
                    focusedContainerColor = Axi.colors.surface, unfocusedContainerColor = Axi.colors.surface, cursorColor = Axi.colors.ink,
                ),
                modifier = Modifier.weight(1f).semantics { contentDescription = "Reply to ${item.title}" },
            )
            Spacer(Modifier.width(4.dp))
            AxiIconButton(AxiIcons.Send, "Send reply", onClick = {
                if (text.isNotBlank() && online) {
                    sync.notificationAction(item.source, item.key, reply.id, text.trim())
                    text = ""
                }
            }, tint = if (online && text.isNotBlank()) Axi.colors.accentInk else Axi.colors.inkFaint)
        }
        Spacer(Modifier.height(8.dp))
    }
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        for (action in History.plainActions(item)) {
            AxiButton(action.label, onClick = { sync.notificationAction(item.source, item.key, action.id, null) }, enabled = online && !busy, small = true)
        }
        AxiButton("Dismiss", onClick = { sync.notificationDismiss(item.source, item.key) }, icon = AxiIcons.Close, kind = ButtonKind.GHOST, enabled = !busy, busy = busy, small = true)
    }
}
