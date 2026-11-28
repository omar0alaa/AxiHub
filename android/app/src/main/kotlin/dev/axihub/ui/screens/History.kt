package dev.axihub.ui.screens

import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.windowInsetsBottomHeight
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import dev.axihub.core.ConnectionState
import dev.axihub.core.NotificationItem
import dev.axihub.core.NotificationState
import dev.axihub.hub.HubState
import dev.axihub.sync.History
import dev.axihub.sync.SyncBusy
import dev.axihub.sync.SyncState
import dev.axihub.ui.LocalEnv
import dev.axihub.ui.LocalForm
import dev.axihub.ui.SystemBarIcons
import dev.axihub.ui.copied
import dev.axihub.ui.faceOf
import dev.axihub.ui.rememberNow
import dev.axihub.ui.components.ButtonKind
import dev.axihub.ui.components.ButtonSize
import dev.axihub.ui.components.NotificationCard
import dev.axihub.ui.components.Paper
import dev.axihub.ui.components.SearchField
import dev.axihub.ui.components.SearchSpinner
import dev.axihub.ui.components.StateNote
import dev.axihub.ui.components.TtAppBar
import dev.axihub.ui.components.TtButton
import dev.axihub.ui.components.TtChip
import dev.axihub.ui.components.TtDialog
import dev.axihub.ui.device.AppTile
import dev.axihub.ui.device.FaceLogic
import dev.axihub.ui.format.Format
import dev.axihub.ui.theme.Tt
import dev.axihub.ui.theme.TtIcons
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

private const val PAGE = 50

/**
 * A device's notification history (spec/android.md 4.4): search across title, text and app,
 * app chips with counts, day groups with sticky headers, read-only items ("· not cleared yet"
 * for one still showing on it). It reads this device's own copy, so it works while the source is
 * away, and says so. On the tablet the device stands in a 320 dp pane beside the list.
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun HistoryScreen(sourceId: String, hub: HubState, ss: SyncState) {
    val env = LocalEnv.current
    val form = LocalForm.current
    val c = Tt.colors
    val context = LocalContext.current
    val now = rememberNow()
    val device = hub.pairedDevice(sourceId)
    val mine = sourceId == hub.self?.id
    val name = device?.name ?: env.selfWord
    var query by rememberSaveable(sourceId) { mutableStateOf("") }
    var appId by rememberSaveable(sourceId) { mutableStateOf<String?>(null) }
    var items by remember(sourceId) { mutableStateOf(emptyList<NotificationItem>()) }
    var apps by remember(sourceId) { mutableStateOf(emptyList<History.AppEntry>()) }
    var loading by remember(sourceId) { mutableStateOf(true) }
    var exhausted by remember(sourceId) { mutableStateOf(false) }
    var confirmClear by remember { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    val filter = History.Filter(query, appId)
    val version = ss.historyVersion[sourceId] ?: 0
    SystemBarIcons(lightIcons = c.isDark)

    LaunchedEffect(sourceId, filter, version) {
        if (query.isNotBlank()) delay(200)
        loading = true
        val limit = maxOf(PAGE, items.size)
        val page = env.sync.loadNotifications(sourceId, all = true, filter = filter, beforeSeq = null, limit = limit)
        items = page
        exhausted = page.size < limit
        loading = false
    }
    LaunchedEffect(sourceId, version) {
        apps = env.sync.loadHistoryApps(sourceId).map { History.AppEntry(it.appId, it.appName, it.count.toInt()) }
    }
    fun loadOlder() = scope.launch {
        if (loading || exhausted) return@launch
        loading = true
        val more = env.sync.loadNotifications(sourceId, all = true, filter = filter, beforeSeq = History.oldestSeq(items), limit = PAGE)
        items = History.merge(items, more)
        exhausted = more.size < PAGE
        loading = false
    }

    val activeKeys = ss.activeFor(sourceId).map { it.key }.toSet()
    val days = History.groupByDay(items, now)
    val total = apps.sumOf { it.count }
    val keptDays = ss.notificationSettings?.historyDays?.toInt() ?: 30
    val away = device != null && device.state == ConnectionState.OFFLINE
    val title = if (mine) "Notification history" else "$name · history"
    val list = rememberLazyListState()
    val atEnd by remember { derivedStateOf { list.layoutInfo.visibleItemsInfo.lastOrNull()?.index?.let { it >= list.layoutInfo.totalItemsCount - 3 } ?: false } }
    LaunchedEffect(atEnd, items.size) { if (atEnd && !exhausted && items.isNotEmpty()) loadOlder() }
    val surface = if (form.tablet) c.wall else c.desk

    val listContent: @Composable () -> Unit = {
        LazyColumn(state = list, modifier = Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 24.dp)) {
            item(key = "search") {
                Column(Modifier.gutter().padding(top = 8.dp)) {
                    SearchField(query, { query = it }, if (mine) "Search this ${env.selfKind}'s notifications" else "Search $name's notifications")
                }
            }
            item(key = "chips") {
                LazyRow(
                    contentPadding = PaddingValues(horizontal = form.gutter),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    modifier = Modifier.padding(top = 8.dp),
                ) {
                    item { TtChip("All", appId == null, { appId = null }, count = total) }
                    items(apps, key = { it.appId }) { a ->
                        TtChip(a.appName, appId == a.appId, { appId = if (appId == a.appId) null else a.appId }, count = a.count, leading = {
                            AppTile(a.appId, a.appName, null, 26.dp, radius = 8.dp)
                        })
                    }
                }
            }
            if (away) item(key = "away") {
                StateNote(
                    TtIcons.Moon, "$name is away.",
                    "You're reading this ${env.selfKind}'s copy" + (device?.lastSeen?.let { ", last updated ${FaceLogic.since(it.toLong(), now)}." } ?: "."),
                    Modifier.gutter().padding(top = 12.dp),
                )
            }
            if (items.isEmpty() && !loading) item(key = "empty") {
                Paper(Modifier.gutter().padding(top = 16.dp)) {
                    Text(
                        when {
                            !filter.isEmpty -> "No notifications match “${query.trim()}”" + (apps.firstOrNull { it.appId == appId }?.let { " in ${it.appName}" } ?: "") + "."
                            mine -> "Nothing yet. Notifications from this ${env.selfKind} are kept here once notification access is on."
                            else -> "Nothing in the history yet."
                        },
                        style = Tt.type.body, color = c.ink2,
                    )
                }
            }
            for (day in days) {
                stickyHeader(key = "day-${day.key}") {
                    Text(
                        day.label, style = Tt.type.bodyStrong.copy(fontWeight = androidx.compose.ui.text.font.FontWeight(650)), color = c.ink,
                        modifier = Modifier.fillMaxWidth().background(surface).gutter().padding(top = 12.dp, bottom = 8.dp).semantics { heading() },
                    )
                }
                items(day.items, key = { "${it.key}|${it.seq}" }) { n ->
                    NotificationCard(
                        n, name, env.sync, ss, Modifier.gutter().padding(bottom = 10.dp),
                        readOnly = true, stillActive = n.state == NotificationState.ACTIVE && n.key in activeKeys, query = query,
                        onCopy = { code -> env.copied(context, "Code", code, "Code") },
                    )
                }
            }
            item(key = "foot") {
                Column(Modifier.gutter().padding(top = 8.dp)) {
                    if (loading) {
                        Row(Modifier.fillMaxWidth().padding(vertical = 12.dp), horizontalArrangement = Arrangement.Center) { SearchSpinner(size = 18.dp) }
                    } else if (!filter.isEmpty && items.isNotEmpty()) {
                        Text("${items.size}${if (!exhausted) "+" else ""} ${if (items.size == 1) "result" else "results"} in the last $keptDays days", style = Tt.type.meta, color = c.ink2)
                    }
                    if (items.isNotEmpty() && !loading) {
                        Row(Modifier.fillMaxWidth().padding(top = 12.dp), horizontalArrangement = Arrangement.End) {
                            TtButton("Clear this copy", { confirmClear = true }, kind = ButtonKind.QUIET, size = ButtonSize.SMALL, enabled = !ss.isBusy(SyncBusy.CLEAR_HISTORY))
                        }
                    }
                    Spacer(Modifier.windowInsetsBottomHeight(WindowInsets.navigationBars))
                }
            }
        }
    }

    if (form.tablet) {
        Column(Modifier.fillMaxSize().background(c.wall)) {
            TtAppBar(title = title, h1 = true, onBack = env.back, background = c.wall)
            Row(Modifier.fillMaxSize()) {
                Column(Modifier.width(320.dp).fillMaxHeight().background(c.desk).verticalScroll(rememberScrollState())) {
                    if (device != null) {
                        val (data, mode) = faceOf(device, hub, ss, now)
                        Hero(device, env.model(device), data, mode, hub, ss, now, maxW = 200.dp, maxH = 220.dp, objectsTop = 20.dp, sharedKey = null)
                    } else {
                        val selfData = FaceLogic.forSelf(env.selfWord, ss, hub.self?.id, hub.self?.status)
                        Hero(null, env.selfModel(hub.self?.id), selfData, dev.axihub.ui.device.FaceMode.Idle, hub, ss, now, maxW = 200.dp, maxH = 220.dp, objectsTop = 20.dp, name = env.selfWord)
                    }
                    Text(
                        if (mine) "Kept for $keptDays days on this ${env.selfKind}." else "Kept for $keptDays days on this ${env.selfKind}. Each device keeps its own copy, so you can read it while $name is away.",
                        style = Tt.type.meta, color = c.ink2, modifier = Modifier.padding(start = 24.dp, end = 24.dp, top = 16.dp),
                    )
                }
                Box(Modifier.weight(1f).fillMaxHeight()) { listContent() }
            }
        }
    } else {
        Column(Modifier.fillMaxSize().background(c.desk)) {
            TtAppBar(title = title, h1 = true, onBack = env.back, background = c.desk)
            listContent()
        }
    }

    if (confirmClear) {
        TtDialog(onDismiss = { confirmClear = false }, title = "Clear this copy?") {
            Text("Clear this copy?", style = Tt.type.head, color = c.ink)
            Text(
                "Deletes the copy of $name's notification history kept on this ${env.selfKind}. Notifications still showing stay, and your other devices keep their copies.",
                style = Tt.type.body, color = c.ink2, modifier = Modifier.padding(top = 10.dp),
            )
            Row(Modifier.fillMaxWidth().padding(top = 24.dp), horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.End)) {
                TtButton("Keep it", { confirmClear = false }, kind = ButtonKind.QUIET)
                TtButton("Clear", { confirmClear = false; env.sync.clearHistory(sourceId) }, kind = ButtonKind.DANGER)
            }
        }
    }
}
