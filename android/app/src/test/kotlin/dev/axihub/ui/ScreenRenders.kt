package dev.axihub.ui

import android.Manifest
import android.graphics.Bitmap
import android.graphics.Canvas
import android.net.Uri
import android.os.Looper
import android.view.View
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import dev.axihub.AxiHubApp
import dev.axihub.FakeGateway
import dev.axihub.core.ConnectionState
import dev.axihub.core.DeviceStatus
import dev.axihub.core.DeviceType
import dev.axihub.core.HubEvent
import dev.axihub.core.NetworkKind
import dev.axihub.core.PairingDirection
import dev.axihub.core.PairingMethod
import dev.axihub.core.PairingSession
import dev.axihub.core.PairingStage
import dev.axihub.core.PeerInfo
import dev.axihub.core.Platform
import dev.axihub.core.SelfInfo
import dev.axihub.core.Transfer
import dev.axihub.core.TransferDirection
import dev.axihub.core.TransferItem
import dev.axihub.core.TransferState
import dev.axihub.hub.MemoryPrefs
import dev.axihub.hub.StartEvidence
import dev.axihub.sync.FakeSyncGateway
import dev.axihub.sync.Features
import dev.axihub.sync.ListenerStatus
import dev.axihub.sync.WorkerStatus
import dev.axihub.ui.components.LocalInlineDialogs
import dev.axihub.ui.nav.Destination
import dev.axihub.ui.theme.TabletopTheme
import kotlinx.coroutines.flow.MutableStateFlow
import org.junit.Assume.assumeTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import java.io.File

/**
 * Renders every screen of the app to PNG files on the JVM (Robolectric's native graphics), in
 * both themes, at the design's phone (412 x 915 dp, portrait) and tablet (1280 x 800 dp,
 * landscape) sizes, so they can be laid beside design/tabletop/screenshots/android. Synthetic
 * devices only (ui.Demo), with phase 2 on [FakeSyncGateway]. Opt-in, because it is slow:
 *
 *     gradlew :app:testDebugUnitTest --tests "dev.axihub.ui.ScreenRenders*" -Paxihub.renders=<folder>
 *
 * Optional: -Daxihub.renders.only=<comma-separated name prefixes>, -Daxihub.renders.scale=2 for
 * 2x files. These are renders, not device screenshots: the status bar, the gesture handle and
 * the camera feed are not drawn.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35])
class ScreenRenders {
    private val out: File? = System.getProperty("axihub.renders")?.let { File(it) }
    private val only = System.getProperty("axihub.renders.only")?.split(',')?.filter { it.isNotBlank() }
    private val scale = System.getProperty("axihub.renders.scale") ?: "1"

    // Renders show each screen at rest: under reduced motion every spring lands at once and the
    // live loops (the ring, the scan line) hold still, which is also how the app looks then.
    private val reduced = System.getProperty("axihub.renders.motion") != "on"

    private data class Form(val name: String, val qualifiers: String, val type: DeviceType)

    private val phone = Form("phone", "w412dp-h915dp-port", DeviceType.PHONE)
    private val tablet = Form("tablet", "w1280dp-h800dp-land", DeviceType.TABLET)

    private var appRef: AxiHubApp? = null

    private fun density() = if (scale == "2") "xhdpi" else "mdpi"

    private fun wanted(name: String) = only == null || only.any { name.startsWith(it) }

    private fun settle(rounds: Int = 30) {
        // Frames and animations run on Robolectric's clock, which only moves when told to; the
        // short real sleeps let work on the IO dispatcher finish.
        repeat(rounds) {
            shadowOf(Looper.getMainLooper()).idleFor(java.time.Duration.ofMillis(60))
            Thread.sleep(15)
        }
    }

    /** The hub as it is with the demo's devices: this device and three others, phase 2 on the fake. */
    private fun setUp(app: AxiHubApp, form: Form): FakeSyncGateway {
        // The owner's two systems, so the brand's own steps show (ColorOS on the phone, HarmonyOS on the tablet).
        org.robolectric.shadows.ShadowBuild.setManufacturer(if (form.type == DeviceType.TABLET) "HUAWEI" else "OnePlus")
        org.robolectric.shadows.ShadowBuild.setBrand(if (form.type == DeviceType.TABLET) "HUAWEI" else "OnePlus")
        appRef = app
        val selfId = Demo.SELF
        val self = SelfInfo(selfId, Demo.selfName(form.type), form.type, Platform.ANDROID, "0.5.0", DeviceStatus(64u, false, NetworkKind.WIFI, 0u), Demo.hub(dev.axihub.hub.HubState(), form.type).self!!.capabilities)
        app.controller.attach(FakeGateway().apply { stored = dev.axihub.core.Settings(Demo.selfName(form.type), startAtLogin = true, localNetworkOnly = false) })
        app.controller.onEvents(listOf(HubEvent.SelfChanged(self), HubEvent.PairedChanged(Demo.devices(form.type))))
        val fake = FakeSyncGateway(selfId = selfId)
        fake.seed(Demo.devices(form.type).map { FakeSyncGateway.DemoDevice(it.id, it.name, Features.isAndroid(it)) } + FakeSyncGateway.DemoDevice(selfId, "self", true))
        app.sync.attach(fake)
        app.sync.setWorkerStatus(WorkerStatus.Connected(System.currentTimeMillis() - 3_600_000, 4242, "listener", false))
        app.sync.setListenerStatus(ListenerStatus(granted = true, connected = true))
        app.sync.refreshApps()
        shadowOf(app).grantPermissions(Manifest.permission.CAMERA, Manifest.permission.POST_NOTIFICATIONS)
        // As on a set-up device: AxiHub exempt from battery optimisation.
        shadowOf(app.getSystemService(android.os.PowerManager::class.java)).setIgnoringBatteryOptimizations(app.packageName, true)
        settle()
        return fake
    }

    private fun render(name: String, form: Form, dark: Boolean, content: @Composable () -> Unit) {
        val file = File(out, "${form.name}-$name-${if (dark) "dark" else "light"}.png")
        if (!wanted("${form.name}-$name")) return
        // Setup screens read the real notification access when they resume (off on the JVM); put the demo's back.
        appRef?.sync?.setListenerStatus(ListenerStatus(granted = true, connected = true))
        RuntimeEnvironment.setQualifiers(form.qualifiers + (if (dark) "-night-" else "-notnight-") + density())
        val activity = Robolectric.buildActivity(ComponentActivity::class.java).setup().get()
        activity.setContent {
            TabletopTheme(darkTheme = dark, reducedMotion = reduced) {
                CompositionLocalProvider(LocalInlineDialogs provides true) { content() }
            }
        }
        settle()
        val view: View = activity.window.decorView
        val bmp = Bitmap.createBitmap(view.width.coerceAtLeast(1), view.height.coerceAtLeast(1), Bitmap.Config.ARGB_8888)
        view.draw(Canvas(bmp))
        file.parentFile?.mkdirs()
        file.outputStream().use { bmp.compress(Bitmap.CompressFormat.PNG, 100, it) }
        activity.finish()
    }

    private fun prefs(setupSeen: Boolean = true) = MemoryPrefs().apply {
        this.setupSeen = setupSeen
        // A set-up device has done its brand's steps; the first-run renders show them not done yet.
        stepsDone = if (setupSeen) setOf("coloros_auto_launch", "coloros_background", "coloros_lock_recents", "huawei_app_launch", "huawei_lock_recents") else emptySet()
        startEvidence = if (setupSeen) StartEvidence(bootSeenAt = System.currentTimeMillis(), replacedSeenAt = System.currentTimeMillis()) else StartEvidence()
        // The drawings the owner would choose for the demo's computers.
        drawings = Demo.drawings
    }

    private fun app(dest: Destination?, app: AxiHubApp, form: Form, setupSeen: Boolean = true): @Composable () -> Unit = {
        AppRoot(
            app.controller, app.sync, app.phone, prefs(setupSeen), MutableStateFlow(dest), onRequestHandled = {},
            buildModel = if (form.type == DeviceType.TABLET) "SLG_W09" else "PJE110", selfTypeOverride = form.type,
        )
    }

    private fun session(stage: PairingStage, direction: PairingDirection, id: String = "s1") = PairingSession(
        id, PeerInfo("ee".repeat(32), "Work laptop", DeviceType.LAPTOP), direction, PairingMethod.CODE, stage, "804317", null,
        (System.currentTimeMillis() + 114_000).toULong(),
    )

    @Test
    fun renderPhone() = renderAll(phone)

    /** Run from [ScreenRendersTablet], so it gets its own JVM. */
    fun renderTablet() = renderAll(tablet)

    private fun renderAll(form: Form) {
        assumeTrue("set -Paxihub.renders=<folder> to render", out != null)
        val app = RuntimeEnvironment.getApplication() as AxiHubApp
        val fake = setUp(app, form)
        val source = if (form.type == DeviceType.TABLET) Demo.PHONE else Demo.TABLET
        for (dark in listOf(false, true)) {
            render("home", form, dark, app(null, app, form))
            render("device", form, dark, app(Destination.Device(if (form.type == DeviceType.TABLET) Demo.PHONE else Demo.PC), app, form))
            render("device-laptop", form, dark, app(Destination.Device(Demo.LAPTOP), app, form))
            render("details", form, dark, app(Destination.Details(Demo.PC), app, form))
            render("history", form, dark, app(Destination.History(source), app, form))
            render("thisdevice", form, dark, app(Destination.ThisDevice, app, form))
            render("appmodes", form, dark, app(Destination.AppModes, app, form))
            render("settings", form, dark, app(Destination.Settings, app, form))
            render("transfers", form, dark, app(Destination.Transfers, app, form))
            render("log", form, dark, app(Destination.Log, app, form))
            for (step in listOf("welcome", "notifications", "battery", "autolaunch", "nearby", "find")) {
                render("setup-$step", form, dark, app(Destination.Setup(step), app, form, setupSeen = false))
            }
            render("clipboard-helper", form, dark, app(Destination.Setup("clipboard", flow = false), app, form))
            render("add-scan", form, dark, app(Destination.AddDevice, app, form))
            render("ring", form, dark) { RingScreen("Study PC", form.type == DeviceType.TABLET) { } }

            val photo = Shared(listOf(Uri.parse("content://media/external/images/1")), null)
            render("share-pick", form, dark) { Box(Modifier.fillMaxSize().background(Color(0xFF3B322B))) { ShareSheet(photo, null, {}) } }
        }

        // The phone away: its history is this device's own copy (tablet).
        if (form.type == DeviceType.TABLET) {
            val away = Demo.devices(form.type).map { if (it.id == Demo.PHONE) it.copy(state = ConnectionState.OFFLINE, path = null, lastSeen = (System.currentTimeMillis() - 40 * 60_000).toULong()) else it }
            app.controller.onEvents(listOf(HubEvent.PairedChanged(away)))
            settle()
            for (dark in listOf(false, true)) render("history-offline", form, dark, app(Destination.History(Demo.PHONE), app, form))
            app.controller.onEvents(listOf(HubEvent.PairedChanged(Demo.devices(form.type))))
            settle()
        }

        // Sending a photo from the share sheet, then sent.
        val sending = Transfer("share-1", Demo.PC, TransferDirection.OUTGOING, listOf(TransferItem("IMG_20261114_175502.jpg", 6_800_000u, "image/jpeg")), 6_800_000u, 3_100_000u, TransferState.TRANSFERRING, null, emptyList(), System.currentTimeMillis().toULong(), dev.axihub.core.TransferOrigin.SEND)
        fake.emit(HubEvent.TransferChanged(sending))
        settle()
        val photo = Shared(listOf(Uri.parse("content://media/external/images/1")), null)
        for (dark in listOf(false, true)) {
            render("share-sending", form, dark) { Box(Modifier.fillMaxSize().background(Color(0xFF3B322B))) { ShareSheet(photo, null, {}, initial = "sending" to Demo.PC) } }
            render("share-done", form, dark) { Box(Modifier.fillMaxSize().background(Color(0xFF3B322B))) { ShareSheet(photo, null, {}, initial = "sent" to Demo.PC) } }
        }
        fake.emit(HubEvent.TransferChanged(sending.copy(state = TransferState.DONE, bytesDone = 6_800_000u)))

        // A file asking to be saved (automatic saving off).
        val offer = Transfer("offer-1", Demo.PC, TransferDirection.INCOMING, listOf(TransferItem("Site plan.pdf", 6_800_000u, "application/pdf")), 6_800_000u, 0u, TransferState.OFFERED, null, emptyList(), System.currentTimeMillis().toULong(), dev.axihub.core.TransferOrigin.SEND)
        fake.emit(HubEvent.TransferChanged(offer))
        settle()
        for (dark in listOf(false, true)) render("file-request", form, dark, app(null, app, form))
        fake.emit(HubEvent.TransferChanged(offer.copy(state = TransferState.DECLINED)))

        // Pairing: the code to compare, an incoming request, and done.
        app.controller.onEvents(listOf(HubEvent.PairingChanged(session(PairingStage.AWAITING_CONFIRMATION, PairingDirection.OUTGOING))))
        settle()
        for (dark in listOf(false, true)) render("add-code", form, dark, app(Destination.AddDevice, app, form))
        app.controller.onEvents(listOf(HubEvent.PairingChanged(session(PairingStage.PAIRED, PairingDirection.OUTGOING))))
        settle()
        for (dark in listOf(false, true)) render("add-done", form, dark, app(Destination.AddDevice, app, form))
        app.controller.dismissSession("s1")
        app.controller.onEvents(listOf(HubEvent.PairingChanged(session(PairingStage.AWAITING_CONFIRMATION, PairingDirection.INCOMING, id = "s2"))))
        settle()
        for (dark in listOf(false, true)) render("pair-request", form, dark, app(null, app, form))
        app.controller.onEvents(listOf(HubEvent.PairingChanged(session(PairingStage.DECLINED, PairingDirection.INCOMING, id = "s2"))))

        // No devices yet.
        app.controller.onEvents(listOf(HubEvent.PairedChanged(emptyList())))
        settle()
        for (dark in listOf(false, true)) render("home-empty", form, dark, app(null, app, form))

        // AxiHub switched off: home says so, with the way back.
        app.controller.onEvents(listOf(HubEvent.PairedChanged(Demo.devices(form.type))))
        app.controller.detach(dev.axihub.hub.HubPhase.Off)
        settle()
        for (dark in listOf(false, true)) render("home-off", form, dark, app(null, app, form))
    }
}
