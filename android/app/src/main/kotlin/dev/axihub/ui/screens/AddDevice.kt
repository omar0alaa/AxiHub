package dev.axihub.ui.screens

import android.Manifest
import android.content.ClipboardManager
import android.content.pm.PackageManager
import android.os.Build
import android.view.HapticFeedbackConstants
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalInspectionMode
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.core.content.ContextCompat
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.axihub.core.PairingMethod
import dev.axihub.core.PairingStage
import dev.axihub.hub.Busy
import dev.axihub.hub.HubState
import dev.axihub.hub.SessionEntry
import dev.axihub.sync.SyncState
import dev.axihub.ui.DebugInbox
import dev.axihub.ui.LocalEnv
import dev.axihub.ui.LocalForm
import dev.axihub.ui.SystemBarIcons
import dev.axihub.ui.copied
import dev.axihub.ui.rememberNow
import dev.axihub.ui.components.ButtonKind
import dev.axihub.ui.components.ButtonSize
import dev.axihub.ui.components.FoundCode
import dev.axihub.ui.components.ListRow
import dev.axihub.ui.components.PaperList
import dev.axihub.ui.components.QrCode
import dev.axihub.ui.components.QrScanner
import dev.axihub.ui.components.SearchSpinner
import dev.axihub.ui.components.TtAppBar
import dev.axihub.ui.components.TtButton
import dev.axihub.ui.components.TtIconButton
import dev.axihub.ui.components.TtTextField
import dev.axihub.ui.device.Models
import dev.axihub.ui.format.Format
import dev.axihub.ui.nav.Destination
import dev.axihub.ui.theme.LocalReducedMotion
import dev.axihub.ui.theme.Physical
import dev.axihub.ui.theme.Springs
import dev.axihub.ui.theme.Tt
import dev.axihub.ui.theme.TtIcons
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.launch

/**
 * Adding a device (spec/android.md 4.5). While this page shows, pairing is open (the hub is
 * told). It leads with the camera: scan the code a computer shows, and the brackets spring onto
 * it. The sheet also offers the pairing text, this device's own code (for another phone or
 * tablet to scan), and computers found on this Wi-Fi. Once a session runs, the page follows it:
 * the code to compare, waiting for the other side, and the new device landing on the desk.
 */
@Composable
fun AddDeviceScreen(hub: HubState, ss: SyncState) {
    val env = LocalEnv.current
    val outgoing = hub.currentOutgoing
    var step by rememberSaveable { mutableStateOf("scan") }
    val inbox by DebugInbox.token.collectAsStateWithLifecycle()
    LaunchedEffect(inbox) { if (inbox != null) step = "manual" }

    val s = outgoing?.takeIf { !it.dismissed }?.session
    val idle = s == null
    when {
        (idle && step == "scan") || s?.stage == PairingStage.CONNECTING ->
            ScanStep(hub, onManual = { step = "manual" }, onShow = { step = "show" }, locked = if (idle) null else outgoing)
        idle && step == "manual" -> ManualStep(hub, onBack = { step = "scan" })
        idle -> ShowCodeStep(hub, onBack = { step = "scan" })
        s!!.stage == PairingStage.AWAITING_CONFIRMATION -> CompareStep(outgoing!!, hub, ss, incoming = false)
        s.stage == PairingStage.WAITING_FOR_PEER -> WaitingStep(outgoing!!, hub, ss)
        s.stage == PairingStage.PAIRED -> DoneStep(outgoing!!, hub, ss)
        else -> FailedStep(outgoing!!)
    }
}

// ---- Scan ----

@Composable
private fun ScanStep(hub: HubState, onManual: () -> Unit, onShow: () -> Unit, locked: SessionEntry? = null) {
    val env = LocalEnv.current
    val form = LocalForm.current
    val context = LocalContext.current
    val view = LocalView.current
    val reduced = LocalReducedMotion.current
    val inspection = LocalInspectionMode.current
    var torch by remember { mutableStateOf(false) }
    var attempt by remember { mutableIntStateOf(0) }
    var found by remember { mutableStateOf<FoundCode?>(null) }
    var cameraAllowed by remember { mutableStateOf(ContextCompat.checkSelfPermission(context, Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED) }
    var askedCamera by rememberSaveable { mutableStateOf(false) }
    val permission = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { cameraAllowed = it }
    LaunchedEffect(Unit) {
        if (!cameraAllowed && !askedCamera && !inspection) {
            askedCamera = true
            permission.launch(Manifest.permission.CAMERA)
        }
    }
    SystemBarIcons(lightIcons = true)
    val isLocked = locked != null || found != null
    // A code that led nowhere (refused, or the hub said no): look again.
    LaunchedEffect(found, locked) {
        if (found != null && locked == null) {
            kotlinx.coroutines.delay(6_000)
            found = null
            attempt++
        }
    }

    BoxWithConstraints(Modifier.fillMaxSize().background(Physical.cameraGround)) {
        val w = maxWidth.value
        val h = maxHeight.value
        val frame = if (form.tablet) 260f else 248f
        val cx = if (form.tablet) (w - 380f - 24f) / 2f else w / 2f
        val cy = if (form.tablet) h / 2f else h * 0.36f
        val home = Rect(cx - frame / 2, cy - frame / 2, cx + frame / 2, cy + frame / 2)

        if (cameraAllowed && !inspection) {
            androidx.compose.runtime.key(attempt) {
                QrScanner(
                    onFound = { code ->
                        if (code.text.trim().startsWith("axihub0:")) {
                            found = code
                            if (Build.VERSION.SDK_INT >= 30) view.performHapticFeedback(HapticFeedbackConstants.CONFIRM)
                            env.real { env.controller.acceptToken(code.text) }
                        } else {
                            env.snack.show("That QR code is not an AxiHub pairing code")
                            attempt++
                        }
                    },
                    torch = torch, modifier = Modifier.fillMaxSize(),
                )
            }
        } else {
            Column(
                Modifier.align(Alignment.TopCenter).padding(top = (cy - 40f).dp).padding(horizontal = 32.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                Text(
                    if (inspection) "" else "AxiHub needs the camera to scan the code. You can enter the pairing text instead.",
                    style = Tt.type.body, color = Color(0xFFF4F3EF).copy(alpha = 0.8f), textAlign = TextAlign.Center,
                )
                if (!inspection) {
                    Spacer(Modifier.height(16.dp))
                    TtButton("Allow the camera", { permission.launch(Manifest.permission.CAMERA) })
                }
            }
        }
        // The vignette over the camera image.
        Canvas(Modifier.fillMaxSize()) {
            drawRect(Brush.radialGradient(listOf(Color.Transparent, Color.Black.copy(alpha = 0.72f)), center = Offset(size.width / 2, size.height * 0.45f), radius = size.maxDimension * 0.75f))
        }
        Brackets(home, found, isLocked, w, h, reduced)

        // Top: close and torch, light on the camera.
        Row(
            Modifier.fillMaxWidth().windowInsetsPadding(WindowInsets.safeDrawing).padding(4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            TtIconButton(TtIcons.Close, "Close", env.back, tint = Color.White)
            Spacer(Modifier.weight(1f))
            if (cameraAllowed) TtIconButton(TtIcons.Flash, if (torch) "Torch off" else "Torch on", { torch = !torch }, tint = if (torch) Color(0xFFFFD866) else Color.White)
        }

        ScanSheet(hub, locked, found != null, onManual, onShow, Modifier.align(if (form.tablet) Alignment.BottomEnd else Alignment.BottomCenter))
    }
}

/** The four brackets; while searching a thin line moves inside them (a live state, not decoration). */
@Composable
private fun Brackets(home: Rect, found: FoundCode?, locked: Boolean, w: Float, h: Float, reduced: Boolean) {
    val c = Tt.colors
    val target = found?.bounds?.let { b ->
        // The preview fills the view, cropping the image (FILL_CENTER).
        val a = found.imageAspect
        val (dw, dh) = if (w / h > a) w to w / a else h * a to h
        val ox = (w - dw) / 2f
        val oy = (h - dh) / 2f
        val pad = 10f
        Rect(ox + b.left * dw - pad, oy + b.top * dh - pad, ox + b.right * dw + pad, oy + b.bottom * dh + pad)
    } ?: home
    val l = remember { Animatable(home.left) }
    val t = remember { Animatable(home.top) }
    val r = remember { Animatable(home.right) }
    val bo = remember { Animatable(home.bottom) }
    LaunchedEffect(target, reduced) {
        if (reduced) {
            l.snapTo(target.left); t.snapTo(target.top); r.snapTo(target.right); bo.snapTo(target.bottom)
        } else coroutineScope {
            launch { l.animateTo(target.left, Springs.bouncy()) }
            launch { t.animateTo(target.top, Springs.bouncy()) }
            launch { r.animateTo(target.right, Springs.bouncy()) }
            launch { bo.animateTo(target.bottom, Springs.bouncy()) }
        }
    }
    // The scan line moves only while searching, and not under reduced motion.
    var line = 0f
    if (!locked && !reduced) {
        val scan = rememberInfiniteTransition(label = "scan")
        val l by scan.animateFloat(-1f, 1f, infiniteRepeatable(tween(1800, easing = LinearEasing), RepeatMode.Reverse), label = "scan-line")
        line = l
    }
    Canvas(Modifier.fillMaxSize()) {
        val d = density
        val rect = Rect(l.value * d, t.value * d, r.value * d, bo.value * d)
        val arm = 34.dp.toPx()
        val stroke = 4.dp.toPx()
        val rad = 14.dp.toPx()
        val color = if (locked) c.faceAccent else Color.White
        fun corner(x: Float, y: Float, sx: Float, sy: Float) {
            val p = Path().apply {
                moveTo(x, y + sy * arm)
                lineTo(x, y + sy * rad)
                quadraticTo(x, y, x + sx * rad, y)
                lineTo(x + sx * arm, y)
            }
            drawPath(p, color, style = Stroke(stroke, cap = StrokeCap.Round))
        }
        corner(rect.left, rect.top, 1f, 1f)
        corner(rect.right, rect.top, -1f, 1f)
        corner(rect.left, rect.bottom, 1f, -1f)
        corner(rect.right, rect.bottom, -1f, -1f)
        if (!locked) {
            val y = rect.center.y + (if (reduced) 0f else line) * (rect.height / 2f - 14.dp.toPx())
            drawRoundRect(Color(0xE68FA6FF), Offset(rect.left + rect.width * 0.06f, y), Size(rect.width * 0.88f, 2.dp.toPx()), CornerRadius(1.dp.toPx()))
        }
    }
}

/** The sheet under the camera (a card at the bottom right on the tablet). */
@Composable
private fun ScanSheet(hub: HubState, locked: SessionEntry?, found: Boolean, onManual: () -> Unit, onShow: () -> Unit, modifier: Modifier) {
    val env = LocalEnv.current
    val form = LocalForm.current
    val c = Tt.colors
    val nearby = hub.nearbyUnpaired
    val shape = if (form.tablet) Tt.r28 else Tt.sheetTop
    Column(
        modifier
            .then(if (form.tablet) Modifier.padding(24.dp).width(380.dp) else Modifier.fillMaxWidth())
            .clip(shape)
            .background(c.paper)
            .then(if (form.tablet) Modifier else Modifier.windowInsetsPadding(WindowInsets.navigationBars))
            .padding(start = 20.dp, end = 20.dp, top = 22.dp, bottom = 18.dp),
    ) {
        val peer = locked?.session?.peer?.name
        Text(
            when {
                peer != null -> "Found $peer"
                found -> "Found a code"
                else -> "Scan the code on your computer"
            },
            style = Tt.type.head, color = c.ink, modifier = Modifier.semantics { heading(); liveRegion = LiveRegionMode.Polite },
        )
        Text(
            if (peer != null || found) "Checking the code with it now." else "On the computer, open AxiHub and choose Add a device. Hold this ${env.selfKind} so the code fits in the frame.",
            style = Tt.type.body, color = c.ink2, modifier = Modifier.padding(top = 6.dp),
        )
        if (!found && locked == null) {
            if (nearby.isNotEmpty()) {
                Text("On this Wi-Fi", style = Tt.type.metaStrong, color = c.ink2, modifier = Modifier.padding(top = 16.dp, bottom = 6.dp))
                Column(Modifier.clip(Tt.r18).background(c.paper2)) {
                    for (n in nearby.take(3)) {
                        ListRow(n.name, Format.kindLine(n.deviceType, n.platform), chevron = false, leading = {
                            Box(Modifier.size(40.dp, 30.dp), contentAlignment = Alignment.BottomCenter) {
                                dev.axihub.ui.device.DeviceObject(Models.select(n.deviceType, n.platform, n.name), Modifier.size(40.dp, 30.dp), ghost = true)
                            }
                        }) {
                            TtButton("Pair", { env.real { env.controller.pairWithNearby(n.id) } }, size = ButtonSize.SMALL, kind = ButtonKind.PRIMARY, busy = hub.isBusy(Busy.pair(n.id)))
                        }
                    }
                }
            } else if (hub.running) {
                Row(Modifier.padding(top = 12.dp), verticalAlignment = Alignment.CenterVertically) {
                    SearchSpinner()
                    Spacer(Modifier.width(8.dp))
                    Text("Computers on this Wi-Fi show up here too.", style = Tt.type.meta, color = c.ink2)
                }
            }
            Row(Modifier.padding(top = 16.dp).fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                TtButton("Enter the pairing text", onManual, icon = TtIcons.Keys, onPaper = true, size = ButtonSize.NORMAL)
            }
            TtButton(
                "Show this ${env.selfKind}'s code", onShow, kind = ButtonKind.QUIET, icon = TtIcons.Qr,
                modifier = Modifier.padding(top = 4.dp),
            )
        }
    }
}

// ---- Pairing text ----

@Composable
private fun ManualStep(hub: HubState, onBack: () -> Unit) {
    val env = LocalEnv.current
    val context = LocalContext.current
    var token by rememberSaveable { mutableStateOf("") }
    val inbox by DebugInbox.token.collectAsStateWithLifecycle()
    LaunchedEffect(inbox) { inbox?.let { token = it; DebugInbox.token.value = null } }
    val valid = token.filterNot { it.isWhitespace() }.startsWith("axihub0:")
    SystemBarIcons(lightIcons = Tt.colors.isDark)
    androidx.activity.compose.BackHandler(onBack = onBack)
    Column(Modifier.fillMaxSize().background(Tt.colors.wall)) {
        TtAppBar(title = "Add a device", h1 = true, onBack = onBack)
        Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).gutter().widthIn(max = 640.dp)) {
            Text(
                "On the other device, open AxiHub, choose Add a device, then copy its pairing text. Paste it here.",
                style = Tt.type.bodyLarge, color = Tt.colors.ink2, modifier = Modifier.padding(top = 4.dp),
            )
            TtTextField(
                token, { token = it }, "Pairing text", Modifier.padding(top = 20.dp), placeholder = "axihub0:…",
                singleLine = false, minLines = 3, autoCorrect = false, keyboardType = KeyboardType.Password,
                capitalization = KeyboardCapitalization.None, isError = token.isNotBlank() && !valid,
                trailing = {
                    TtIconButton(TtIcons.Clip, "Paste", {
                        val clip = context.getSystemService(ClipboardManager::class.java)?.primaryClip
                        val text = clip?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.coerceToText(context)?.toString()
                        if (!text.isNullOrBlank()) token = text.trim()
                    })
                },
            )
            Text(
                if (token.isNotBlank() && !valid) "Pairing text starts with axihub0:" else "It starts with axihub0: and is valid for two minutes.",
                style = Tt.type.meta, color = if (token.isNotBlank() && !valid) Tt.colors.danger else Tt.colors.ink2, modifier = Modifier.padding(top = 8.dp),
            )
            Spacer(Modifier.height(32.dp))
            TtButton(
                "Pair", { env.real { env.controller.acceptToken(token) }; token = "" }, kind = ButtonKind.PRIMARY, size = ButtonSize.BIG,
                enabled = valid && (hub.running || env.demo), busy = hub.isBusy(Busy.TOKEN), modifier = Modifier.fillMaxWidth(),
            )
            BottomSpace()
        }
    }
}

// ---- This device's own code ----

@Composable
private fun ShowCodeStep(hub: HubState, onBack: () -> Unit) {
    val env = LocalEnv.current
    val context = LocalContext.current
    val now = rememberNow(1_000)
    val offer = hub.offer
    val left = offer?.let { it.expiresAt.toLong() - now } ?: 0L
    val expired = offer != null && left <= 0
    SystemBarIcons(lightIcons = Tt.colors.isDark)
    androidx.activity.compose.BackHandler(onBack = onBack)
    Column(Modifier.fillMaxSize().background(Tt.colors.wall)) {
        TtAppBar(title = "Show this ${env.selfKind}'s code", h1 = true, onBack = onBack)
        Column(
            Modifier.fillMaxSize().verticalScroll(rememberScrollState()).gutter(),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Text(
                "Scan it with AxiHub on another phone or tablet, or copy the text to a computer. It works across networks.",
                style = Tt.type.bodyLarge, color = Tt.colors.ink2, textAlign = TextAlign.Center, modifier = Modifier.padding(top = 4.dp).widthIn(max = 480.dp),
            )
            Spacer(Modifier.height(20.dp))
            Box(Modifier.widthIn(max = 280.dp).fillMaxWidth(), contentAlignment = Alignment.Center) {
                when {
                    !hub.running -> Text("Start AxiHub to show a code.", style = Tt.type.body, color = Tt.colors.ink2)
                    offer == null && hub.offerError != null -> Column(horizontalAlignment = Alignment.CenterHorizontally) {
                        Text(hub.offerError, style = Tt.type.body, color = Tt.colors.danger, textAlign = TextAlign.Center)
                        TtButton("Try again", { env.controller.createOffer() }, icon = TtIcons.Refresh, modifier = Modifier.padding(top = 12.dp))
                    }
                    offer == null -> Box(Modifier.size(280.dp), contentAlignment = Alignment.Center) { SearchSpinner(size = 24.dp) }
                    else -> {
                        QrCode(offer.token, "QR code with this device's pairing code", Modifier.fillMaxWidth(), dimmed = expired)
                        if (expired) TtButton("New code", { env.controller.createOffer() }, kind = ButtonKind.PRIMARY, icon = TtIcons.Refresh, busy = hub.isBusy(Busy.OFFER))
                    }
                }
            }
            if (offer != null && !expired) {
                ExpiryLine(null, offer.expiresAt.toLong(), now, Modifier.padding(top = 16.dp).widthIn(max = 280.dp))
                Row(Modifier.padding(top = 16.dp), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                    TtButton("Copy the text", { env.copied(context, "Pairing text", offer.token, "Pairing text") }, icon = TtIcons.Copy)
                    TtButton("New code", { env.controller.createOffer() }, kind = ButtonKind.QUIET, icon = TtIcons.Refresh, busy = hub.isBusy(Busy.OFFER))
                }
            }
            BottomSpace()
        }
    }
}

// ---- Compare, wait, done, failed ----

/**
 * The code to compare: this device and the other on a small desk, "Does X show this code?", the
 * digits settling one by one, the expiry draining, and the two answers side by side. Also used
 * for an incoming request (over any page).
 */
@Composable
fun CompareStep(entry: SessionEntry, hub: HubState, ss: SyncState, incoming: Boolean) {
    val env = LocalEnv.current
    val form = LocalForm.current
    val now = rememberNow(1_000)
    val s = entry.session
    val peer = s.peer.name
    val busy = hub.isBusy(Busy.answer(s.sessionId))
    SystemBarIcons(lightIcons = Tt.colors.isDark)
    if (!incoming) androidx.activity.compose.BackHandler { env.controller.dismissSession(s.sessionId) }
    Column(Modifier.fillMaxSize().background(Tt.colors.wall)) {
        TtAppBar(onBack = if (incoming) null else ({ env.controller.dismissSession(s.sessionId) }), backLabel = "Stop pairing")
        PinnedBottom(
            maxWidth = 640.dp,
            content = {
                Box(Modifier.widthIn(max = if (form.tablet) 640.dp else 10_000.dp)) {
                    PairBand(env, hub, ss, s.peer, ghost = true, height = if (form.tablet) 230.dp else 196.dp, objH = if (form.tablet) 150.dp else 120.dp, horizon = if (form.tablet) 168.dp else 136.dp)
                }
                Column(Modifier.gutter().widthIn(max = 640.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                    val code = s.code
                    Text(
                        if (incoming) "$peer wants to pair" else "Does $peer show this code?",
                        style = if (incoming) Tt.type.display else Tt.type.head, color = Tt.colors.ink, textAlign = TextAlign.Center,
                        modifier = Modifier.padding(top = 20.dp).semantics { heading() },
                    )
                    if (incoming) {
                        Text(
                            if (code != null) "Accept only if $peer shows the same code." else "$peer used this ${env.selfKind}'s pairing code. Accept only if you just showed or sent it to $peer.",
                            style = Tt.type.bodyLarge, color = Tt.colors.ink2, textAlign = TextAlign.Center, modifier = Modifier.padding(top = 10.dp),
                        )
                    }
                    if (code != null) PairingDigits(code, Modifier.padding(top = 24.dp))
                    if (!incoming) {
                        Text(
                            "Pair only if all six digits match. If they don't, someone else may be trying to pair.",
                            style = Tt.type.body, color = Tt.colors.ink2, textAlign = TextAlign.Center, modifier = Modifier.padding(top = 18.dp),
                        )
                    }
                    ExpiryLine(entry, s.expiresAt.toLong(), now, Modifier.padding(top = 20.dp))
                }
            },
            bottom = {
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                    TtButton(
                        if (incoming) "Decline" else "They don't match", { env.real { env.controller.answer(s.sessionId, false) } },
                        size = ButtonSize.BIG, modifier = Modifier.weight(1f), enabled = !busy,
                    )
                    TtButton(
                        if (incoming) "Accept" else "Codes match", { env.real { env.controller.answer(s.sessionId, true) } },
                        kind = ButtonKind.PRIMARY, size = ButtonSize.BIG, icon = if (incoming) null else TtIcons.Check,
                        modifier = Modifier.weight(1f), busy = busy,
                    )
                }
            },
        )
    }
}

@Composable
private fun WaitingStep(entry: SessionEntry, hub: HubState, ss: SyncState) {
    val env = LocalEnv.current
    val form = LocalForm.current
    val now = rememberNow(1_000)
    val s = entry.session
    SystemBarIcons(lightIcons = Tt.colors.isDark)
    androidx.activity.compose.BackHandler { env.controller.dismissSession(s.sessionId) }
    Column(Modifier.fillMaxSize().background(Tt.colors.wall)) {
        TtAppBar(onBack = { env.controller.dismissSession(s.sessionId) }, backLabel = "Stop pairing")
        PinnedBottom(
            maxWidth = 640.dp,
            content = {
                Box(Modifier.widthIn(max = if (form.tablet) 640.dp else 10_000.dp)) {
                    PairBand(env, hub, ss, s.peer, ghost = true, height = if (form.tablet) 230.dp else 196.dp, objH = if (form.tablet) 150.dp else 120.dp, horizon = if (form.tablet) 168.dp else 136.dp)
                }
                Column(Modifier.gutter().widthIn(max = 640.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                    Text("Now confirm on ${s.peer.name}", style = Tt.type.head, color = Tt.colors.ink, textAlign = TextAlign.Center, modifier = Modifier.padding(top = 20.dp).semantics { heading() })
                    Text(
                        if (s.method == PairingMethod.CODE) "Accept on ${s.peer.name} when it shows the same code." else "${s.peer.name} asks its owner to accept this ${env.selfKind}.",
                        style = Tt.type.bodyLarge, color = Tt.colors.ink2, textAlign = TextAlign.Center, modifier = Modifier.padding(top = 10.dp),
                    )
                    s.code?.let { PairingDigits(it, Modifier.padding(top = 20.dp)) }
                    Row(Modifier.padding(top = 20.dp), verticalAlignment = Alignment.CenterVertically) {
                        SearchSpinner()
                        Spacer(Modifier.width(8.dp))
                        Text("Waiting for ${s.peer.name}", style = Tt.type.meta, color = Tt.colors.ink2, modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite })
                    }
                    ExpiryLine(entry, s.expiresAt.toLong(), now, Modifier.padding(top = 20.dp))
                }
            },
            bottom = { TtButton("Stop pairing", { env.controller.dismissSession(s.sessionId) }, size = ButtonSize.BIG, modifier = Modifier.fillMaxWidth()) },
        )
    }
}

/** The new device drops onto the desk (bouncy, from 46 dp above, its shadow growing in). */
@Composable
private fun DoneStep(entry: SessionEntry, hub: HubState, ss: SyncState) {
    val env = LocalEnv.current
    val form = LocalForm.current
    val s = entry.session
    SystemBarIcons(lightIcons = Tt.colors.isDark)
    fun finish() {
        Arrivals.justPaired = s.peer.id
        env.controller.dismissSession(s.sessionId)
        env.home()
    }
    androidx.activity.compose.BackHandler { finish() }
    Column(Modifier.fillMaxSize().background(Tt.colors.wall)) {
        TtAppBar(brand = true)
        PinnedBottom(
            maxWidth = 720.dp,
            content = {
                Box(Modifier.padding(top = 12.dp).widthIn(max = if (form.tablet) 720.dp else 10_000.dp)) {
                    PairBand(env, hub, ss, s.peer, ghost = false, arrive = true, height = if (form.tablet) 260.dp else 220.dp, objH = if (form.tablet) 170.dp else 132.dp, horizon = if (form.tablet) 190.dp else 156.dp)
                }
                Column(Modifier.gutter().widthIn(max = 720.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                    Text("${s.peer.name} is on your desk", style = Tt.type.display, color = Tt.colors.ink, textAlign = TextAlign.Center, modifier = Modifier.padding(top = 28.dp).semantics { heading(); liveRegion = LiveRegionMode.Polite })
                    Text(
                        "It connects by itself from now on, at home and away. Send it a file, or copy something on it and paste here.",
                        style = Tt.type.bodyLarge, color = Tt.colors.ink2, textAlign = TextAlign.Center, modifier = Modifier.padding(top = 12.dp),
                    )
                }
            },
            bottom = { TtButton("Done", { finish() }, kind = ButtonKind.PRIMARY, size = ButtonSize.BIG, modifier = Modifier.fillMaxWidth()) },
        )
    }
}

@Composable
private fun FailedStep(entry: SessionEntry) {
    val env = LocalEnv.current
    val s = entry.session
    val outcome = Format.pairingOutcome(s) ?: ("Not paired" to "Nothing was paired.")
    SystemBarIcons(lightIcons = Tt.colors.isDark)
    androidx.activity.compose.BackHandler { env.controller.dismissSession(s.sessionId) }
    Column(Modifier.fillMaxSize().background(Tt.colors.wall)) {
        TtAppBar(title = "Add a device", onBack = { env.controller.dismissSession(s.sessionId) })
        Column(Modifier.fillMaxSize().gutter().widthIn(max = 640.dp)) {
            Text(outcome.first, style = Tt.type.display, color = Tt.colors.ink, modifier = Modifier.padding(top = 24.dp).semantics { heading(); liveRegion = LiveRegionMode.Polite })
            Text(outcome.second, style = Tt.type.bodyLarge, color = Tt.colors.ink2, modifier = Modifier.padding(top = 12.dp))
            Spacer(Modifier.weight(1f))
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                TtButton("Close", { env.controller.dismissSession(s.sessionId); env.back() }, size = ButtonSize.BIG, modifier = Modifier.weight(1f))
                TtButton("Try again", { env.controller.dismissSession(s.sessionId) }, kind = ButtonKind.PRIMARY, size = ButtonSize.BIG, modifier = Modifier.weight(1f))
            }
            BottomSpace(20.dp)
        }
    }
}

/**
 * Over any page: a request that needs this user's answer (an incoming pairing, or the compare step
 * of one started here). A window of its own, so focus stays in it; it never closes by itself and
 * back does not answer it.
 */
@Composable
fun PairRequestScreen(entry: SessionEntry, hub: HubState) {
    val env = LocalEnv.current
    val ss by env.sync.state.collectAsStateWithLifecycle()
    dev.axihub.ui.components.Overlay(onDismiss = {}, dismissible = false, fullScreen = true) {
        Box(Modifier.fillMaxSize()) {
            CompareStep(entry, hub, ss, incoming = entry.session.direction == dev.axihub.core.PairingDirection.INCOMING)
        }
    }
}
