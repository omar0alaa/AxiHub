package dev.axihub.ui.screens

import android.Manifest
import android.app.StatusBarManager
import android.content.ComponentName
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.drawable.Icon as AndroidIcon
import android.os.Build
import android.provider.Settings
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.core.Animatable
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.core.content.ContextCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import dev.axihub.AxiHubApp
import dev.axihub.R
import dev.axihub.core.DeviceType
import dev.axihub.hub.HubState
import dev.axihub.setup.AutoStartState
import dev.axihub.setup.Brand
import dev.axihub.setup.Restrictions
import dev.axihub.setup.SettingsTarget
import dev.axihub.setup.SystemAccess
import dev.axihub.sync.SyncState
import dev.axihub.sync.WorkerStatus
import dev.axihub.ui.LocalEnv
import dev.axihub.ui.LocalForm
import dev.axihub.ui.SendClipboardTile
import dev.axihub.ui.SystemBarIcons
import dev.axihub.ui.copied
import dev.axihub.ui.components.ButtonKind
import dev.axihub.ui.components.ButtonSize
import dev.axihub.ui.components.TtAppBar
import dev.axihub.ui.components.TtButton
import dev.axihub.ui.components.WhereCard
import dev.axihub.ui.components.boldMarked
import dev.axihub.ui.device.AppTile
import dev.axihub.ui.device.BandItem
import dev.axihub.ui.device.DeskBand
import dev.axihub.ui.device.FaceData
import dev.axihub.ui.device.FaceLogic
import dev.axihub.ui.device.FaceMode
import dev.axihub.ui.device.FaceRole
import dev.axihub.ui.device.Footprint
import dev.axihub.ui.device.Models
import dev.axihub.ui.format.Format
import dev.axihub.ui.nav.Destination
import dev.axihub.ui.theme.LocalReducedMotion
import dev.axihub.ui.theme.Springs
import dev.axihub.ui.theme.Tt
import dev.axihub.ui.theme.TtIcons
import dev.axihub.worker.WorkerProtocol
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** The first-run steps, in order (spec/android.md 4.1); the clipboard helper and alerts are reached from Settings. */
val SETUP_FLOW = listOf("welcome", "notifications", "battery", "autolaunch", "nearby", "find")

/**
 * First-run setup, one step per screen: what the user gets, why, the exact setting in the
 * system's own words, and one button that opens it. On return the app checks again; when the
 * permission is there a green "Done" appears and the button becomes Next. What cannot be read
 * (auto launch) is proven later by the hub starting by itself, and said plainly until then.
 */
@Composable
fun SetupScreen(d: Destination.Setup, hub: HubState, ss: SyncState) {
    // Phase 3's sources (texts, calls, the screen, files) have their own steps, reached from Settings.
    if (d.step in SOURCE_STEPS) return SourceStepScreen(d, hub, ss)
    val env = LocalEnv.current
    val form = LocalForm.current
    val context = LocalContext.current
    val app = context.applicationContext as AxiHubApp
    val staying = rememberStayingConnected(hub, env.prefs)
    val brand = staying.checks.brand
    val tabletWord = env.selfKind
    var returned by rememberSaveable(d.step) { mutableStateOf(false) }
    var opened by rememberSaveable(d.step) { mutableStateOf(false) }
    LifecycleEventEffect(Lifecycle.Event.ON_RESUME) {
        app.refreshListenerStatus()
        staying.refresh()
        if (opened) returned = true
    }
    SystemBarIcons(lightIcons = Tt.colors.isDark)
    val notify = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { staying.refresh() }

    fun next() {
        if (!d.flow) return env.back()
        val i = SETUP_FLOW.indexOf(d.step)
        val following = SETUP_FLOW.getOrNull(i + 1)
        if (following != null) env.replace(Destination.Setup(following)) else finish(env)
    }
    fun open(targets: List<SettingsTarget>) {
        opened = true
        SystemAccess.open(context, targets)
    }

    val stepIndex = SETUP_FLOW.indexOf(d.step)
    val content = stepContent(d.step, brand, tabletWord, env.selfType)
    val granted: Boolean = when (d.step) {
        "notifications" -> ss.listener.granted
        "battery" -> staying.checks.batteryOptimizationExempt
        "autolaunch" -> brand == Brand.OTHER || staying.autoStart.state == AutoStartState.CONFIRMED
        "nearby" -> SystemAccess.onLocalNetwork(context)
        "alerts" -> staying.checks.notificationsAllowed && staying.checks.pairingChannelEnabled
        "clipboard" -> ss.worker is WorkerStatus.Connected
        else -> false
    }
    val launchStep = Restrictions.autoLaunchStep(brand)
    val markedOn = launchStep != null && launchStep.id in staying.stepsDone

    if (d.flow && d.step != "welcome") BackHandler { env.replace(Destination.Setup(SETUP_FLOW[(stepIndex - 1).coerceAtLeast(0)])) }

    Column(Modifier.fillMaxSize().background(Tt.colors.wall)) {
        TtAppBar(brand = d.step == "welcome", onBack = when {
            !d.flow -> env.back
            d.step == "welcome" -> null
            else -> ({ env.replace(Destination.Setup(SETUP_FLOW[(stepIndex - 1).coerceAtLeast(0)])) })
        })
        if (d.flow && stepIndex >= 1) Progress(stepIndex, Modifier.gutter().padding(top = 4.dp))
        val btn = if (form.tablet) Modifier.widthIn(min = 220.dp) else Modifier.fillMaxWidth()
        val body: @Composable ColumnScope.() -> Unit = {
                if (content.optional) Text("Optional", style = Tt.type.bodyStrong, color = Tt.colors.ink2, modifier = Modifier.padding(bottom = 10.dp))
                Text(content.title, style = Tt.type.display, color = Tt.colors.ink, modifier = Modifier.semantics { heading() })
                for (p in content.why) Text(boldMarked(p), style = Tt.type.bodyLarge, color = Tt.colors.ink2, modifier = Modifier.padding(top = 12.dp))
                content.where?.let { WhereCard(boldMarked(it), Modifier.padding(top = 16.dp)) }
                if (d.step == "notifications" && !granted && SystemAccess.restrictedSettings(context) == SystemAccess.RestrictedSettings.MAYBE_BLOCKED) {
                    WhereCard(boldMarked("If the switch is greyed out: in *App info*, tap *⋮*, then *Allow restricted settings*, and come back."), Modifier.padding(top = 10.dp))
                }
                if (d.step == "autolaunch" && staying.autoStart.state == AutoStartState.BLOCKED) {
                    Text(staying.autoStart.reason.orEmpty(), style = Tt.type.body, color = Tt.colors.danger, modifier = Modifier.padding(top = 12.dp))
                }
                if (d.step == "clipboard") ClipboardHelper(ss)
                if (granted) {
                    Row(Modifier.padding(top = 16.dp).semantics(mergeDescendants = true) { liveRegion = LiveRegionMode.Polite }, verticalAlignment = Alignment.CenterVertically) {
                        Icon(TtIcons.Check, null, tint = Tt.colors.live, modifier = Modifier.size(20.dp))
                        Spacer(Modifier.width(8.dp))
                        Text(content.doneWord, style = Tt.type.bodyStrong.copy(fontWeight = androidx.compose.ui.text.font.FontWeight(650)), color = Tt.colors.live)
                    }
                } else if (d.step == "autolaunch" && (returned || markedOn)) {
                    Text(
                        if (markedOn) "You said it is on. AxiHub can't read this setting; it shows here once AxiHub has started by itself after a restart or an update."
                        else "AxiHub can't read this setting. If AxiHub is switched on in that list, tap It's on.",
                        style = Tt.type.body, color = Tt.colors.ink2, modifier = Modifier.padding(top = 16.dp),
                    )
                }
        }
                val bottom: @Composable () -> Unit = {
                    when {
                        d.step == "welcome" -> TtButton("Get started", {
                            if (Build.VERSION.SDK_INT >= 33 && ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) {
                                notify.launch(Manifest.permission.POST_NOTIFICATIONS)
                            }
                            next()
                        }, kind = ButtonKind.PRIMARY, size = ButtonSize.BIG, modifier = btn)
                        d.step == "find" -> {
                            TtButton("Scan the code", { finish(env, thenAdd = true) }, kind = ButtonKind.PRIMARY, size = ButtonSize.BIG, icon = TtIcons.Qr, modifier = btn)
                            Spacer(Modifier.height(10.dp))
                            TtButton("Later", { finish(env) }, size = ButtonSize.BIG, modifier = btn)
                        }
                        granted -> TtButton(if (d.flow) "Next" else "Done", { next() }, kind = ButtonKind.PRIMARY, size = ButtonSize.BIG, modifier = btn)
                        d.step == "autolaunch" && (returned || markedOn) && launchStep != null -> {
                            TtButton(if (d.flow) "It's on, next" else "It's on", {
                                env.prefs.stepsDone = env.prefs.stepsDone + launchStep.id
                                staying.refresh()
                                next()
                            }, kind = ButtonKind.PRIMARY, size = ButtonSize.BIG, modifier = btn)
                            Spacer(Modifier.height(10.dp))
                            TtButton(content.action, { open(launchStep.targets) }, size = ButtonSize.BIG, icon = TtIcons.Ext, modifier = btn)
                        }
                        else -> {
                            if (content.action.isNotEmpty()) TtButton(content.action, {
                                when (d.step) {
                                    "notifications" -> { opened = true; SystemAccess.openNotificationAccess(context) }
                                    "battery" -> open(SystemAccess.batteryTargets())
                                    "autolaunch" -> launchStep?.let { open(it.targets) }
                                    "nearby" -> { opened = true; runCatching { context.startActivity(Intent(Settings.ACTION_WIFI_SETTINGS).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) } }
                                    "alerts" -> if (Build.VERSION.SDK_INT >= 33 && !staying.checks.notificationsAllowed &&
                                        ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
                                    ) notify.launch(Manifest.permission.POST_NOTIFICATIONS) else { opened = true; SystemAccess.openNotificationSettings(context) }
                                    "clipboard" -> addTile(context)
                                }
                            }, kind = ButtonKind.PRIMARY, size = ButtonSize.BIG, icon = if (d.step == "clipboard") TtIcons.Plus else TtIcons.Ext, modifier = btn)
                            if (d.step == "notifications" && SystemAccess.restrictedSettings(context) == SystemAccess.RestrictedSettings.MAYBE_BLOCKED) {
                                Spacer(Modifier.height(10.dp))
                                TtButton("Open app info", { open(listOf(SettingsTarget.AppDetails)) }, size = ButtonSize.BIG, modifier = btn)
                            }
                            if (d.step == "battery" && brand == Brand.COLOR_OS) {
                                Spacer(Modifier.height(10.dp))
                                TtButton("Open app info", { open(listOf(SettingsTarget.AppDetails)) }, size = ButtonSize.BIG, modifier = btn)
                            }
                            if (d.flow && (content.optional || d.step == "nearby")) {
                                Spacer(Modifier.height(10.dp))
                                TtButton(if (d.step == "nearby") "Next" else "Skip for now", { next() }, size = ButtonSize.BIG, modifier = btn)
                            } else if (d.flow) {
                                TtButton("Not now", { next() }, kind = ButtonKind.QUIET, modifier = btn.padding(top = 6.dp))
                            }
                        }
                    }
                }
        if (form.tablet) {
            // The tablet: one reading column, the buttons after the text, at its end.
            Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()), horizontalAlignment = Alignment.CenterHorizontally) {
                Illustration(d.step, hub, ss)
                Column(Modifier.gutter().widthIn(max = 680.dp).fillMaxWidth()) {
                    body()
                    Spacer(Modifier.height(28.dp))
                    Column(Modifier.fillMaxWidth(), horizontalAlignment = Alignment.End) { bottom() }
                    BottomSpace(20.dp)
                }
            }
        } else {
            // The phone: the answer pinned at the bottom, above the gesture area.
            PinnedBottom(
                content = {
                    Illustration(d.step, hub, ss)
                    Column(Modifier.gutter().fillMaxWidth()) { body() }
                },
                bottom = { bottom() },
            )
        }
    }
}

private fun finish(env: dev.axihub.ui.Env, thenAdd: Boolean = false) {
    env.prefs.setupSeen = true
    env.home()
    if (thenAdd) env.open(Destination.AddDevice)
}

/** The setup's thin progress: five segments under the app bar, done in ink, the current one in the accent. */
@Composable
private fun Progress(stepIndex: Int, modifier: Modifier) {
    val c = Tt.colors
    Row(modifier.fillMaxWidth().padding(bottom = 8.dp).semantics { contentDescription = "Step $stepIndex of ${SETUP_FLOW.size - 1}" }, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        for (i in 1 until SETUP_FLOW.size) {
            Box(
                Modifier.weight(1f).height(4.dp).clip(Tt.pill).background(
                    when {
                        i < stepIndex -> c.ink
                        i == stepIndex -> c.accent
                        else -> c.desk
                    },
                ),
            )
        }
    }
}

private class StepContent(
    val title: String,
    val why: List<String>,
    val where: String?,
    val action: String,
    val doneWord: String = "Done",
    val optional: Boolean = false,
)

private fun stepContent(step: String, brand: Brand, word: String, type: DeviceType): StepContent {
    val others = if (type == DeviceType.TABLET) "computer and phone" else "computer and tablet"
    return when (step) {
        "welcome" -> StepContent(
            "Put this $word on your desk",
            listOf(
                "AxiHub connects your phone, tablet and computers directly, with no account and no server. Copy on one, paste on another; read your notifications anywhere; send files in one move.",
                "First, a few things Android needs from you so it can stay connected.",
            ),
            null, "",
        )
        "notifications" -> StepContent(
            "Show this $word's notifications on your other devices",
            listOf("A message that arrives here also appears on your $others, where you can read it and reply."),
            "Android asks you to turn on *AxiHub* under *Notification access*.",
            "Open notification access",
        )
        "battery" -> StepContent(
            "Let AxiHub keep running in the background",
            listOf(
                when (brand) {
                    Brand.COLOR_OS -> "ColorOS pauses apps it thinks are idle. Without this, copies and notifications can arrive a minute late, or not at all."
                    Brand.HUAWEI -> "HarmonyOS pauses apps it thinks are idle. Without this, copies and notifications can arrive late, or not at all."
                    Brand.OTHER -> "Android pauses apps it thinks are idle. Without this, copies and notifications can arrive late, or not at all."
                },
            ),
            when (brand) {
                Brand.COLOR_OS -> "In *Battery*, set AxiHub to *Don't optimise*. Then in *App info › Battery usage*, switch on *Allow background activity*."
                else -> "Android asks whether to *stop optimising battery usage* for AxiHub. Choose *Allow*."
            },
            "Open battery settings",
        )
        "autolaunch" -> StepContent(
            "Let AxiHub start by itself",
            listOf("So your devices find each other again after this $word restarts, or after AxiHub is updated."),
            when (brand) {
                Brand.COLOR_OS -> "*Settings › Apps › Auto launch*, then turn on *AxiHub*. In recent apps, lock AxiHub too (pull its card down)."
                Brand.HUAWEI -> "*Settings › Apps › App launch › AxiHub*, choose *Manage manually* and turn on all three switches. In recent apps, lock AxiHub too."
                Brand.OTHER -> "Nothing to change on this $word: Android lets AxiHub start after a restart."
            },
            if (brand == Brand.HUAWEI) "Open app launch" else if (brand == Brand.COLOR_OS) "Open auto launch" else "",
            doneWord = if (brand == Brand.OTHER) "Nothing to change here" else "Done: AxiHub started by itself",
        )
        "nearby" -> StepContent(
            "Find your devices on this Wi-Fi",
            listOf("AxiHub looks for your computer on the same network. It never shares your location."),
            "Android needs no permission for this on this $word: only that it is on the same Wi-Fi as your computer. Away from home, your devices still reach each other through an encrypted relay.",
            "Open Wi-Fi settings",
            doneWord = "On Wi-Fi",
        )
        "find" -> StepContent(
            "Now find your computer",
            listOf("On your computer, install AxiHub, open it and choose *Add a device*. It shows a code to scan."),
            null, "",
        )
        "alerts" -> StepContent(
            "Let AxiHub tell you when a device asks",
            listOf("Pairing requests and files that need your answer reach you as notifications while AxiHub is not on screen."),
            "Android asks you to *Allow* notifications from AxiHub.",
            "Allow notifications",
            doneWord = "Allowed",
        )
        "clipboard" -> StepContent(
            "Copy here, paste on your computer",
            listOf(
                if (type == DeviceType.TABLET) "This tablet has no Wireless debugging, so the clipboard helper needs a USB cable to your computer after each restart. Without it, use the AxiHub tile in the control panel."
                else "Android only lets an app read what you copy in the background through Wireless debugging. Without it, use the AxiHub tile in Quick Settings to send what you copied.",
            ),
            if (type == DeviceType.TABLET) "Plug the tablet into your computer and tap *Allow* when it asks about USB debugging. AxiHub on the computer starts the helper."
            else "*Settings › System › Developer options › Wireless debugging*. Android turns it off when Wi-Fi changes; AxiHub on your computer starts the helper when it can.",
            if (Build.VERSION.SDK_INT >= 33) "Add the AxiHub tile" else "",
            doneWord = "On: what you copy here is sent by itself",
            optional = true,
        )
        else -> StepContent(step, emptyList(), null, "")
    }
}

/** The clipboard helper's state and, for the curious, how a computer starts it. */
@Composable
private fun ClipboardHelper(ss: SyncState) {
    val env = LocalEnv.current
    val context = LocalContext.current
    val app = context.applicationContext as AxiHubApp
    when (val w = ss.worker) {
        is WorkerStatus.Connected -> {
            Text("Running since ${Format.hm(w.since)}. It stops when this ${env.selfKind} restarts.", style = Tt.type.body, color = Tt.colors.ink2, modifier = Modifier.padding(top = 12.dp))
            if (w.otherVersion) Text("It was started from another version of AxiHub; start it again from the computer.", style = Tt.type.body, color = Tt.colors.warn, modifier = Modifier.padding(top = 6.dp))
            TtButton("Stop the helper", { app.worker?.stopWorker() }, modifier = Modifier.padding(top = 12.dp))
        }
        else -> {
            if (w is WorkerStatus.Rejected) Text(w.reason, style = Tt.type.body, color = Tt.colors.danger, modifier = Modifier.padding(top = 12.dp))
            val command = "adb shell '${WorkerProtocol.START_COMMAND}'"
            Column(Modifier.padding(top = 12.dp).fillMaxWidth().clip(Tt.r18).background(Tt.colors.paper).padding(16.dp)) {
                Text("Starting it from a computer yourself", style = Tt.type.bodyStrong, color = Tt.colors.ink)
                Text(command, style = Tt.type.meta, color = Tt.colors.ink2, maxLines = 3, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(top = 6.dp))
                TtButton("Copy the command", { env.copied(context, "Command", command, "Command") }, size = ButtonSize.SMALL, onPaper = true, icon = TtIcons.Copy, modifier = Modifier.padding(top = 10.dp))
            }
        }
    }
}

private fun addTile(context: android.content.Context) {
    if (Build.VERSION.SDK_INT < 33) return
    runCatching {
        context.getSystemService(StatusBarManager::class.java).requestAddTileService(
            ComponentName(context, SendClipboardTile::class.java),
            context.getString(R.string.tile_send_clipboard),
            AndroidIcon.createWithResource(context, R.drawable.ic_tile_clipboard),
            context.mainExecutor,
        ) { }
    }
}

/**
 * The step's illustration: this device and the computer on a desk, and the thing the permission
 * makes possible travelling between them as a paper slip (gentle spring).
 */
@Composable
internal fun Illustration(step: String, hub: HubState, ss: SyncState) {
    val env = LocalEnv.current
    val form = LocalForm.current
    val reduced = LocalReducedMotion.current
    val selfData = FaceLogic.forSelf(env.selfWord, ss, hub.self?.id, hub.self?.status)
    val self = BandItem("self", env.selfModel(hub.self?.id), selfData, FaceMode.Idle, tag = env.selfWord)
    val computer = BandItem("pc", Models.GENERIC_DESKTOP, FaceData(FaceRole.COMPUTER), FaceMode.Idle, tag = "Your computer")
    val ghost = BandItem("ghost", Models.GENERIC_LAPTOP, null, tag = if (step == "find") "Your computer" else null, ghost = true)
    val h = if (form.tablet) 330.dp else 240.dp
    BoxWithConstraints(Modifier.fillMaxWidth().widthIn(max = if (form.tablet) 760.dp else 10_000.dp).padding(top = 8.dp, bottom = 24.dp).clearAndSetSemantics { }) {
        when (step) {
            "welcome" -> DeskBand(
                listOf(self), height = h, objectHeight = if (form.tablet) 210.dp else 150.dp, horizon = if (form.tablet) 262.dp else 172.dp,
                pad = 40.dp, gap = 72.dp, centerTags = true, edge = true,
                footprint = Footprint("Your computer goes here", null),
            )
            "nearby", "find" -> DeskBand(
                listOf(self, ghost), height = h, objectHeight = if (form.tablet) 230.dp else 150.dp, horizon = if (form.tablet) 262.dp else 190.dp,
                pad = 40.dp, gap = 64.dp, centerTags = true, edge = true,
            )
            else -> {
                DeskBand(
                    listOf(self, computer), height = h, objectHeight = if (form.tablet) 230.dp else 150.dp, horizon = if (form.tablet) 262.dp else 190.dp,
                    pad = 32.dp, gap = 64.dp, centerTags = true, edge = true,
                )
                Slip(step, maxWidth.value, reduced)
            }
        }
    }
}

/** The slip travelling from this device towards the computer: a notification, a copied link, a tag. */
@Composable
internal fun Slip(step: String, width: Float, reduced: Boolean) {
    val c = Tt.colors
    val travels = step == "notifications" || step == "clipboard" || step in SOURCE_STEPS
    val p = remember(step) { Animatable(if (reduced) 1f else 0f) }
    LaunchedEffect(step) {
        if (!reduced) {
            delay(250)
            p.animateTo(1f, Springs.gentle())
        }
    }
    val slipW = 190f
    // Roughly over this device (left third) to over the computer (right two thirds).
    val x0 = width * 0.30f - slipW / 2f
    val x1 = width * (if (travels) 0.66f else 0.48f) - slipW / 2f
    val x = x0 + (x1 - x0) * p.value
    Row(
        Modifier
            .offset(x = x.dp, y = (24f + 30f * (1f - p.value)).dp)
            .graphicsLayer { alpha = p.value.coerceIn(0f, 1f); rotationZ = -4f + (if (travels) 6f else 2f) * p.value }
            .width(slipW.dp)
            .shadow(12.dp, Tt.r12, ambientColor = c.popShadow, spotColor = c.popShadow)
            .clip(Tt.r12)
            .background(c.paper)
            .padding(horizontal = 12.dp, vertical = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        when (step) {
            "notifications" -> {
                AppTile("com.whatsapp", "WhatsApp", null, 22.dp, radius = 6.dp)
                Spacer(Modifier.width(10.dp))
                Column {
                    Text("Sara", style = Tt.type.metaStrong, color = c.ink, maxLines = 1)
                    Text("Are we still on for 7?", style = Tt.type.meta, color = c.ink2, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
            }
            "clipboard" -> {
                Icon(TtIcons.Copy, null, tint = c.ink, modifier = Modifier.size(18.dp))
                Spacer(Modifier.width(10.dp))
                Text("example.com/padel-court-3", style = Tt.type.meta, color = c.accentInk, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            "battery" -> {
                Icon(TtIcons.Battery, null, tint = c.ink, modifier = Modifier.size(18.dp))
                Spacer(Modifier.width(10.dp))
                Text("Don't optimise", style = Tt.type.metaStrong, color = c.ink)
            }
            "texts" -> {
                Icon(TtIcons.Message, null, tint = c.ink, modifier = Modifier.size(18.dp))
                Spacer(Modifier.width(10.dp))
                Text("A text, with Reply", style = Tt.type.metaStrong, color = c.ink, maxLines = 1)
            }
            "calls" -> {
                Icon(TtIcons.Phone, null, tint = c.ink, modifier = Modifier.size(18.dp))
                Spacer(Modifier.width(10.dp))
                Text("Incoming call", style = Tt.type.metaStrong, color = c.ink, maxLines = 1)
            }
            "screen" -> {
                Icon(TtIcons.Hand, null, tint = c.ink, modifier = Modifier.size(18.dp))
                Spacer(Modifier.width(10.dp))
                Text("Tap from your PC", style = Tt.type.metaStrong, color = c.ink, maxLines = 1)
            }
            "files" -> {
                Icon(TtIcons.Folder, null, tint = c.ink, modifier = Modifier.size(18.dp))
                Spacer(Modifier.width(10.dp))
                Text("Your folders, from afar", style = Tt.type.metaStrong, color = c.ink, maxLines = 1)
            }
            "alerts" -> {
                Icon(TtIcons.Bell, null, tint = c.ink, modifier = Modifier.size(18.dp))
                Spacer(Modifier.width(10.dp))
                Text("Study PC wants to pair", style = Tt.type.metaStrong, color = c.ink, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            else -> {
                Icon(TtIcons.Power, null, tint = c.ink, modifier = Modifier.size(18.dp))
                Spacer(Modifier.width(10.dp))
                Text("Starts by itself", style = Tt.type.metaStrong, color = c.ink)
            }
        }
    }
}
