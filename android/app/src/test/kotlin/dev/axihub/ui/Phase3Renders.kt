package dev.axihub.ui

import android.Manifest
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.graphics.Canvas
import android.os.Looper
import android.view.View
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.axihub.AxiHubApp
import dev.axihub.FakeGateway
import dev.axihub.core.ActivityEntry
import dev.axihub.core.CallsChanged
import dev.axihub.core.ConnectionState
import dev.axihub.core.DeviceStatus
import dev.axihub.core.DeviceType
import dev.axihub.core.HubEvent
import dev.axihub.core.MediaState
import dev.axihub.core.MediaVolume
import dev.axihub.core.NetworkKind
import dev.axihub.core.Platform
import dev.axihub.core.ScreenState
import dev.axihub.core.SelfInfo
import dev.axihub.core.SmsSendRequest
import dev.axihub.core.SmsSendState
import dev.axihub.core.SourceRef
import dev.axihub.hub.MemoryPrefs
import dev.axihub.hub.StartEvidence
import dev.axihub.screen.ScreenControl
import dev.axihub.screen.ScreenRole
import dev.axihub.screen.ScreenSession
import dev.axihub.screen.ScreenSource
import dev.axihub.source.ImportCursor
import dev.axihub.sync.FakePhoneGateway
import dev.axihub.sync.FakeSyncGateway
import dev.axihub.sync.Features
import dev.axihub.sync.ListenerStatus
import dev.axihub.sync.Paper
import dev.axihub.sync.WorkerStatus
import dev.axihub.ui.components.LocalInlineDialogs
import dev.axihub.ui.nav.Destination
import dev.axihub.ui.screens.LocalRenderHints
import dev.axihub.ui.screens.LocalScreenPreview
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
 * Phase 3's screens rendered to PNG on the JVM (Robolectric's native graphics, as [ScreenRenders];
 * see android/README.md "Screen renders"): the device page's papers, messages, calls, media,
 * files, the screen viewer and its states, being viewed, settings, the setup steps and activity,
 * at the design's phone (412 x 915 dp) and tablet (1280 x 800 dp) sizes, light and dark, with
 * synthetic content ([PhoneSeed]). Opt-in:
 *
 *     gradlew :app:testDebugUnitTest --tests "dev.axihub.ui.Phase3Renders*" -Paxihub.renders=<folder>
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35])
class Phase3Renders {
    private val out: File? = System.getProperty("axihub.renders")?.let { File(it) }
    private val only = System.getProperty("axihub.renders.only")?.split(',')?.filter { it.isNotBlank() }
    private val scale = System.getProperty("axihub.renders.scale") ?: "1"

    private data class Form(val name: String, val qualifiers: String, val type: DeviceType)

    private val phone = Form("phone", "w412dp-h915dp-port", DeviceType.PHONE)
    private val tablet = Form("tablet", "w1280dp-h800dp-land", DeviceType.TABLET)

    private lateinit var app: AxiHubApp
    private lateinit var fake: FakePhoneGateway
    private var now = System.currentTimeMillis()

    private fun settle(rounds: Int = 30) {
        repeat(rounds) {
            shadowOf(Looper.getMainLooper()).idleFor(java.time.Duration.ofMillis(60))
            Thread.sleep(15)
        }
    }

    private fun wanted(name: String) = only == null || only.any { name.startsWith(it) }

    /** The other phone: the tablet's Pixel phone, or the phone's second phone (its drill-down pages). */
    private fun line(form: Form) = if (form.type == DeviceType.TABLET) Demo.PHONE else PhoneSeed.SPARE

    private fun setUp(form: Form) {
        org.robolectric.shadows.ShadowBuild.setManufacturer(if (form.type == DeviceType.TABLET) "HUAWEI" else "OnePlus")
        org.robolectric.shadows.ShadowBuild.setBrand(if (form.type == DeviceType.TABLET) "HUAWEI" else "OnePlus")
        app = RuntimeEnvironment.getApplication() as AxiHubApp
        now = System.currentTimeMillis()
        // Before Sources is first read: this phone's first import is done.
        app.prefs.smsImport = ImportCursor(ImportCursor.DONE, null, null, 3812, now - 600L * 86_400_000).encode()
        val devices = PhoneSeed.devices(form.type, now, spare = form.type == DeviceType.PHONE)
        val selfCaps = Demo.hub(dev.axihub.hub.HubState(), form.type).self!!.capabilities + PhoneSeed.selfSinks
        val self = SelfInfo(Demo.SELF, Demo.selfName(form.type), form.type, Platform.ANDROID, "0.6.0", DeviceStatus(if (form.type == DeviceType.TABLET) 88u else 64u, form.type == DeviceType.TABLET, NetworkKind.WIFI, 0u), selfCaps)
        val sync = FakeSyncGateway(selfId = Demo.SELF)
        sync.seed(devices.map { FakeSyncGateway.DemoDevice(it.id, it.name, Features.isAndroid(it)) } + FakeSyncGateway.DemoDevice(Demo.SELF, "self", true))
        fake = FakePhoneGateway()
        val pictures = File(out ?: File(System.getProperty("java.io.tmpdir")), "pictures").apply { mkdirs() }
        PhoneSeed.seed(fake, line(form), now, pictures)
        PhoneSeed.seedComputer(fake, Demo.PC, now, pictures)
        PhoneSeed.seedPhoneFiles(fake, Demo.PHONE, now, pictures, allFiles = true)
        if (form.type == DeviceType.PHONE) {
            // The tablet reports media but plays nothing: the slim card with the volume.
            fake.media[Demo.TABLET] = MediaState(Demo.TABLET, emptyList(), MediaVolume(6u, 15u, false), now.toULong())
            fake.rootsOf[Demo.TABLET] = fake.rootsOf[Demo.PC]!!
        }
        fake.activity += listOf(
            ActivityEntry(6u, (now - 4 * 60_000).toULong(), line(form), "sms_sent", mapOf("name" to "Maya Okafor", "sim" to "0")),
            ActivityEntry(5u, (now - 9 * 60_000).toULong(), line(form), "sms_failed", mapOf("name" to "Maya Okafor")),
            ActivityEntry(4u, (now - 89 * 60_000).toULong(), line(form), "call_missed", mapOf("name" to "Daniel Reyes")),
            ActivityEntry(3u, (now - 120 * 60_000).toULong(), Demo.PC, "files_received", mapOf("count" to "3", "bytes" to "8600000", "first_name" to "PXL_20261114_211802.jpg")),
            ActivityEntry(2u, (now - 180 * 60_000).toULong(), line(form), "screen_viewed", mapOf("seconds" to "360")),
            ActivityEntry(1u, (now - 300 * 60_000).toULong(), Demo.PC, "clipboard_received", mapOf("kind" to "text", "size" to "120")),
        )
        val gateway = FakeGateway(sync, fake).apply { stored = dev.axihub.core.Settings(Demo.selfName(form.type), startAtLogin = true, localNetworkOnly = false) }
        app.controller.attach(gateway)
        app.controller.onEvents(listOf(HubEvent.SelfChanged(self), HubEvent.PairedChanged(devices)))
        app.sync.attach(sync)
        app.phone.attach(fake)
        app.sync.setWorkerStatus(WorkerStatus.Connected(now - 3_600_000, 4242, "listener", false))
        app.sync.setListenerStatus(ListenerStatus(granted = true, connected = true))
        val grants = mutableListOf(Manifest.permission.CAMERA, Manifest.permission.POST_NOTIFICATIONS)
        if (form.type == DeviceType.PHONE) {
            grants += listOf(Manifest.permission.READ_SMS, Manifest.permission.SEND_SMS, Manifest.permission.READ_PHONE_STATE, Manifest.permission.READ_CALL_LOG, Manifest.permission.ANSWER_PHONE_CALLS, Manifest.permission.CALL_PHONE, Manifest.permission.READ_CONTACTS)
            shadowOf(app.packageManager).setSystemFeature(PackageManager.FEATURE_TELEPHONY, true)
            shadowOf(app.packageManager).setSystemFeature(PackageManager.FEATURE_TELEPHONY_CALLING, true)
        }
        shadowOf(app).grantPermissions(*grants.toTypedArray())
        shadowOf(app.getSystemService(android.os.PowerManager::class.java)).setIgnoringBatteryOptimizations(app.packageName, true)
        runCatching { org.robolectric.shadows.ShadowEnvironment::class.java.getMethod("setIsExternalStorageManager", Boolean::class.javaPrimitiveType).invoke(null, true) }
        settle()
    }

    private fun prefs(form: Form) = MemoryPrefs().apply {
        setupSeen = true
        stepsDone = setOf("coloros_auto_launch", "coloros_background", "coloros_lock_recents", "huawei_app_launch", "huawei_lock_recents")
        startEvidence = StartEvidence(bootSeenAt = System.currentTimeMillis(), replacedSeenAt = System.currentTimeMillis())
        drawings = Demo.drawings
        if (form.type == DeviceType.PHONE) { smsSource = true; callsSource = true }
        screenSource = true
        storageSource = true
    }

    private fun render(name: String, form: Form, dark: Boolean, rounds: Int = 30, content: @Composable () -> Unit) {
        val file = File(out, "${form.name}-$name-${if (dark) "dark" else "light"}.png")
        if (!wanted("${form.name}-$name")) return
        app.sync.setListenerStatus(ListenerStatus(granted = true, connected = true))
        RuntimeEnvironment.setQualifiers(form.qualifiers + (if (dark) "-night-" else "-notnight-") + if (scale == "2") "xhdpi" else "mdpi")
        val activity = Robolectric.buildActivity(ComponentActivity::class.java).setup().get()
        activity.setContent {
            TabletopTheme(darkTheme = dark, reducedMotion = true) {
                CompositionLocalProvider(LocalInlineDialogs provides true) { content() }
            }
        }
        settle(rounds)
        val view: View = activity.window.decorView
        val bmp = Bitmap.createBitmap(view.width.coerceAtLeast(1), view.height.coerceAtLeast(1), Bitmap.Config.ARGB_8888)
        view.draw(Canvas(bmp))
        file.parentFile?.mkdirs()
        file.outputStream().use { bmp.compress(Bitmap.CompressFormat.PNG, 100, it) }
        activity.finish()
    }

    private fun page(dest: Destination?, form: Form, hints: Map<String, String> = emptyMap()): @Composable () -> Unit = {
        CompositionLocalProvider(LocalRenderHints provides hints, LocalScreenPreview provides { SyntheticScreen() }) {
            AppRoot(
                app.controller, app.sync, app.phone, prefs(form), MutableStateFlow(dest), onRequestHandled = {},
                buildModel = if (form.type == DeviceType.TABLET) "SLG_W09" else "PJE110", selfTypeOverride = form.type,
            )
        }
    }

    private fun both(name: String, form: Form, dest: Destination?, hints: Map<String, String> = emptyMap(), rounds: Int = 30) {
        for (dark in listOf(false, true)) render(name, form, dark, rounds, page(dest, form, hints))
        // A viewer page that was left stops its session (the render's activity is not disposed).
        if (dest is Destination.Screen) { app.phone.forgetScreen(dest.id); settle(4) }
    }

    private fun calls(source: String, list: List<dev.axihub.core.CallInfo>, ring: Boolean) {
        fake.live[source] = list
        app.phone.onCoreEvents(listOf(HubEvent.CallsChanged(CallsChanged(source, list, ring))))
        settle()
    }

    private fun setPhone(state: ConnectionState) {
        val devices = PhoneSeed.devices(DeviceType.TABLET, now).map {
            if (it.id == Demo.PHONE) it.copy(state = state, path = if (state == ConnectionState.ONLINE) it.path else null, lastSeen = now.toULong()) else it
        }
        app.controller.onEvents(listOf(HubEvent.PairedChanged(devices)))
        settle()
    }

    private fun screenAnswer(state: ScreenState, control: dev.axihub.core.ScreenControl = dev.axihub.core.ScreenControl.TOUCH, error: String? = null) {
        fake.screenAnswer = { state }
        fake.screenControl = control
        fake.screenError = error
    }

    @Test
    fun renderPhone() = renderAll(phone)

    /** Run from [Phase3RendersTablet], so it gets its own JVM. */
    fun renderTablet() = renderAll(tablet)

    private fun renderAll(form: Form) {
        assumeTrue("set -Paxihub.renders=<folder> to render", out != null)
        setUp(form)
        val line = line(form)
        if (form.type == DeviceType.TABLET) {
            both("home", form, null)
            both("phone-overview", form, Destination.Device(Demo.PHONE))
            both("pc-page", form, Destination.Device(Demo.PC))
            // A text being sent from here, and one that failed (spec/phase3.md 2.2).
            app.phone.onCoreEvents(listOf(HubEvent.SmsSendChanged(SmsSendRequest("r1", Demo.PHONE, "+1 555 0142", "Yes, and I'll make a bigger bowl.", 0u, SmsSendState.SENDING, null, null, (now - 30_000).toULong()))))
            settle()
            both("messages", form, Destination.Device(Demo.PHONE, Paper.MESSAGES.code, "1"))
            both("messages-search", form, Destination.Device(Demo.PHONE, Paper.MESSAGES.code, "4"), mapOf("messages.query" to "code"))
            both("messages-new", form, Destination.Device(Demo.PHONE, Paper.MESSAGES.code), mapOf("messages.compose" to "true", "messages.to" to "Ma"))
            app.phone.onCoreEvents(listOf(HubEvent.SmsHistoryChanged(SourceRef(Demo.PHONE))))
            settle()
            both("messages-first-import", form, Destination.Device(Demo.PHONE, Paper.MESSAGES.code, "1"))
            both("calls", form, Destination.Device(Demo.PHONE, Paper.CALLS.code))
            both("files-phone", form, Destination.Device(Demo.PHONE, Paper.FILES.code), mapOf("files.root" to "internal", "files.path" to "DCIM/Camera", "files.selected" to "DCIM/Camera/PXL_20261114_211802.jpg|DCIM/Camera/PXL_20261114_208731.jpg"), rounds = 70)
            both("files-roots", form, Destination.Device(Demo.PHONE, Paper.FILES.code))
            both("files-pc", form, Destination.Device(Demo.PC, Paper.FILES.code))
            calls(Demo.PHONE, PhoneSeed.ringing(Demo.PHONE, now), ring = true)
            both("call-incoming", form, Destination.Device(Demo.PHONE))
            calls(Demo.PHONE, PhoneSeed.inCall(Demo.PHONE, now), ring = false)
            both("call-in-progress", form, Destination.Device(Demo.PHONE))
            calls(Demo.PHONE, emptyList(), ring = false)
            screenAnswer(ScreenState.AWAITING_CONSENT)
            both("screen-waiting-for-allow", form, Destination.Screen(Demo.PHONE))
            screenAnswer(ScreenState.LIVE)
            both("screen-live", form, Destination.Screen(Demo.PHONE))
            screenAnswer(ScreenState.LIVE, dev.axihub.core.ScreenControl.NONE)
            both("screen-view-only", form, Destination.Screen(Demo.PHONE))
            screenAnswer(ScreenState.ENDED, error = "declined")
            both("screen-declined", form, Destination.Screen(Demo.PHONE))
            screenAnswer(ScreenState.ENDED, error = "no answer")
            both("screen-no-answer", form, Destination.Screen(Demo.PHONE))
            screenAnswer(ScreenState.ENDED, error = "busy: another device is viewing this screen")
            both("screen-busy", form, Destination.Screen(Demo.PHONE))
            both("settings", form, Destination.Settings, mapOf("settings.scroll" to "880"))
            both("setup-tap-and-type", form, Destination.Setup("screen", flow = false))
            both("activity", form, Destination.Log)
            // The phone away: its conversations are this tablet's copy; sending needs it back.
            fake.media.remove(Demo.PHONE)
            app.phone.onCoreEvents(listOf(HubEvent.MediaChanged(MediaState(Demo.PHONE, emptyList(), MediaVolume(9u, 15u, false), now.toULong()))))
            settle()
            both("media-nothing-playing", form, Destination.Device(Demo.PHONE))
            setPhone(ConnectionState.OFFLINE)
            both("messages-phone-away", form, Destination.Device(Demo.PHONE, Paper.MESSAGES.code, "1"))
        } else {
            // Home with the four devices of the design; the second phone only for the drill-down pages.
            val four = PhoneSeed.devices(form.type, now)
            app.controller.onEvents(listOf(HubEvent.PairedChanged(four)))
            settle()
            both("home", form, null)
            beingViewed(true)
            both("screen-being-viewed", form, null)
            beingViewed(false)
            app.controller.onEvents(listOf(HubEvent.PairedChanged(PhoneSeed.devices(form.type, now, spare = true))))
            settle()
            both("pc-page", form, Destination.Device(Demo.PC))
            both("pc-files", form, Destination.Device(Demo.PC, Paper.FILES.code))
            both("tablet-page", form, Destination.Device(Demo.TABLET))
            both("messages-list", form, Destination.Device(line, Paper.MESSAGES.code))
            both("messages-conversation", form, Destination.Device(line, Paper.MESSAGES.code, "1"))
            both("calls", form, Destination.Device(line, Paper.CALLS.code))
            calls(line, PhoneSeed.ringing(line, now), ring = true)
            both("call-incoming", form, Destination.Device(line))
            calls(line, PhoneSeed.inCall(line, now), ring = false)
            both("call-in-progress", form, Destination.Device(line))
            calls(line, emptyList(), ring = false)
            screenAnswer(ScreenState.LIVE)
            both("screen-live-tablet", form, Destination.Screen(Demo.TABLET))
            screenAnswer(ScreenState.AWAITING_CONSENT)
            both("screen-waiting-tablet", form, Destination.Screen(Demo.TABLET))
            both("settings", form, Destination.Settings, mapOf("settings.scroll" to "1000"))
            both("setup-tap-and-type", form, Destination.Setup("screen", flow = false))
            both("setup-texts", form, Destination.Setup("texts", flow = false))
            both("setup-files", form, Destination.Setup("files", flow = false))
            both("activity", form, Destination.Log)
        }
    }

    @Suppress("UNCHECKED_CAST")
    private fun beingViewed(on: Boolean) {
        val field = ScreenSource::class.java.getDeclaredField("_session").apply { isAccessible = true }
        val flow = field.get(ScreenSource) as MutableStateFlow<ScreenSession?>
        flow.value = if (on) ScreenSession("s9", Demo.TABLET, ScreenRole.SOURCE, dev.axihub.screen.ScreenState.LIVE, 1080, 2400, control = ScreenControl.TOUCH, startedAt = now - 120_000) else null
        settle()
    }
}

/** The tablet's phase 3 renders, in a JVM of their own. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35])
class Phase3RendersTablet {
    @Test
    fun renderTablet() = Phase3Renders().renderTablet()
}

/**
 * What stands in for another device's live picture in the renders (a JVM decodes no video):
 * a flat synthetic home screen, never shown by the app.
 */
@Composable
private fun SyntheticScreen() {
    Box(Modifier.fillMaxSize().background(Color(0xFF6E8FB0))) {
        Box(Modifier.fillMaxWidth().fillMaxSize(0.45f).align(Alignment.BottomCenter).background(Color(0xFFC98B55)))
        Column(Modifier.fillMaxSize().padding(14.dp)) {
            Text("21:41", color = Color.White, fontSize = 30.sp)
            Spacer(Modifier.height(18.dp))
            val tiles = listOf(0xFF25D366, 0xFF3D7BF7, 0xFFEA4335, 0xFF2F9E44, 0xFF4A154B, 0xFFF2C94C, 0xFF1ED760, 0xFF8E8E93)
            for (row in 0 until 2) {
                Row(Modifier.fillMaxWidth().padding(top = 10.dp)) {
                    for (i in 0 until 4) {
                        Box(Modifier.weight(1f).padding(6.dp).aspectRatio(1f).clip(RoundedCornerShape(10.dp)).background(Color(tiles[row * 4 + i])))
                    }
                }
            }
        }
        Box(Modifier.align(Alignment.BottomCenter).padding(bottom = 8.dp).size(60.dp, 4.dp).clip(RoundedCornerShape(2.dp)).background(Color.White))
    }
}
