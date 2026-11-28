package dev.axihub.ui.screens

import android.content.Intent
import android.graphics.BitmapFactory
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.aspectRatio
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
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.content.FileProvider
import dev.axihub.core.CoreException
import dev.axihub.core.PairedDevice
import dev.axihub.core.StorageEntry
import dev.axihub.core.StorageRoot
import dev.axihub.core.StorageRootKind
import dev.axihub.core.StorageSort
import dev.axihub.hub.HubState
import dev.axihub.sync.MediaWords
import dev.axihub.sync.PhoneBusy
import dev.axihub.sync.PhoneState
import dev.axihub.sync.SyncState
import dev.axihub.sync.Transfers
import dev.axihub.ui.LocalEnv
import dev.axihub.ui.LocalForm
import dev.axihub.ui.online
import dev.axihub.ui.components.ButtonKind
import dev.axihub.ui.components.SearchSpinner
import dev.axihub.ui.components.StateNote
import dev.axihub.ui.components.TtButton
import dev.axihub.ui.components.TtIconButton
import dev.axihub.ui.components.Segmented
import dev.axihub.ui.nav.Destination
import dev.axihub.ui.theme.Tt
import dev.axihub.ui.theme.TtIcons
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Semaphore
import kotlinx.coroutines.sync.withPermit
import kotlinx.coroutines.withContext
import java.io.File

/** How a folder is ordered (spec/phase3.md 5.1): newest first, by name, largest first. */
enum class FileOrder(val label: String, val sort: StorageSort, val descending: Boolean) {
    NEWEST("Newest first", StorageSort.MODIFIED, true),
    NAME("By name", StorageSort.NAME, false),
    LARGEST("Largest first", StorageSort.SIZE, true),
}

/** Thumbnails decoded once per device, root, path and change. */
private val thumbs = mutableStateMapOf<String, ImageBitmap?>()

/** At most six thumbnails asked for at a time; tiles that scroll away cancel theirs. */
private val thumbGate = Semaphore(6)

/**
 * Another device's folders (spec/phase3.md 5.8 on the tablet, 5.9 on the phone): the roots (a
 * device with one opens straight into it), the path as crumbs, tiles with thumbnails (asked for
 * only while a tile is on screen) or a list; tap selects a file (the round checks show on every
 * tile while something is selected) and opens a folder; the bar copies the selection here
 * (Downloads/AxiHub, through Transfers) or opens one file; Add files puts files from this device
 * into a folder that can take them. Read and copy only: nothing there is deleted or moved.
 */
@Composable
fun FilesPaper(d: PairedDevice, hub: HubState, ss: SyncState, ps: PhoneState) {
    val env = LocalEnv.current
    val form = LocalForm.current
    val c = Tt.colors
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val online = d.online(hub, ss)
    var roots by remember(d.id) { mutableStateOf<List<StorageRoot>?>(null) }
    var problem by remember(d.id) { mutableStateOf<String?>(null) }
    val hints = LocalRenderHints.current
    var root by rememberSaveable(d.id) { mutableStateOf(hints["files.root"]) }
    var path by rememberSaveable(d.id) { mutableStateOf(hints["files.path"].orEmpty()) }
    var order by rememberSaveable { mutableStateOf(FileOrder.NEWEST) }
    var grid by rememberSaveable { mutableStateOf(true) }
    val selected = remember(d.id, root, path) { mutableStateListOf<String>().apply { hints["files.selected"]?.split('|')?.filter { it.isNotEmpty() }?.let { addAll(it) } } }
    var tries by remember { mutableStateOf(0) }

    LaunchedEffect(d.id, online, tries) {
        if (!online) return@LaunchedEffect
        problem = null
        try {
            val r = env.phone.roots(d.id)
            roots = r
            if (r.size == 1 && root == null) root = r.first().id
        } catch (e: CoreException) {
            problem = e.message
        }
    }

    val pickUpload = rememberLauncherForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) { uris ->
        val target = root ?: return@rememberLauncherForActivityResult
        if (uris.isEmpty()) return@rememberLauncherForActivityResult
        scope.launch {
            // The core sends files by path: the chosen ones are copied into app storage first.
            val batch = env.phone.newUploadBatch() ?: return@launch
            val local = withContext(Dispatchers.IO) { copyForUpload(context, uris, batch) }
            if (local.isEmpty()) {
                withContext(Dispatchers.IO) { env.phone.discardUpload(batch) }
                env.snack.show("AxiHub could not read the chosen files"); return@launch
            }
            val folder = path.substringAfterLast('/').ifEmpty { roots?.firstOrNull { it.id == target }?.name ?: "that folder" }
            env.phone.upload(d.id, target, path, batch, local.map { it.path }) { t ->
                if (t != null) env.snack.show("Putting ${if (local.size == 1) local.first().name else "${local.size} files"} in $folder · On ${d.name}. It's in Transfers too.", "Transfers") { env.open(Destination.Transfers) }
            }
        }
    }

    Column(Modifier.fillMaxSize()) {
        when {
            !online -> AsleepFiles(d)
            problem != null -> NotShared(d, problem!!) { tries++ }
            roots == null -> Loading("Asking ${d.name} for its folders…")
            root == null -> RootsList(d, roots!!) { root = it; path = "" }
            else -> {
                val r = roots!!.first { it.id == root }
                Toolbar(d, roots!!, r, path, order, grid, onCrumb = { rootId, p -> if (rootId == null) { root = null; path = "" } else path = p },
                    onOrder = { order = it }, onGrid = { grid = it }, onAdd = { pickUpload.launch(arrayOf("*/*")) })
                if (r.kind == StorageRootKind.FOLDER && roots!!.any { it.id == "photos" || it.id == "music" }) {
                    StateNote(
                        TtIcons.Lock, "${d.name} shows only photos, videos and music.",
                        "To browse every folder, allow it on ${d.name}: Settings › Apps › Special app access › All files access › AxiHub.",
                        Modifier.padding(horizontal = if (form.tablet) 24.dp else 16.dp, vertical = 8.dp),
                    )
                }
                Box(Modifier.weight(1f).fillMaxWidth()) {
                    Folder(d, r, path, order, grid, selected, onOpen = { path = it; selected.clear() })
                    if (selected.isNotEmpty()) {
                        SelectionBar(
                            d, selected.size,
                            canOpen = selected.size == 1,
                            busy = ps.isBusy(PhoneBusy.fetch(d.id)),
                            onOpen = { openRemote(context, env, d, r.id, selected.first()) },
                            onCopy = {
                                val n = selected.size
                                env.phone.copyHere(d.id, r.id, selected.toList()) { }
                                env.snack.show("Copying ${if (n == 1) "1 file" else "$n files"} to Downloads/AxiHub", "Transfers") { env.open(Destination.Transfers) }
                                selected.clear()
                            },
                            onClear = { selected.clear() },
                            modifier = Modifier.align(Alignment.BottomCenter).windowInsetsPadding(WindowInsets.navigationBars).padding(bottom = 16.dp),
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun Loading(text: String) {
    Row(Modifier.fillMaxWidth().padding(24.dp), verticalAlignment = Alignment.CenterVertically) {
        SearchSpinner()
        Spacer(Modifier.width(10.dp))
        Text(text, style = Tt.type.body, color = Tt.colors.ink2)
    }
}

@Composable
private fun AsleepFiles(d: PairedDevice) {
    val c = Tt.colors
    Column(Modifier.fillMaxSize().padding(32.dp), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.Center) {
        Box(Modifier.size(64.dp).clip(Tt.r18).background(c.paper2), contentAlignment = Alignment.Center) {
            Icon(TtIcons.Moon, null, tint = c.ink2, modifier = Modifier.size(28.dp))
        }
        Text("${d.name} is asleep", style = Tt.type.title, color = c.ink, modifier = Modifier.padding(top = 16.dp))
        Text("Its files stay on it, so browsing needs it awake. It reconnects by itself when it wakes.", style = Tt.type.body, color = c.ink2, modifier = Modifier.padding(top = 6.dp).widthIn(max = 420.dp), textAlign = androidx.compose.ui.text.style.TextAlign.Center)
    }
}

@Composable
private fun NotShared(d: PairedDevice, why: String, onRetry: () -> Unit) {
    val c = Tt.colors
    Column(Modifier.fillMaxSize().padding(32.dp), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.Center) {
        Box(Modifier.size(64.dp).clip(Tt.r18).background(c.paper2), contentAlignment = Alignment.Center) {
            Icon(TtIcons.Folder, null, tint = c.ink2, modifier = Modifier.size(28.dp))
        }
        Text("${d.name} isn't sharing its files", style = Tt.type.title, color = c.ink, modifier = Modifier.padding(top = 16.dp))
        Text(
            "On ${d.name}, open AxiHub › Settings and turn on Let your devices browse this ${dev.axihub.ui.format.Words.kindWord(d.deviceType)}.",
            style = Tt.type.body, color = c.ink2, modifier = Modifier.padding(top = 6.dp).widthIn(max = 440.dp), textAlign = androidx.compose.ui.text.style.TextAlign.Center,
        )
        Text(why, style = Tt.type.meta, color = c.ink2, modifier = Modifier.padding(top = 8.dp))
        TtButton("Try again", onRetry, modifier = Modifier.padding(top = 16.dp), onPaper = true)
    }
}

/** The roots as cards (spec/phase3.md 5.1): their kind, whether they take files, and the space left. */
@Composable
private fun RootsList(d: PairedDevice, roots: List<StorageRoot>, onOpen: (String) -> Unit) {
    val c = Tt.colors
    LazyVerticalGrid(GridCells.Adaptive(280.dp), contentPadding = PaddingValues(20.dp), horizontalArrangement = Arrangement.spacedBy(12.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
        items(roots, key = { it.id }) { r ->
            Column(Modifier.fillMaxWidth().clip(Tt.r18).background(c.paper2).clickable(role = Role.Button, onClickLabel = "Open") { onOpen(r.id) }.padding(16.dp)) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Box(Modifier.size(44.dp).clip(Tt.r12).background(c.paper), contentAlignment = Alignment.Center) {
                        Icon(when (r.kind) { StorageRootKind.INTERNAL -> TtIcons.Device; StorageRootKind.REMOVABLE -> TtIcons.Card; StorageRootKind.FOLDER -> TtIcons.Folder }, null, tint = c.ink2, modifier = Modifier.size(22.dp))
                    }
                    Spacer(Modifier.width(12.dp))
                    Column {
                        Text(r.name, style = Tt.type.bodyStrong.copy(fontSize = 16.sp, fontWeight = FontWeight(650)), color = c.ink)
                        Text(if (r.writable) "You can add files" else "Read only", style = Tt.type.meta, color = c.ink2)
                    }
                }
                val total = r.total?.toLong()
                val free = r.free?.toLong()
                if (total != null && free != null && total > 0) {
                    Box(Modifier.padding(top = 14.dp).fillMaxWidth().height(6.dp).clip(Tt.pill).background(c.paper3)) {
                        Box(Modifier.fillMaxWidth(((total - free).toFloat() / total).coerceIn(0f, 1f)).height(6.dp).background(c.ink2))
                    }
                    Text("${Transfers.size(free)} free of ${Transfers.size(total)}", style = Tt.type.meta.copy(fontFeatureSettings = "tnum"), color = c.ink2, modifier = Modifier.padding(top = 6.dp))
                }
            }
        }
    }
}

/** The path as crumbs, then the order, grid or list, and Add files. */
@Composable
private fun Toolbar(
    d: PairedDevice, roots: List<StorageRoot>, r: StorageRoot, path: String, order: FileOrder, grid: Boolean,
    onCrumb: (String?, String) -> Unit, onOrder: (FileOrder) -> Unit, onGrid: (Boolean) -> Unit, onAdd: () -> Unit,
) {
    val c = Tt.colors
    val form = LocalForm.current
    var menu by remember { mutableStateOf(false) }
    Column {
        Row(Modifier.fillMaxWidth().padding(start = if (form.tablet) 16.dp else 8.dp, end = 12.dp, top = 12.dp, bottom = 8.dp), verticalAlignment = Alignment.CenterVertically) {
            Row(Modifier.weight(1f).horizontalScroll(rememberScrollState()), verticalAlignment = Alignment.CenterVertically) {
                val parts = if (path.isEmpty()) emptyList() else path.split('/')
                if (roots.size > 1) {
                    Crumb(r.name, current = parts.isEmpty()) { if (parts.isEmpty()) onCrumb(null, "") else onCrumb(r.id, "") }
                } else {
                    Crumb(r.name, current = parts.isEmpty()) { onCrumb(r.id, "") }
                }
                parts.forEachIndexed { i, name ->
                    Icon(TtIcons.Chev, null, tint = c.ink3, modifier = Modifier.size(14.dp))
                    Crumb(name, current = i == parts.lastIndex) { onCrumb(r.id, parts.take(i + 1).joinToString("/")) }
                }
            }
            if (form.tablet) {
                Box {
                    TtButton(order.label, { menu = true }, kind = ButtonKind.QUIET, icon = TtIcons.Sort)
                    DropdownMenu(menu, { menu = false }) {
                        for (o in FileOrder.entries) DropdownMenuItem(text = { Text(o.label, style = Tt.type.body) }, onClick = { onOrder(o); menu = false })
                    }
                }
                Segmented(listOf(true, false), grid, label = { if (it) "Grid" else "List" }, onSelect = onGrid, modifier = Modifier.padding(horizontal = 8.dp))
            } else {
                Box {
                    TtIconButton(TtIcons.Sort, "Order: ${order.label}", { menu = true })
                    DropdownMenu(menu, { menu = false }) {
                        for (o in FileOrder.entries) DropdownMenuItem(text = { Text(o.label, style = Tt.type.body) }, onClick = { onOrder(o); menu = false })
                        DropdownMenuItem(text = { Text(if (grid) "Show as a list" else "Show as a grid", style = Tt.type.body) }, onClick = { onGrid(!grid); menu = false })
                    }
                }
            }
            TtIconButton(
                TtIcons.Upload, if (r.writable) "Add files to this folder" else "This folder can't take files from here", onAdd, enabled = r.writable,
            )
        }
        Box(Modifier.fillMaxWidth().height(1.dp).background(c.paperLine))
    }
}

@Composable
private fun Crumb(text: String, current: Boolean, onClick: () -> Unit) {
    Text(
        text, style = Tt.type.bodyStrong, color = if (current) Tt.colors.ink else Tt.colors.ink2, maxLines = 1, overflow = TextOverflow.Ellipsis,
        modifier = Modifier.widthIn(max = 220.dp).heightIn(min = 48.dp).clip(Tt.pill).clickable(role = Role.Button, enabled = !current, onClick = onClick).padding(horizontal = 10.dp, vertical = 13.dp),
    )
}

/** One folder: the grid of tiles (or the list), paged by the core's cursor. */
@Composable
private fun Folder(d: PairedDevice, r: StorageRoot, path: String, order: FileOrder, grid: Boolean, selected: MutableList<String>, onOpen: (String) -> Unit) {
    val env = LocalEnv.current
    val c = Tt.colors
    val entries = remember(d.id, r.id, path, order) { mutableStateListOf<StorageEntry>() }
    var next by remember(d.id, r.id, path, order) { mutableStateOf<String?>(null) }
    var loading by remember(d.id, r.id, path, order) { mutableStateOf(true) }
    var slow by remember(d.id, r.id, path, order) { mutableStateOf(false) }
    var error by remember(d.id, r.id, path, order) { mutableStateOf<String?>(null) }
    LaunchedEffect(d.id, r.id, path, order) {
        val slowJob = launch { delay(300); slow = true }
        try {
            val l = env.phone.list(d.id, r.id, path, null, order.sort, order.descending)
            entries.addAll(l.entries); next = l.next
        } catch (e: CoreException) {
            error = e.message
            env.snack.show("Couldn't open ${path.substringAfterLast('/').ifEmpty { r.name }} on ${d.name} · ${e.message}", "Try again") { }
        } finally {
            slowJob.cancel(); loading = false
        }
    }
    val state = rememberLazyGridState()
    val atEnd by remember { derivedStateOf { state.layoutInfo.visibleItemsInfo.lastOrNull()?.index?.let { it >= state.layoutInfo.totalItemsCount - 6 } == true } }
    LaunchedEffect(atEnd, next) {
        val cursor = next ?: return@LaunchedEffect
        if (!atEnd) return@LaunchedEffect
        runCatching { env.phone.list(d.id, r.id, path, cursor, order.sort, order.descending) }.onSuccess { entries.addAll(it.entries); next = it.next }
    }
    when {
        loading && slow -> Loading("Opening ${path.substringAfterLast('/').ifEmpty { r.name }} on ${d.name}…")
        loading -> Unit
        error != null -> Unit
        entries.isEmpty() -> Column(Modifier.fillMaxSize().padding(32.dp), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.Center) {
            Icon(TtIcons.Folder, null, tint = c.ink3, modifier = Modifier.size(28.dp))
            Text("This folder is empty", style = Tt.type.title, color = c.ink, modifier = Modifier.padding(top = 10.dp))
            Text(if (r.writable) "Add files to put them in ${path.substringAfterLast('/').ifEmpty { r.name }} on ${d.name}." else "Nothing to show here.", style = Tt.type.body, color = c.ink2, modifier = Modifier.padding(top = 4.dp))
        }
        else -> {
            val form = LocalForm.current
            LazyVerticalGrid(
                if (grid) GridCells.Adaptive(150.dp) else GridCells.Fixed(1), state = state,
                contentPadding = PaddingValues(start = if (form.tablet) 20.dp else 16.dp, end = if (form.tablet) 20.dp else 16.dp, top = 12.dp, bottom = 120.dp),
                horizontalArrangement = Arrangement.spacedBy(if (grid) 10.dp else 0.dp), verticalArrangement = Arrangement.spacedBy(if (grid) 10.dp else 0.dp),
            ) {
                // Newest first groups files by day, folders first in their own group (spec/phase3.md 5.2).
                val folders = entries.filter { it.dir }
                val files = entries.filter { !it.dir }
                val now = System.currentTimeMillis()
                val groups: List<Pair<String?, List<StorageEntry>>> = if (order == FileOrder.NEWEST && grid) {
                    listOfNotNull(folders.takeIf { it.isNotEmpty() }?.let { "Folders" to it }) +
                        files.groupBy { dev.axihub.sync.History.dayKey(it.modified.toLong(), java.util.TimeZone.getDefault()) }.map { (_, l) -> dev.axihub.sync.History.dayLabel(l.first().modified.toLong(), now) to l }
                } else listOf(null to (folders + files))
                for ((label, list) in groups) {
                    if (label != null && groups.size > 1) item(span = { GridItemSpan(maxLineSpan) }, key = "h:$label") {
                        Text(label, style = Tt.type.meta.copy(fontSize = 13.5.sp, fontWeight = FontWeight(650)), color = c.ink2, modifier = Modifier.padding(top = 8.dp, bottom = 2.dp))
                    }
                    items(list, key = { it.path }) { e ->
                        val sel = e.path in selected
                        val tap = {
                            if (e.dir && selected.isEmpty()) onOpen(e.path)
                            else if (!e.dir) { if (sel) selected.remove(e.path) else selected.add(e.path) }
                        }
                        if (grid) Tile(d, r, e, sel, selected.isNotEmpty(), tap) else ListEntry(d, r, e, sel, tap)
                    }
                }
            }
        }
    }
}

/** A file's thumbnail, asked for while its tile is on screen (at twice the tile's size), else null. */
@Composable
private fun thumbnail(d: PairedDevice, r: StorageRoot, e: StorageEntry, px: Int): ImageBitmap? {
    val env = LocalEnv.current
    if (!e.thumbnail) return null
    val key = "${d.id}|${r.id}|${e.path}|${e.modified}|$px"
    val bmp by produceState(thumbs[key], key) {
        if (!thumbs.containsKey(key)) {
            val path = thumbGate.withPermit { env.phone.thumbnail(d.id, r.id, e.path, px) }
            val loaded = path?.let { p -> withContext(Dispatchers.IO) { runCatching { BitmapFactory.decodeFile(p)?.asImageBitmap() }.getOrNull() } }
            thumbs[key] = loaded
            value = loaded
        }
    }
    return bmp
}

@Composable
private fun Tile(d: PairedDevice, r: StorageRoot, e: StorageEntry, sel: Boolean, selecting: Boolean, onTap: () -> Unit) {
    val c = Tt.colors
    val form = LocalForm.current
    val ground = if (form.tablet) c.paper else c.paper
    val now = System.currentTimeMillis()
    Column(
        Modifier
            .fillMaxWidth()
            .clip(Tt.r14)
            .background(if (sel) c.accentSoft else ground)
            .then(if (sel) Modifier.border(1.5.dp, c.accent, Tt.r14) else Modifier)
            .clickable(role = Role.Button, onClickLabel = if (e.dir) "Open" else if (sel) "Unselect" else "Select", onClick = onTap)
            .semantics { contentDescription = tileLabel(e, now); selected = sel }
            .padding(start = 6.dp, end = 6.dp, top = 6.dp, bottom = 8.dp),
    ) {
        Box(Modifier.fillMaxWidth().aspectRatio(4f / 3f).clip(RoundedCornerShape(10.dp)).background(c.paper2), contentAlignment = Alignment.Center) {
            val img = thumbnail(d, r, e, 320)
            if (img != null) Image(img, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
            else Icon(if (e.dir) TtIcons.Folder else if (e.mime?.startsWith("image/") == true) TtIcons.Image else TtIcons.File, null, tint = c.ink2, modifier = Modifier.size(30.dp))
            e.durationMs?.let { ms ->
                Text(
                    MediaWords.clock(ms.toLong()), style = Tt.type.metaStrong.copy(fontFeatureSettings = "tnum"), color = Color.White,
                    modifier = Modifier.align(Alignment.BottomEnd).padding(6.dp).clip(Tt.pill).background(Color.Black.copy(alpha = 0.62f)).padding(horizontal = 7.dp, vertical = 2.dp),
                )
            }
            if (selecting && !e.dir) {
                Box(
                    Modifier.align(Alignment.TopStart).padding(6.dp).size(24.dp).clip(CircleShape)
                        .background(if (sel) c.accent else Color.White.copy(alpha = 0.85f))
                        .border(1.5.dp, if (sel) c.accent else Color.Black.copy(alpha = 0.25f), CircleShape),
                    contentAlignment = Alignment.Center,
                ) { if (sel) Icon(TtIcons.Check, null, tint = c.onAccent, modifier = Modifier.size(16.dp)) }
            }
        }
        Text(e.name, style = Tt.type.bodyStrong.copy(fontSize = 13.5.sp, fontWeight = FontWeight(560)), color = c.ink, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(top = 8.dp, start = 2.dp))
        Text(sizeLine(e, now), style = Tt.type.meta.copy(fontFeatureSettings = "tnum"), color = c.ink2, maxLines = 1, modifier = Modifier.padding(start = 2.dp))
    }
}

@Composable
private fun ListEntry(d: PairedDevice, r: StorageRoot, e: StorageEntry, sel: Boolean, onTap: () -> Unit) {
    val c = Tt.colors
    val now = System.currentTimeMillis()
    Row(
        Modifier.fillMaxWidth().heightIn(min = 56.dp).clip(Tt.r12).background(if (sel) c.accentSoft else Color.Transparent)
            .clickable(role = Role.Button, onClick = onTap).semantics { contentDescription = tileLabel(e, now); selected = sel }.padding(horizontal = 8.dp, vertical = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(Modifier.size(40.dp).clip(RoundedCornerShape(8.dp)).background(c.paper2), contentAlignment = Alignment.Center) {
            val img = thumbnail(d, r, e, 96)
            if (img != null) Image(img, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
            else Icon(if (e.dir) TtIcons.Folder else TtIcons.File, null, tint = c.ink2, modifier = Modifier.size(20.dp))
        }
        Spacer(Modifier.width(12.dp))
        Text(e.name, style = Tt.type.bodyStrong, color = c.ink, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
        Text(sizeLine(e, now), style = Tt.type.meta.copy(fontFeatureSettings = "tnum"), color = c.ink2, modifier = Modifier.padding(start = 12.dp))
        if (sel) Icon(TtIcons.Check, null, tint = c.accent, modifier = Modifier.padding(start = 8.dp).size(18.dp))
    }
}

private fun sizeLine(e: StorageEntry, now: Long): String =
    if (e.dir) "Folder · ${dev.axihub.sync.Texts.listTime(e.modified.toLong(), now)}" else Transfers.size(e.size.toLong())

private fun tileLabel(e: StorageEntry, now: Long): String =
    if (e.dir) "${e.name}, folder" else "${e.name}, ${Transfers.size(e.size.toLong())}, ${dev.axihub.sync.Texts.listTime(e.modified.toLong(), now)}"

/** The floating bar over the folder while something is selected (spec/phase3.md 5.3, 5.8). */
@Composable
private fun SelectionBar(d: PairedDevice, count: Int, canOpen: Boolean, busy: Boolean, onOpen: () -> Unit, onCopy: () -> Unit, onClear: () -> Unit, modifier: Modifier) {
    val env = LocalEnv.current
    val c = Tt.colors
    Row(
        modifier.shadow(16.dp, Tt.pill, ambientColor = c.popShadow, spotColor = c.popShadow).clip(Tt.pill).background(c.paper).padding(start = 20.dp, end = 6.dp, top = 6.dp, bottom = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text("$count selected", style = Tt.type.bodyStrong, color = c.ink)
        Spacer(Modifier.width(10.dp))
        if (canOpen) TtButton("Open", onOpen, kind = ButtonKind.QUIET)
        TtButton("Copy to this ${env.selfKind}", onCopy, kind = ButtonKind.PRIMARY, icon = TtIcons.Download, busy = busy)
        TtIconButton(TtIcons.Close, "Clear the selection", onClear)
    }
}

/** Fetches one file for a quick look (at most 256 MiB, docs/10) and opens it with the app Android picks. */
private fun openRemote(context: android.content.Context, env: dev.axihub.ui.Env, d: PairedDevice, root: String, path: String) {
    env.snack.show("Getting ${path.substringAfterLast('/')} from ${d.name}…")
    kotlinx.coroutines.MainScope().launch {
        try {
            val local = env.phone.openFile(d.id, root, path)
            val f = File(local)
            val uri = FileProvider.getUriForFile(context, "${context.packageName}.files", f)
            val mime = dev.axihub.source.StoragePaths.mimeOf(f.name) ?: "*/*"
            context.startActivity(Intent(Intent.ACTION_VIEW).setDataAndType(uri, mime).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK))
        } catch (e: CoreException) {
            env.snack.show(if ((e.message ?: "").contains("256")) "Too big to look at here. Copy it instead." else "Couldn't open it · ${e.message}")
        } catch (e: Exception) {
            env.snack.show("No app here opens this kind of file. Copy it instead.")
        }
    }
}

/** Copies picked files into an upload batch (cache/upload), where the core can read them by path. */
private fun copyForUpload(context: android.content.Context, uris: List<android.net.Uri>, dir: File): List<File> {
    return uris.mapNotNull { uri ->
        runCatching {
            val name = context.contentResolver.query(uri, arrayOf(android.provider.OpenableColumns.DISPLAY_NAME), null, null, null)?.use { c -> if (c.moveToFirst()) c.getString(0) else null }
                ?.let { dev.axihub.source.StoragePaths.safeName(it) } ?: "file"
            val out = File(dir, dev.axihub.source.StoragePaths.uniqueName(name) { File(dir, it).exists() })
            context.contentResolver.openInputStream(uri)?.use { input -> out.outputStream().use { input.copyTo(it) } } ?: return@runCatching null
            out
        }.getOrNull()
    }
}

