package dev.axihub.ui

import android.graphics.Bitmap
import android.graphics.Canvas
import android.os.Looper
import android.view.View
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.runtime.Composable
import dev.axihub.AxiHubApp
import dev.axihub.FakeGateway
import dev.axihub.TestData
import dev.axihub.core.Capability
import dev.axihub.core.CapabilityRole
import dev.axihub.core.DeviceType
import dev.axihub.core.HubEvent
import dev.axihub.core.PathKind
import dev.axihub.core.Platform
import dev.axihub.core.SelfInfo
import dev.axihub.hub.MemoryPrefs
import dev.axihub.sync.Caps
import dev.axihub.sync.DeviceTab
import dev.axihub.sync.FakeSyncGateway
import dev.axihub.sync.ListenerStatus
import dev.axihub.sync.UnavailableSync
import dev.axihub.sync.WorkerStatus
import dev.axihub.ui.nav.Destination
import dev.axihub.ui.theme.AxiHubTheme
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
 * Renders the app's screens to PNG files on the JVM (Robolectric's native graphics), in both
 * themes and at the phone's and the tablet's sizes, with phase 2 running against
 * [FakeSyncGateway]. Opt-in, because it is slow:
 *
 *     gradlew :app:testDebugUnitTest --tests dev.axihub.ui.ScreenRenders -Paxihub.renders=<folder>
 *
 * These are renders, not device screenshots: fonts and layout are the app's own, but status
 * bars, system UI and real data are not.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35])
class ScreenRenders {
    private val out: File? = System.getProperty("axihub.renders")?.let { File(it) }

    private data class Size(val name: String, val qualifiers: String, val density: String)

    // The phone (OnePlus Ace 3 at its display-size setting) and the tablet (MatePad 11.5 S), in dp.
    private val phone = Size("phone", "w360dp-h792dp-port", "xxhdpi")
    private val tablet = Size("tablet", "w1120dp-h736dp-land", "xhdpi")
    private val tabletPortrait = Size("tablet-portrait", "w736dp-h1120dp-port", "xhdpi")

    private val selfId = "c".repeat(64)
    private val phoneId = TestData.TABLET
    private val all = Caps.PHASE2.map { Capability(it, listOf(CapabilityRole.SOURCE, CapabilityRole.SINK), 1u) } +
        Capability("status", listOf(CapabilityRole.SOURCE, CapabilityRole.SINK), 1u)

    private fun setUp(app: AxiHubApp, phase2: Boolean) {
        val self = SelfInfo(selfId, "MatePad tablet", DeviceType.TABLET, Platform.ANDROID, "0.3.0", null, if (phase2) all else listOf(TestData.status))
        val phoneDevice = TestData.paired(id = phoneId, name = "Pixel phone", type = DeviceType.PHONE, rtt = 8.0)
            .copy(platform = Platform.ANDROID, capabilities = if (phase2) all else listOf(TestData.status), status = dev.axihub.core.DeviceStatus(64u, false, dev.axihub.core.NetworkKind.WIFI, (System.currentTimeMillis() - 90_000).toULong()))
        // A computer shows notifications but is not a source of them (contract, phase 2).
        val pcCaps = all.map { if (it.id == Caps.NOTIFICATIONS) it.copy(roles = listOf(CapabilityRole.SINK)) else it }
        val pc = TestData.paired(rtt = 3.0).copy(capabilities = if (phase2) pcCaps else listOf(TestData.status), path = PathKind.DIRECT)
        val gateway = FakeGateway()
        app.controller.attach(gateway)
        app.controller.onEvents(listOf(HubEvent.SelfChanged(self), HubEvent.PairedChanged(listOf(phoneDevice, pc))))
        if (phase2) {
            val fake = FakeSyncGateway(selfId = selfId)
            fake.seed(listOf(FakeSyncGateway.DemoDevice(phoneId, "Pixel phone", true), FakeSyncGateway.DemoDevice(TestData.PC, "Study PC", false)))
            fake.progress("demo-2", 0uL)
            app.sync.attach(fake)
            app.sync.setWorkerStatus(WorkerStatus.Connected(System.currentTimeMillis() - 3_600_000, 4242, "listener", false))
            app.sync.setListenerStatus(ListenerStatus(granted = true, connected = true))
            app.sync.refreshApps()
        } else {
            app.sync.attach(UnavailableSync)
            app.sync.setWorkerStatus(WorkerStatus.Absent)
            app.sync.setListenerStatus(ListenerStatus(granted = false, connected = false))
        }
        settle()
    }

    private fun settle() {
        // Frames and animations run on Robolectric's clock, which only moves when told to;
        // the short real sleeps let work on the IO dispatcher finish.
        repeat(25) {
            shadowOf(Looper.getMainLooper()).idleFor(java.time.Duration.ofMillis(60))
            Thread.sleep(20)
        }
    }

    private fun render(name: String, size: Size, dark: Boolean, content: @Composable () -> Unit) {
        RuntimeEnvironment.setQualifiers(size.qualifiers + (if (dark) "-night-" else "-notnight-") + size.density)
        val activity = Robolectric.buildActivity(ComponentActivity::class.java).setup().get()
        activity.setContent { AxiHubTheme(darkTheme = dark) { content() } }
        settle()
        val view: View = activity.window.decorView
        val bmp = Bitmap.createBitmap(view.width.coerceAtLeast(1), view.height.coerceAtLeast(1), Bitmap.Config.ARGB_8888)
        view.draw(Canvas(bmp))
        val file = File(out, "$name-${size.name}-${if (dark) "dark" else "light"}.png")
        file.parentFile?.mkdirs()
        file.outputStream().use { bmp.compress(Bitmap.CompressFormat.PNG, 100, it) }
        activity.finish()
    }

    private fun app(dest: Destination, app: AxiHubApp): @Composable () -> Unit = {
        val prefs = MemoryPrefs().apply { setupSeen = true; stepsDone = setOf("coloros_auto_launch", "coloros_background", "coloros_lock_recents", "huawei_app_launch", "huawei_lock_recents") }
        AppRoot(app.controller, app.sync, prefs, MutableStateFlow(dest), onRequestHandled = {})
    }

    @Test
    fun renderScreens() {
        assumeTrue("set -Paxihub.renders=<folder> to render", out != null)
        val app = RuntimeEnvironment.getApplication() as AxiHubApp
        setUp(app, phase2 = true)
        for (dark in listOf(false, true)) {
            render("02-device-overview", phone, dark, app(Destination.Device(phoneId), app))
            render("03-device-notifications", phone, dark, app(Destination.Device(phoneId, DeviceTab.NOTIFICATIONS), app))
            render("04-device-files", phone, dark, app(Destination.Device(TestData.PC, DeviceTab.FILES), app))
            render("05-device-details", phone, dark, app(Destination.Device(TestData.PC, DeviceTab.DETAILS), app))
            render("06-this-device", phone, dark, app(Destination.ThisDevice, app))
            render("07-apps", phone, dark, app(Destination.NotificationApps, app))
            render("08-settings", phone, dark, app(Destination.Settings, app))
            render("09-share", phone, dark) { ShareSheet(Shared(emptyList(), "https://example.com/article/clipboard-sync"), onClose = {}) }
            render("10-ring", phone, dark) { RingScreen("Study PC", onStop = {}) }
            render("01-home", phone, dark, app(Destination.Home, app))
            render("11-device-notifications", tablet, dark, app(Destination.Device(phoneId, DeviceTab.NOTIFICATIONS), app))
            render("12-device-overview", tabletPortrait, dark, app(Destination.Device(phoneId), app))
        }
    }

    /** Run from [ScreenRendersCore021], so it gets its own JVM. */
    fun renderWithoutPhase2() {
        assumeTrue("set -Paxihub.renders=<folder> to render", out != null)
        val app = RuntimeEnvironment.getApplication() as AxiHubApp
        setUp(app, phase2 = false)
        for (dark in listOf(false, true)) {
            render("20-core021-device-overview", phone, dark, app(Destination.Device(phoneId), app))
            render("21-core021-this-device", phone, dark, app(Destination.ThisDevice, app))
            render("22-core021-settings", phone, dark, app(Destination.Settings, app))
        }
    }
}
