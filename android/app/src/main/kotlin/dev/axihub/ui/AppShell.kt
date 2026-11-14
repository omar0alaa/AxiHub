package dev.axihub.ui

import android.app.Activity
import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.layout.windowInsetsTopHeight
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Snackbar
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.PathOperation
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.core.view.WindowCompat
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.axihub.core.ConnectionState
import dev.axihub.core.DeviceType
import dev.axihub.hub.HubController
import dev.axihub.hub.HubPhase
import dev.axihub.hub.HubState
import dev.axihub.hub.LocalPrefs
import dev.axihub.ui.components.AxiIconButton
import dev.axihub.ui.components.BrandMark
import dev.axihub.ui.components.Lamp
import dev.axihub.ui.components.LocalExpanded
import dev.axihub.ui.components.LocalWidePage
import dev.axihub.ui.components.MockStrip
import dev.axihub.sync.DeviceTab
import dev.axihub.sync.SyncController
import dev.axihub.sync.SyncState
import dev.axihub.ui.screens.NotificationAppsPage
import androidx.compose.ui.draw.clip
import dev.axihub.ui.format.Format
import dev.axihub.ui.nav.Destination
import dev.axihub.ui.nav.Navigation
import dev.axihub.ui.screens.AddDevicePage
import dev.axihub.ui.screens.DevicePage
import dev.axihub.ui.screens.LogPage
import dev.axihub.ui.screens.PairingPrompt
import dev.axihub.ui.screens.SelfPage
import dev.axihub.ui.screens.SettingsPage
import dev.axihub.ui.screens.SetupPage
import dev.axihub.ui.screens.rememberRestrictions
import dev.axihub.ui.theme.Axi
import dev.axihub.ui.theme.AxiIcons
import dev.axihub.ui.theme.tabular
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.StateFlow

/** How wide the window is: phone list-and-page, tablet with a compact or a full rail. */
enum class Layout { COMPACT, MEDIUM, EXPANDED }

/** The current time, ticking every [intervalMs], for "2 min ago" and countdowns. */
@Composable
fun rememberNow(intervalMs: Long = 5_000): Long {
    var now by remember { mutableLongStateOf(System.currentTimeMillis()) }
    LaunchedEffect(intervalMs) {
        while (true) {
            now = System.currentTimeMillis()
            delay(intervalMs)
        }
    }
    return now
}

@Composable
fun AppRoot(controller: HubController, sync: SyncController, prefs: LocalPrefs, openRequests: StateFlow<Destination?>, onRequestHandled: () -> Unit) {
    val state by controller.state.collectAsStateWithLifecycle()
    val ss by sync.state.collectAsStateWithLifecycle()
    val snackbar = remember { SnackbarHostState() }
    LaunchedEffect(controller) {
        controller.notices.collect { snackbar.showSnackbar(it.text) }
    }

    BoxWithConstraints(Modifier.fillMaxSize().background(Axi.colors.ground)) {
        val layout = when {
            maxWidth < 600.dp -> Layout.COMPACT
            maxWidth < 880.dp -> Layout.MEDIUM
            else -> Layout.EXPANDED
        }
        val compact = layout == Layout.COMPACT

        var stackCodes by rememberSaveable {
            val start = Navigation.initial(compact).let { if (!prefs.setupSeen) it + Destination.Setup else it }
            mutableStateOf(ArrayList(start.map { it.encode() }))
        }
        val stack = stackCodes.mapNotNull { Destination.decode(it) }
        // Effects and callbacks read the stack as it is when they run, not as it was composed:
        // a deep link opened in the first frame must not be undone by another effect of that frame.
        fun current() = stackCodes.mapNotNull { Destination.decode(it) }
        fun setStack(s: List<Destination>) {
            stackCodes = ArrayList(s.map { it.encode() })
        }
        fun open(d: Destination) = setStack(Navigation.open(current(), d, compact))

        // Rotation or a split screen can change the layout; the page stays.
        LaunchedEffect(compact) { setStack(Navigation.adapt(current(), compact)) }
        // A device that is no longer paired loses its page.
        val pairedIds = state.paired.map { it.id }.toSet()
        LaunchedEffect(pairedIds, state.running) {
            if (state.running && state.self != null) setStack(Navigation.reconcile(current(), pairedIds, compact))
        }
        val request by openRequests.collectAsStateWithLifecycle()
        LaunchedEffect(request) {
            request?.let {
                open(it)
                onRequestHandled()
            }
        }

        val top = stack.lastOrNull() ?: Destination.Home
        // Pairing is open while the pairing page shows (contract: set_pairing_open).
        LaunchedEffect(top) { controller.setPairingScreenVisible(top == Destination.AddDevice) }
        DisposableEffect(Unit) { onDispose { controller.setPairingScreenVisible(false) } }

        val activity = LocalContext.current as? Activity
        BackHandler(enabled = Navigation.back(stack, compact) != null) {
            Navigation.back(current(), compact)?.let { setStack(it) }
        }

        StatusBarIcons(onRail = compact && top == Destination.Home)

        val restrictions = rememberRestrictions(state, prefs)
        val page: @Composable (Destination) -> Unit = { d ->
            Page(
                d, state, controller, ss, sync, prefs, restrictions.restricted, ::open,
                onTab = { id, tab -> setStack(Navigation.switchTab(current(), id, tab)) },
                onDone = { Navigation.back(current(), compact)?.let { setStack(it) } ?: activity?.finish() },
            )
        }
        val demoStrip: @Composable () -> Unit = { if (ss.demo) MockStrip(onTurnOff = { sync.setDemo(false) }) }

        if (compact) {
            AnimatedContent(
                targetState = top,
                transitionSpec = { fadeIn(tween(180)) togetherWith fadeOut(tween(120)) },
                label = "page",
                // A device's tabs are one page: switching them does not fade the page.
                contentKey = { it.place },
            ) { d ->
                if (d == Destination.Home) {
                    HomeRack(state, restrictions.restricted, onOpen = ::open, demoStrip = demoStrip)
                } else {
                    Column(Modifier.fillMaxSize().background(Axi.colors.ground)) {
                        TopBar(title = shortTitle(d, state), onBack = { Navigation.back(current(), compact)?.let { setStack(it) } })
                        demoStrip()
                        CompositionLocalPage(wide = false, expanded = false) { page(d) }
                    }
                }
            }
        } else {
            Column(Modifier.fillMaxSize()) {
                // The status bar sits on page ground across the full width, so its icons stay
                // readable over the dark rail.
                Spacer(Modifier.fillMaxWidth().windowInsetsTopHeight(WindowInsets.statusBars).background(Axi.colors.ground))
                Row(Modifier.fillMaxSize()) {
                    Rail(
                        state = state,
                        selected = Navigation.selected(stack),
                        compactRail = layout == Layout.MEDIUM,
                        restricted = restrictions.restricted,
                        onOpen = ::open,
                    )
                    Column(Modifier.weight(1f).fillMaxHeight()) {
                        demoStrip()
                        BoxWithConstraints(Modifier.weight(1f).fillMaxWidth()) {
                            CompositionLocalPage(wide = maxWidth >= 560.dp, expanded = true) {
                                AnimatedContent(
                                    targetState = top,
                                    transitionSpec = { fadeIn(tween(160)) togetherWith fadeOut(tween(100)) },
                                    label = "page",
                                    contentKey = { it.place },
                                ) { d -> page(d) }
                            }
                        }
                    }
                }
            }
        }

        // An incoming request (or a compare step started elsewhere) over any page.
        val prompt = state.awaitingAnswer.firstOrNull { entry ->
            !(top == Destination.AddDevice && entry.session.direction == dev.axihub.core.PairingDirection.OUTGOING)
        }
        if (prompt != null) {
            PairingPrompt(prompt, state, controller)
        }

        SnackbarHost(
            snackbar,
            Modifier.align(Alignment.BottomCenter).windowInsetsPadding(WindowInsets.navigationBars).padding(16.dp),
        ) { data ->
            Snackbar(data, containerColor = Axi.colors.ink, contentColor = Axi.colors.ground, shape = Axi.md)
        }
    }
}

@Composable
private fun CompositionLocalPage(wide: Boolean, expanded: Boolean, content: @Composable () -> Unit) {
    androidx.compose.runtime.CompositionLocalProvider(LocalWidePage provides wide, LocalExpanded provides expanded) { content() }
}

@Composable
private fun Page(
    d: Destination,
    state: HubState,
    controller: HubController,
    ss: SyncState,
    sync: SyncController,
    prefs: LocalPrefs,
    restricted: Boolean,
    open: (Destination) -> Unit,
    onTab: (String, DeviceTab) -> Unit,
    onDone: () -> Unit,
) {
    when (d) {
        Destination.Home, Destination.ThisDevice -> SelfPage(state, controller, ss, restricted, open)
        is Destination.Device -> state.pairedDevice(d.id)?.let { DevicePage(it, d.tab, { tab -> onTab(d.id, tab) }, state, controller, sync, ss) }
            ?: Box(Modifier.fillMaxSize())
        Destination.AddDevice -> AddDevicePage(state, controller, open)
        Destination.Log -> LogPage(controller)
        Destination.Settings -> SettingsPage(state, controller, ss, sync, prefs, open)
        Destination.Setup -> SetupPage(state, ss, prefs, controller, onDone)
        Destination.NotificationApps -> NotificationAppsPage(ss, sync)
    }
}

private fun shortTitle(d: Destination, state: HubState): String = when (d) {
    Destination.Home -> "AxiHub"
    Destination.ThisDevice -> "This device"
    is Destination.Device -> state.pairedDevice(d.id)?.name ?: "Device"
    Destination.AddDevice -> "Add a device"
    Destination.Log -> "Activity log"
    Destination.Settings -> "Settings"
    Destination.Setup -> "Setup"
    Destination.NotificationApps -> "Apps that notify"
}

/** Light status-bar icons over the lacquer rack, dark ones over the page (in light mode). */
@Composable
private fun StatusBarIcons(onRail: Boolean) {
    val view = LocalView.current
    val dark = Axi.colors.isDark
    SideEffect {
        val window = (view.context as? Activity)?.window ?: return@SideEffect
        WindowCompat.getInsetsController(window, view).isAppearanceLightStatusBars = !dark && !onRail
    }
}

@Composable
private fun TopBar(title: String, onBack: () -> Unit) {
    Row(
        Modifier
            .fillMaxWidth()
            .background(Axi.colors.ground)
            .windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Top + WindowInsetsSides.Horizontal))
            .height(56.dp)
            .padding(horizontal = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        AxiIconButton(AxiIcons.ArrowLeft, "Back", onBack)
        Text(title, style = Axi.type.title, color = Axi.colors.ink, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(start = 4.dp))
    }
}

// ---- The rack: the lacquer rail of device slots ----

private data class SlotModel(
    val key: Destination,
    val name: String,
    val line: String,
    val type: DeviceType?,
    val icon: ImageVector,
    val lamp: ConnectionState?,
)

@Composable
private fun deviceSlots(state: HubState, now: Long): List<SlotModel> {
    val self = state.self
    val selfLamp = when (state.phase) {
        HubPhase.Running -> ConnectionState.ONLINE
        HubPhase.Starting -> ConnectionState.CONNECTING
        else -> ConnectionState.OFFLINE
    }
    val selfLine = when (state.phase) {
        HubPhase.Running -> "This device"
        HubPhase.Starting -> "This device · starting"
        HubPhase.Stopping -> "This device · stopping"
        HubPhase.Off -> "This device · hub off"
        is HubPhase.Failed -> "This device · hub stopped"
    }
    val type = self?.deviceType ?: DeviceType.PHONE
    return listOf(SlotModel(Destination.ThisDevice, self?.name ?: "This device", selfLine, type, AxiIcons.device(type), selfLamp)) +
        state.paired.map { d ->
            SlotModel(Destination.Device(d.id), d.name, Format.slotLine(d, now), d.deviceType, AxiIcons.device(d.deviceType), d.state)
        }
}

private val utilitySlots = listOf(
    Triple(Destination.AddDevice, "Add device", AxiIcons.Plus),
    Triple(Destination.Log, "Activity log", AxiIcons.Log),
    Triple(Destination.Settings, "Settings", AxiIcons.Settings),
)

/** The phone's home: the whole screen is the rack, one slot per device, then the utilities. */
@Composable
private fun HomeRack(state: HubState, restricted: Boolean, onOpen: (Destination) -> Unit, demoStrip: @Composable () -> Unit) {
    val c = Axi.colors
    val now = rememberNow()
    Column(
        Modifier
            .fillMaxSize()
            .background(c.rail)
            .verticalScroll(rememberScrollState())
            .windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Top + WindowInsetsSides.Horizontal + WindowInsetsSides.Bottom))
            .padding(horizontal = 12.dp),
    ) {
        Row(Modifier.padding(start = 8.dp, top = 20.dp, bottom = 20.dp), verticalAlignment = Alignment.CenterVertically) {
            BrandMark(size = 28.dp, lit = state.running)
            Spacer(Modifier.width(10.dp))
            Text("AxiHub", style = Axi.type.heading, color = c.railInk)
        }
        Box(Modifier.padding(bottom = 12.dp).clip(Axi.md)) { demoStrip() }
        if (restricted) {
            RestrictedSlot(onClick = { onOpen(Destination.Setup) })
            Spacer(Modifier.height(12.dp))
        }
        val slots = deviceSlots(state, now)
        slots.forEachIndexed { i, s ->
            RackSlot(s, selected = false, onClick = { onOpen(s.key) }, fullWidth = true)
            if (i == 0) Spacer(Modifier.height(12.dp)) else if (i < slots.lastIndex) RailRule()
        }
        if (state.paired.isEmpty()) {
            Text(
                "No paired devices yet. Add one to see it here, with its own page.",
                style = Axi.type.bodySmall, color = c.railInkMuted,
                modifier = Modifier.padding(start = 12.dp, top = 8.dp, end = 12.dp),
            )
        }
        Spacer(Modifier.height(24.dp))
        Box(Modifier.fillMaxWidth().height(1.dp).background(c.railLine))
        Spacer(Modifier.height(8.dp))
        for ((dest, label, icon) in utilitySlots) UtilitySlot(label, icon, selected = false, compactRail = false) { onOpen(dest) }
    }
}

@Composable
private fun RailRule() {
    Box(Modifier.fillMaxWidth().padding(horizontal = 12.dp).height(1.dp).background(Axi.colors.railRule))
}

@Composable
private fun RestrictedSlot(onClick: () -> Unit) {
    val c = Axi.colors
    Row(
        Modifier
            .fillMaxWidth()
            .background(c.railHover, Axi.slot)
            .clickable(role = Role.Button, onClickLabel = "Open setup", onClick = onClick)
            .padding(horizontal = 12.dp, vertical = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(AxiIcons.Alert, contentDescription = null, tint = c.brassOnRail, modifier = Modifier.size(20.dp))
        Spacer(Modifier.width(12.dp))
        Column(Modifier.weight(1f)) {
            Text("AxiHub looks restricted", style = Axi.type.bodyMedium, color = c.railInk)
            Text("The system may stop it in the background. Tap to fix.", style = Axi.type.label, color = c.railInkMuted)
        }
        Icon(AxiIcons.ChevronRight, contentDescription = null, tint = c.railInkMuted, modifier = Modifier.size(18.dp))
    }
}

/**
 * One slot of the rack. The selected slot is not highlighted: it takes the page's ground and
 * reaches into the page through concave fillets at the rail's edge (the Reaching Tab Rule).
 */
@Composable
private fun RackSlot(s: SlotModel, selected: Boolean, onClick: () -> Unit, fullWidth: Boolean, compactRail: Boolean = false) {
    val c = Axi.colors
    val ground = c.ground
    val nameColor = if (selected) c.ink else c.railInk
    val lineColor = if (selected) c.inkMuted else c.railInkMuted
    val stateText = s.lamp?.let { Format.state(it) }
    val mod = Modifier
        .fillMaxWidth()
        .heightIn(min = if (compactRail) 64.dp else 60.dp)
        .then(if (selected && !fullWidth) Modifier.reachingTab(ground) else Modifier)
        .selectable(selected = selected, role = Role.Tab, onClick = onClick)
        .semantics {
            contentDescription = "${s.name}, ${s.line}"
            if (stateText != null) stateDescription = stateText
        }
    if (compactRail) {
        Box(mod, contentAlignment = Alignment.Center) {
            Box {
                Icon(s.icon, contentDescription = null, tint = if (selected) c.accentInk else c.railInkMuted, modifier = Modifier.size(26.dp))
                // Compact slots tuck the lamp at the icon's upper right.
                if (s.lamp != null) Lamp(s.lamp, Modifier.align(Alignment.TopEnd).offset(x = 9.dp, y = (-9).dp), size = 8.dp, onRail = !selected)
            }
        }
        return
    }
    Row(mod.padding(start = 12.dp, end = 16.dp, top = 8.dp, bottom = 8.dp), verticalAlignment = Alignment.CenterVertically) {
        Icon(s.icon, contentDescription = null, tint = if (selected) c.accentInk else c.railInkMuted, modifier = Modifier.size(22.dp))
        Spacer(Modifier.width(14.dp))
        Column(Modifier.weight(1f)) {
            Text(s.name, style = Axi.type.title, color = nameColor, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(s.line, style = Axi.type.label.tabular(), color = lineColor, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        if (s.lamp != null) Lamp(s.lamp, size = 10.dp, onRail = !selected)
    }
}

@Composable
private fun UtilitySlot(label: String, icon: ImageVector, selected: Boolean, compactRail: Boolean, onClick: () -> Unit) {
    val c = Axi.colors
    val mod = Modifier
        .fillMaxWidth()
        .heightIn(min = 52.dp)
        .then(if (selected) Modifier.reachingTab(c.ground) else Modifier)
        .selectable(selected = selected, role = Role.Tab, onClick = onClick)
    if (compactRail) {
        Box(mod.semantics { contentDescription = label }, contentAlignment = Alignment.Center) {
            Icon(icon, contentDescription = null, tint = if (selected) c.accentInk else c.railInkMuted, modifier = Modifier.size(24.dp))
        }
        return
    }
    Row(mod.padding(horizontal = 12.dp), verticalAlignment = Alignment.CenterVertically) {
        Icon(icon, contentDescription = null, tint = if (selected) c.accentInk else c.railInkMuted, modifier = Modifier.size(22.dp))
        Spacer(Modifier.width(14.dp))
        Text(label, style = Axi.type.bodyMedium, color = if (selected) c.ink else c.railInk)
    }
}

/**
 * The open slot takes the page's ground: rounded on the left, flush with the rail's right edge,
 * with 12dp concave fillets above and below where it meets the page.
 */
private fun Modifier.reachingTab(ground: androidx.compose.ui.graphics.Color): Modifier = drawBehind {
    val r = 10.dp.toPx()
    val f = 12.dp.toPx()
    val w = size.width
    val h = size.height
    val body = Path().apply {
        addRoundRect(
            androidx.compose.ui.geometry.RoundRect(
                Rect(0f, 0f, w, h),
                topLeft = androidx.compose.ui.geometry.CornerRadius(r),
                bottomLeft = androidx.compose.ui.geometry.CornerRadius(r),
            ),
        )
    }
    drawPath(body, ground)
    // Fillet above: the square at the top-right corner, minus a circle centred outside it.
    fun fillet(top: Float, centerY: Float) {
        val square = Path().apply { addRect(Rect(Offset(w - f, top), Size(f, f))) }
        val hole = Path().apply { addOval(Rect(center = Offset(w - f, centerY), radius = f)) }
        drawPath(Path.combine(PathOperation.Difference, square, hole), ground)
    }
    fillet(top = -f, centerY = -f)
    fillet(top = h, centerY = h + f)
}

@Composable
private fun Rail(
    state: HubState,
    selected: Destination?,
    compactRail: Boolean,
    restricted: Boolean,
    onOpen: (Destination) -> Unit,
) {
    val c = Axi.colors
    val now = rememberNow()
    val width: Dp = if (compactRail) 80.dp else 272.dp
    Column(
        Modifier
            .width(width)
            .fillMaxHeight()
            .background(c.rail)
            .windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Start + WindowInsetsSides.Bottom))
            .padding(start = 10.dp),
    ) {
        Row(
            Modifier.fillMaxWidth().padding(start = if (compactRail) 0.dp else 10.dp, top = 18.dp, bottom = 18.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = if (compactRail) Arrangement.Center else Arrangement.Start,
        ) {
            BrandMark(size = 26.dp, lit = state.running)
            if (!compactRail) {
                Spacer(Modifier.width(10.dp))
                Text("AxiHub", style = Axi.type.heading, color = c.railInk)
            }
        }
        if (restricted) {
            Box(Modifier.padding(end = 10.dp)) {
                if (compactRail) {
                    Box(
                        Modifier.fillMaxWidth().heightIn(min = 48.dp).clickable(onClickLabel = "Open setup", role = Role.Button) { onOpen(Destination.Setup) }
                            .semantics { contentDescription = "AxiHub looks restricted" },
                        contentAlignment = Alignment.Center,
                    ) { Icon(AxiIcons.Alert, null, tint = c.brassOnRail, modifier = Modifier.size(22.dp)) }
                } else {
                    RestrictedSlot { onOpen(Destination.Setup) }
                }
            }
            Spacer(Modifier.height(10.dp))
        }
        Column(Modifier.weight(1f).verticalScroll(rememberScrollState())) {
            val slots = deviceSlots(state, now)
            slots.forEachIndexed { i, s ->
                RackSlot(s, selected = selected == s.key, onClick = { onOpen(s.key) }, fullWidth = false, compactRail = compactRail)
                if (i == 0) Spacer(Modifier.height(12.dp)) else if (i < slots.lastIndex && !compactRail) Box(Modifier.padding(end = 10.dp)) { RailRule() }
            }
        }
        Box(Modifier.fillMaxWidth().padding(end = 10.dp, top = 8.dp, bottom = 8.dp).height(1.dp).background(c.railLine))
        for ((dest, label, icon) in utilitySlots) {
            UtilitySlot(label, icon, selected = selected == dest, compactRail = compactRail) { onOpen(dest) }
        }
        Spacer(Modifier.height(12.dp))
    }
}

/** A scrolling page column with the design system's measure and padding. */
@Composable
fun PageColumn(modifier: Modifier = Modifier, maxWidth: Dp = 760.dp, content: @Composable ColumnScope.() -> Unit) {
    val expanded = LocalExpanded.current
    Box(
        modifier
            .fillMaxSize()
            .background(Axi.colors.ground)
            .verticalScroll(rememberScrollState()),
    ) {
        Column(
            Modifier
                .widthIn(max = maxWidth)
                // Expanded: the status bar strip and the rail already take the top and start.
                .windowInsetsPadding(WindowInsets.safeDrawing.only(if (expanded) WindowInsetsSides.Bottom + WindowInsetsSides.End else WindowInsetsSides.Bottom + WindowInsetsSides.Horizontal))
                .padding(
                    start = if (expanded) 40.dp else 20.dp,
                    end = if (expanded) 40.dp else 20.dp,
                    top = if (expanded) 32.dp else 8.dp,
                    bottom = 64.dp,
                ),
            content = content,
        )
    }
}
