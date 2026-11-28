@file:OptIn(ExperimentalSharedTransitionApi::class)

package dev.axihub.ui

import android.graphics.BitmapFactory
import android.os.Build
import androidx.activity.compose.PredictiveBackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.ContentTransform
import androidx.compose.animation.ExperimentalSharedTransitionApi
import androidx.compose.animation.SharedTransitionLayout
import androidx.compose.animation.core.SeekableTransitionState
import androidx.compose.animation.core.rememberTransition
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.axihub.core.DeviceType
import dev.axihub.core.PairingDirection
import dev.axihub.hub.HubController
import dev.axihub.hub.HubService
import dev.axihub.hub.LocalPrefs
import dev.axihub.sync.PhoneController
import dev.axihub.sync.SyncController
import dev.axihub.ui.screens.BeingViewedBar
import dev.axihub.ui.screens.CallLockScreen
import dev.axihub.ui.screens.CallSurface
import dev.axihub.ui.screens.ScreenViewerScreen
import dev.axihub.ui.screens.viewedNow
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.statusBars
import dev.axihub.ui.components.SnackHost
import dev.axihub.ui.components.SnackState
import dev.axihub.ui.device.LocalAppIcons
import dev.axihub.ui.nav.Destination
import dev.axihub.ui.nav.Move
import dev.axihub.ui.nav.Navigation
import dev.axihub.ui.screens.AddDeviceScreen
import dev.axihub.ui.screens.AppModesScreen
import dev.axihub.ui.screens.DetailsScreen
import dev.axihub.ui.screens.DeviceScreen
import dev.axihub.ui.screens.HistoryScreen
import dev.axihub.ui.screens.HomeScreen
import dev.axihub.ui.screens.IncomingFileDialog
import dev.axihub.ui.screens.LogScreen
import dev.axihub.ui.screens.PairRequestScreen
import dev.axihub.ui.screens.SettingsScreen
import dev.axihub.ui.screens.SetupScreen
import dev.axihub.ui.screens.ThisDeviceScreen
import dev.axihub.ui.screens.TransfersScreen
import dev.axihub.ui.theme.LocalReducedMotion
import dev.axihub.ui.theme.Springs
import dev.axihub.ui.theme.Tt
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/**
 * The app: one stack of places, home at the bottom, every change of place animated by what it
 * means (spec/android.md section 6): a device is picked up from the desk into its page and put
 * back down with system back, which predictive back drives; other pages push and pop along the
 * shared X axis; steps within a flow crossfade. Prompts (a pairing request, a file asking to be
 * saved) come over any page.
 */
@Composable
fun AppRoot(
    controller: HubController,
    sync: SyncController,
    phone: PhoneController,
    prefs: LocalPrefs,
    openRequests: StateFlow<Destination?>,
    onRequestHandled: () -> Unit,
    buildModel: String = Build.MODEL,
    selfTypeOverride: DeviceType? = null,
) {
    val real by controller.state.collectAsStateWithLifecycle()
    val ss by sync.state.collectAsStateWithLifecycle()
    val ps by phone.state.collectAsStateWithLifecycle()
    val context = LocalContext.current
    val selfType = selfTypeOverride ?: real.self?.deviceType ?: HubService.deviceType(context)
    val hub = if (ss.demo) Demo.hub(real, selfType) else real
    val snack = remember { SnackState() }
    val reduced = LocalReducedMotion.current
    val scope = rememberCoroutineScope()
    LaunchedEffect(controller) { controller.notices.collect { snack.show(it.text) } }

    BoxWithConstraints(Modifier.fillMaxSize().background(Tt.colors.wall)) {
        val tablet = maxWidth >= 840.dp && maxWidth > maxHeight
        val form = Form(tablet, if (tablet) 32.dp else if (maxWidth >= 600.dp) 24.dp else 16.dp)

        var codes by rememberSaveable { mutableStateOf(ArrayList(Navigation.initial(prefs.setupSeen).map { it.encode() })) }
        var backward by remember { mutableStateOf(false) }
        val stack = codes.mapNotNull { Destination.decode(it) }.ifEmpty { listOf(Destination.Home) }
        fun current() = codes.mapNotNull { Destination.decode(it) }.ifEmpty { listOf(Destination.Home) }
        fun set(s: List<Destination>, back: Boolean) {
            backward = back
            codes = ArrayList(s.map { it.encode() })
        }

        val env = remember(controller, sync, phone, prefs, snack, ss.demo, selfType, buildModel) {
            Env(
                controller, sync, phone, prefs, snack,
                open = { d -> set(Navigation.open(current(), d), back = false) },
                replace = { d -> set(Navigation.replace(current(), d), back = false) },
                back = { Navigation.back(current())?.let { set(it, back = true) } },
                home = { set(Navigation.finishSetup(), back = true) },
                demo = ss.demo, selfType = selfType, buildModel = buildModel,
            )
        }

        // A device that is no longer paired loses its pages.
        val pairedIds = hub.paired.map { it.id }.toSet()
        LaunchedEffect(pairedIds, hub.running) {
            if (hub.running && hub.self != null) {
                val next = Navigation.reconcile(current(), pairedIds, hub.self?.id)
                if (next != current()) set(next, back = true)
            }
        }
        val request by openRequests.collectAsStateWithLifecycle()
        LaunchedEffect(request) {
            request?.let {
                set(Navigation.open(current().filter { d -> d !is Destination.Setup }.ifEmpty { listOf(Destination.Home) }, it), back = false)
                onRequestHandled()
            }
        }

        val top = stack.last()
        // Pairing is open while the add-a-device page shows (contract: set_pairing_open).
        LaunchedEffect(top) { controller.setPairingScreenVisible(top == Destination.AddDevice) }
        DisposableEffect(Unit) { onDispose { controller.setPairingScreenVisible(false) } }

        val pageState = remember { SeekableTransitionState(top) }
        LaunchedEffect(top) { if (pageState.targetState != top || pageState.currentState != top) pageState.animateTo(top) }

        // System back, predictive where the system has it: the gesture drives the put-down or the
        // pop; letting go completes it, cancelling springs back. HarmonyOS 4.3's classic back runs
        // the same animation in one go.
        PredictiveBackHandler(enabled = stack.size > 1) { progress ->
            val previous = Navigation.back(current())?.lastOrNull() ?: return@PredictiveBackHandler
            backward = true
            try {
                progress.collect { e ->
                    if (!reduced && pageState.currentState != previous) pageState.seekTo(e.progress.coerceIn(0f, 0.999f), previous)
                }
                Navigation.back(current())?.let { set(it, back = true) }
            } catch (e: CancellationException) {
                scope.launch { pageState.animateTo(current().last()) }
                throw e
            }
        }

        val sentFlashes = rememberSentFlashes(ss.transfers)
        val icons = remember { mutableStateMapOf<String, ImageBitmap?>() }
        val iconLoader: @Composable (String?) -> ImageBitmap? = { hash ->
            if (hash == null) null else {
                val loaded by produceState(icons[hash], hash) {
                    if (!icons.containsKey(hash)) {
                        val path = sync.iconPath(hash)
                        val bmp = withContext(Dispatchers.IO) { path?.let { runCatching { BitmapFactory.decodeFile(it)?.asImageBitmap() }.getOrNull() } }
                        icons[hash] = bmp
                        value = bmp
                    }
                }
                loaded
            }
        }

        val slide = with(LocalDensity.current) { 36.dp.roundToPx() }
        CompositionLocalProvider(
            LocalEnv provides env,
            LocalForm provides form,
            LocalSentFlashes provides sentFlashes,
            LocalAppIcons provides iconLoader,
            LocalPhone provides ps,
        ) {
          // While another device looks at this screen, the bar says so above every page; the app moves down under it.
          androidx.compose.foundation.layout.Column(Modifier.fillMaxSize()) {
            BeingViewedBar(hub)
            androidx.compose.foundation.layout.Box(Modifier.weight(1f).fillMaxWidth().consumeWindowInsets(if (viewedNow()) WindowInsets.statusBars else WindowInsets(0))) {
            SharedTransitionLayout(Modifier.fillMaxSize()) {
                val transition = rememberTransition(pageState, label = "page")
                transition.AnimatedContent(
                    transitionSpec = { pageTransform(initialState, targetState, backward, reduced, slide) },
                    contentKey = { it.encode() },
                ) { dest ->
                    CompositionLocalProvider(LocalSharedScopes provides SharedScopes(this@SharedTransitionLayout, this)) {
                        Page(dest, hub, ss, ps)
                    }
                }
            }

            // Over any page: an incoming pairing request, or the compare step of a pairing
            // started here once its page was left.
            val prompt = hub.awaitingAnswer.firstOrNull { e ->
                !(top == Destination.AddDevice && e.session.direction == PairingDirection.OUTGOING)
            }
            if (prompt != null) PairRequestScreen(prompt, hub)

            IncomingFileDialog(hub, ss)
            // Another device's phone ringing, or a call in progress there.
            CallSurface(hub, ps)
            }
          }
            SnackHost(snack, wide = form.tablet)
            CallLockScreen(ps)
        }
    }
}

private fun pageTransform(from: Destination, to: Destination, back: Boolean, reduced: Boolean, slide: Int): ContentTransform {
    if (reduced) return (fadeIn(tween(Springs.REDUCED_FADE_MS)) togetherWith fadeOut(tween(Springs.REDUCED_FADE_MS)))
    val t = when (Navigation.move(from, to, back)) {
        // The page's ground fades in (snappy) while the object flies; its parts rise after.
        Move.PICK_UP -> fadeIn(Springs.snappy()) togetherWith fadeOut(tween(160))
        // Everything but the object fades (snappy); the object springs back to its place.
        Move.PUT_DOWN -> fadeIn(tween(140)) togetherWith (fadeOut(Springs.snappy()) + scaleOut(Springs.snappy(), targetScale = 0.9f))
        Move.PUSH -> (slideInHorizontally(Springs.smooth(IntOffset(1, 1))) { slide } + fadeIn(Springs.smooth())) togetherWith
            (slideOutHorizontally(Springs.snappy(IntOffset(1, 1))) { -slide } + fadeOut(Springs.snappy()))
        Move.POP -> (slideInHorizontally(Springs.smooth(IntOffset(1, 1))) { -slide } + fadeIn(Springs.smooth())) togetherWith
            (slideOutHorizontally(Springs.snappy(IntOffset(1, 1))) { slide } + fadeOut(Springs.snappy()) + scaleOut(Springs.snappy(), targetScale = 0.9f))
        Move.REPLACE -> fadeIn(Springs.snappy()) togetherWith fadeOut(Springs.snappy())
    }
    if (back) t.targetContentZIndex = -1f
    return t
}

@Composable
private fun Page(d: Destination, hub: dev.axihub.hub.HubState, ss: dev.axihub.sync.SyncState, ps: dev.axihub.sync.PhoneState) {
    when (d) {
        Destination.Home -> HomeScreen(hub, ss)
        is Destination.Device -> hub.pairedDevice(d.id)?.let { DeviceScreen(it, hub, ss, ps, d) } ?: Gone()
        is Destination.Screen -> hub.pairedDevice(d.id)?.let { ScreenViewerScreen(it, hub, ss, ps) } ?: Gone()
        is Destination.Details -> hub.pairedDevice(d.id)?.let { DetailsScreen(it, hub, ss) } ?: Gone()
        is Destination.History -> HistoryScreen(d.id, hub, ss)
        Destination.ThisDevice -> ThisDeviceScreen(hub, ss)
        Destination.AddDevice -> AddDeviceScreen(hub, ss)
        Destination.Transfers -> TransfersScreen(hub, ss)
        Destination.Settings -> SettingsScreen(hub, ss)
        Destination.AppModes -> AppModesScreen(ss)
        Destination.Log -> LogScreen(hub)
        is Destination.Setup -> SetupScreen(d, hub, ss)
    }
}

/** A device page whose device was unpaired a moment ago: the wall, until the stack moves on. */
@Composable
private fun Gone() {
    androidx.compose.foundation.layout.Box(Modifier.fillMaxSize().background(Tt.colors.wall))
}
