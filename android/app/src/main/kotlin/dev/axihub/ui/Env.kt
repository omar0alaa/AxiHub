package dev.axihub.ui

import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import androidx.compose.animation.AnimatedVisibilityScope
import androidx.compose.animation.EnterExitState
import androidx.compose.animation.ExperimentalSharedTransitionApi
import androidx.compose.animation.SharedTransitionScope
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.ExitTransition
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.core.view.WindowCompat
import dev.axihub.core.ConnectionState
import dev.axihub.core.DeviceType
import dev.axihub.core.PairedDevice
import dev.axihub.core.Transfer
import dev.axihub.core.TransferDirection
import dev.axihub.core.TransferState
import dev.axihub.hub.HubController
import dev.axihub.hub.HubState
import dev.axihub.hub.LocalPrefs
import dev.axihub.sync.SyncController
import dev.axihub.sync.SyncState
import dev.axihub.sync.Transfers
import dev.axihub.ui.components.SnackState
import dev.axihub.ui.device.FaceData
import dev.axihub.ui.device.FaceLogic
import dev.axihub.ui.device.FaceMode
import dev.axihub.ui.device.ModelSpec
import dev.axihub.ui.device.Models
import dev.axihub.ui.format.Words
import dev.axihub.ui.nav.Destination
import dev.axihub.ui.theme.LocalReducedMotion
import dev.axihub.ui.theme.Springs
import kotlinx.coroutines.delay

/** Phone (one column) or tablet (landscape, 840 dp and wider: panes). */
data class Form(val tablet: Boolean, val gutter: Dp) {
    companion object {
        val Phone = Form(false, 16.dp)
    }
}

val LocalForm = staticCompositionLocalOf { Form.Phone }

/** What every page needs: the controllers, navigation, the snackbar, this device. */
class Env(
    val controller: HubController,
    val sync: SyncController,
    /** Phase 3: other devices' texts, calls, media, folders and screen. */
    val phone: dev.axihub.sync.PhoneController,
    val prefs: LocalPrefs,
    val snack: SnackState,
    val open: (Destination) -> Unit,
    val replace: (Destination) -> Unit,
    val back: () -> Unit,
    val home: () -> Unit,
    /** Debug demo: synthetic devices; phase 1 commands are not sent. */
    val demo: Boolean,
    val selfType: DeviceType,
    val buildModel: String,
) {
    val selfWord: String get() = Words.selfWord(selfType)
    val selfKind: String get() = if (selfType == DeviceType.TABLET) "tablet" else "phone"

    /** The drawing for a paired device: the user's choice, a known name, else its kind's generic one. */
    fun model(d: PairedDevice): ModelSpec =
        Models.select(d.deviceType, d.platform, d.name, null, prefs.drawings[d.id] ?: if (demo) Demo.drawings[d.id] else null)

    /** This device's drawing, from its own build model. */
    fun selfModel(selfId: String?): ModelSpec = Models.select(selfType, null, null, buildModel, selfId?.let { prefs.drawings[it] })

    /** Runs a phase 1 command unless the demo's synthetic devices are showing. */
    fun real(what: () -> Unit) {
        if (demo) snack.show("Demo: nothing is changed on a real device") else what()
    }
}

val LocalEnv = staticCompositionLocalOf<Env> { error("no Env") }

// ---- Shared element of the pick-up ----

@OptIn(ExperimentalSharedTransitionApi::class)
class SharedScopes(val shared: SharedTransitionScope, val visibility: AnimatedVisibilityScope)

val LocalSharedScopes = compositionLocalOf<SharedScopes?> { null }

/** Which object was tapped for a device ("band" or "card"): only that one flies (spec/android.md 8). */
object PickSource {
    private val sources = mutableStateMapOf<String, String>()
    fun set(id: String, source: String) { sources[id] = source }
    fun get(id: String): String = sources[id] ?: "band"
}

/**
 * The device object that flies between the desk and its page (pick up and put down, gentle):
 * `sharedElement(key = "device-<id>")`. Only applied for the source that was tapped; under
 * reduced motion nothing flies.
 */
@OptIn(ExperimentalSharedTransitionApi::class)
@Composable
fun Modifier.sharedDevice(id: String, source: String? = null): Modifier {
    val scopes = LocalSharedScopes.current ?: return this
    if (LocalReducedMotion.current) return this
    if (source != null && PickSource.get(id) != source) return this
    with(scopes.shared) {
        return this@sharedDevice.sharedElement(
            rememberSharedContentState("device-$id"),
            scopes.visibility,
            boundsTransform = { _, _ -> Springs.gentle() },
        )
    }
}

/**
 * Page parts rising in after a pick-up or push: 14 dp up from opacity 0, staggered by [order]
 * (40 ms apart, from 60 ms). Uses the page's own enter transition, so it never runs twice.
 */
@Composable
fun Modifier.rise(order: Int): Modifier {
    val scopes = LocalSharedScopes.current ?: return this
    if (LocalReducedMotion.current) return this
    val rise = with(androidx.compose.ui.platform.LocalDensity.current) { 14.dp.roundToPx() }
    with(scopes.visibility) {
        return this@rise.animateEnterExit(
            enter = fadeIn(tween(320, delayMillis = 60 + order * 42)) + slideInVertically(tween(380, delayMillis = 60 + order * 42, easing = EaseOutQuint)) { rise },
            exit = ExitTransition.None,
        )
    }
}

/** cubic-bezier(.23, 1, .32, 1): the prototype's ease-out for CSS-timed parts. */
val EaseOutQuint = androidx.compose.animation.core.CubicBezierEasing(0.23f, 1f, 0.32f, 1f)

/** Whether the page is entering (for effects that wait for the flight to settle). */
@Composable
fun pageSettled(): Boolean {
    val scopes = LocalSharedScopes.current ?: return true
    return scopes.visibility.transition.currentState == EnterExitState.Visible
}

// ---- Faces from live data ----

/**
 * Transfers that just finished, by peer: a face says "Sent" for 2.6 s after one completes. Only
 * transfers seen finishing while the app watched count (not those already done at launch).
 */
@Composable
fun rememberSentFlashes(transfers: Map<String, Transfer>): Map<String, Pair<String, Boolean>> {
    val seen = remember { HashMap<String, Long>() }
    val first = remember { mutableListOf(true) }
    var tick by remember { mutableLongStateOf(0L) }
    val now = System.currentTimeMillis()
    for (t in transfers.values) {
        if (t.state == TransferState.DONE && t.id !in seen) seen[t.id] = if (first[0]) 0L else now
        if (t.state != TransferState.DONE) seen.remove(t.id)
    }
    first[0] = false
    val active = transfers.values.filter { t -> seen[t.id]?.let { it > 0 && now - it < FaceLogic.SENT_MS } == true }
    LaunchedEffect(active.map { it.id }) {
        if (active.isNotEmpty()) {
            delay(FaceLogic.SENT_MS + 50)
            tick++
        }
    }
    check(tick >= 0L) // read, so a finished flash recomposes
    return active.associate { it.peer to (Transfers.what(it) to (it.direction == TransferDirection.INCOMING)) }
}

val LocalSentFlashes = compositionLocalOf<Map<String, Pair<String, Boolean>>> { emptyMap() }

/** A paired device's face: its data and state from the hub and sync state. */
@Composable
fun faceOf(d: PairedDevice, hub: HubState, ss: SyncState, now: Long): Pair<FaceData, FaceMode> {
    val flash = LocalSentFlashes.current[d.id]
    val ps = LocalPhone.current
    val data = FaceLogic.withPhone(FaceLogic.forPaired(d, ss, now), ps, d.id)
    val mode = FaceLogic.mode(
        d.state, hub.running || ss.demo, ss.ringingOut.containsKey(d.id), FaceLogic.runningWith(ss, d.id),
        flash?.first, flash?.second == true,
    )
    // Its line ringing or in a call, and its screen waiting for Allow, come before the glance.
    val viewing = ps.viewing[d.id]?.state
    val phase3 = FaceLogic.callMode(ps, d.id)
        ?: if (viewing == dev.axihub.core.ScreenState.REQUESTING || viewing == dev.axihub.core.ScreenState.AWAITING_CONSENT) FaceMode.Consent else null
    return data to (if (phase3 != null && (mode == FaceMode.Idle || mode == FaceMode.Connecting)) phase3 else mode)
}

/** Phase 3's state (other devices' texts, calls, media, screens) for the faces and pages. */
val LocalPhone = compositionLocalOf { dev.axihub.sync.PhoneState() }

/**
 * The object's motion from its state: a small hop (10 dp, bouncy) when a transfer to it lands,
 * and rocking while it rings (a 90 deg/s kick every 1.1 s into a stiff, lightly damped spring).
 */
class ObjectMotion(val lift: Animatable<Float, *>, val rock: Animatable<Float, *>)

@Composable
fun rememberObjectMotion(id: String, ringing: Boolean, sent: Boolean): ObjectMotion {
    val reduced = LocalReducedMotion.current
    val lift = remember(id) { Animatable(0f) }
    val rock = remember(id) { Animatable(0f) }
    LaunchedEffect(sent, reduced) {
        if (sent && !reduced) {
            lift.animateTo(10f, Springs.bouncy())
            lift.animateTo(0f, Springs.bouncy())
        }
    }
    LaunchedEffect(ringing, reduced) {
        if (ringing && !reduced) {
            while (true) {
                rock.animateTo(0f, Springs.ringRock(), initialVelocity = 90f)
                delay(60)
            }
        } else {
            rock.animateTo(0f, Springs.smooth())
        }
    }
    return remember(id) { ObjectMotion(lift, rock) }
}

/** The current time, ticking every [intervalMs], for "since" lines and countdowns. */
@Composable
fun rememberNow(intervalMs: Long = 15_000): Long {
    var now by remember { mutableLongStateOf(System.currentTimeMillis()) }
    LaunchedEffect(intervalMs) {
        while (true) {
            now = System.currentTimeMillis()
            delay(intervalMs)
        }
    }
    return now
}

/** Status bar icons: dark on wall and paper screens, light on the camera, the photo and the ring screen. */
@Composable
fun SystemBarIcons(lightIcons: Boolean) {
    val view = LocalView.current
    SideEffect {
        val window = (view.context as? Activity)?.window ?: return@SideEffect
        WindowCompat.getInsetsController(window, view).apply {
            isAppearanceLightStatusBars = !lightIcons
            isAppearanceLightNavigationBars = !lightIcons
        }
    }
}

// ---- Small platform helpers ----

fun copyText(context: Context, label: String, text: String) {
    context.getSystemService(ClipboardManager::class.java)?.setPrimaryClip(ClipData.newPlainText(label, text))
}

/** Android 13+ shows its own "Copied" confirmation; earlier versions get the snackbar. */
fun Env.copied(context: Context, label: String, text: String, what: String) {
    copyText(context, label, text)
    if (Build.VERSION.SDK_INT < 33) snack.show("$what copied")
}

fun openTransfer(context: Context, t: Transfer, onFail: (String) -> Unit) {
    val single = t.savedPaths.singleOrNull() ?: return onFail("Open it from Downloads/AxiHub")
    val uri = Uri.parse(single)
    val mime = t.items.singleOrNull()?.mime ?: runCatching { context.contentResolver.getType(uri) }.getOrNull() ?: "*/*"
    try {
        context.startActivity(Intent(Intent.ACTION_VIEW).setDataAndType(uri, mime).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK))
    } catch (_: ActivityNotFoundException) {
        onFail("No app here opens this kind of file")
    }
}

fun PairedDevice.online(hub: HubState, ss: SyncState): Boolean = state == ConnectionState.ONLINE && (hub.running || ss.demo)
