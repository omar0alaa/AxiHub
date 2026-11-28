package dev.axihub.ui.screens

import android.content.Intent
import android.net.Uri
import android.os.Build
import android.provider.Settings
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import dev.axihub.AxiHubApp
import dev.axihub.hub.HubState
import dev.axihub.screen.ScreenAccess
import dev.axihub.screen.ScreenSetup
import dev.axihub.setup.Brand
import dev.axihub.setup.SettingsTarget
import dev.axihub.setup.SystemAccess
import dev.axihub.source.SourceAccess
import dev.axihub.source.SourceGrants
import dev.axihub.sync.SyncState
import dev.axihub.ui.LocalEnv
import dev.axihub.ui.LocalForm
import dev.axihub.ui.SystemBarIcons
import dev.axihub.ui.components.ButtonKind
import dev.axihub.ui.components.ButtonSize
import dev.axihub.ui.components.TtAppBar
import dev.axihub.ui.components.TtButton
import dev.axihub.ui.components.WhereCard
import dev.axihub.ui.components.boldMarked
import dev.axihub.ui.nav.Destination
import dev.axihub.ui.theme.Tt
import dev.axihub.ui.theme.TtIcons

/** The setup steps of this device's phase 3 sources, opened from Settings. */
val SOURCE_STEPS = setOf("texts", "calls", "screen", "files")

/** What a source step needs, pure (tested): which permissions are missing and what the step says. */
object SourceSteps {
    /**
     * Whether Android greys out the permission for this sideloaded app until the user allows
     * restricted settings: notification access and accessibility from Android 13, the SMS
     * permissions from Android 15 (enhanced confirmation; call log, phone and files are not
     * restricted).
     */
    fun restricted(step: String, g: SourceGrants): Boolean = when (step) {
        "texts" -> g.sdkInt >= 35 && !g.smsReady && g.restricted == SystemAccess.RestrictedSettings.MAYBE_BLOCKED
        "screen" -> g.sdkInt >= 33 && g.restricted == SystemAccess.RestrictedSettings.MAYBE_BLOCKED
        else -> false
    }

    fun done(step: String, g: SourceGrants, screenReady: Boolean): Boolean = when (step) {
        "texts" -> g.smsReady
        "calls" -> g.callsReady && g.callLog && g.answerCalls && g.callPhone
        "screen" -> screenReady
        // Android 10 has no all files access: there the media collections are what can be shared.
        "files" -> if (g.sdkInt >= 30) g.allFiles else g.media
        else -> false
    }

    /** The restricted-settings route in the system's own words, for this brand. */
    fun restrictedHow(brand: Brand): String = when (brand) {
        Brand.COLOR_OS -> "If Android says the setting is restricted: open *App info* for AxiHub, tap *⋮* at the top right and choose *Allow restricted settings* (no ⋮? look further down App info, or in *Settings › Apps › App management › AxiHub*). Then come back and tap Allow again."
        else -> "If Android says the setting is restricted: open *App info* for AxiHub, tap *⋮* at the top right and choose *Allow restricted settings*. Then come back and tap Allow again."
    }
}

/**
 * One of this device's phase 3 sources set up, in the first run's shape (spec/phase3.md 6.8,
 * 7.7): the desk with a slip travelling to the computer, what it gives, why, where in the system's
 * words, and one button that asks Android. The permissions are asked here, when the user wants
 * the feature, with a plain sentence first. On Android 13 and later a sideloaded app may first
 * need "Allow restricted settings" (Android 15 for texts), and the step says how when the switch
 * stays grey. When everything is there, Done turns the source on (the hub restarts to announce it).
 */
@Composable
fun SourceStepScreen(d: Destination.Setup, hub: HubState, ss: SyncState) {
    val env = LocalEnv.current
    val form = LocalForm.current
    val context = LocalContext.current
    val app = context.applicationContext as AxiHubApp
    var tick by remember { mutableIntStateOf(0) }
    var asked by rememberSaveable(d.step) { mutableStateOf(false) }
    LifecycleEventEffect(Lifecycle.Event.ON_RESUME) { tick++ }
    val g = remember(tick) { SourceAccess.read(context) }
    val screen = remember(tick) { ScreenAccess.read(context) }
    val done = SourceSteps.done(d.step, g, ScreenSetup.controlReady(screen))
    val request = rememberLauncherForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) { asked = true; tick++ }
    SystemBarIcons(lightIcons = Tt.colors.isDark)

    fun open(intent: Intent) {
        asked = true
        runCatching { context.startActivity(intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }
            .onFailure { SystemAccess.open(context, listOf(SettingsTarget.AppDetails)) }
    }

    /** Done: the source goes on (texts and calls restart the hub so it announces them). */
    fun finish() {
        when (d.step) {
            "texts" -> { env.prefs.smsSource = true; app.restartHub() }
            "calls" -> { env.prefs.callsSource = true; app.restartHub() }
            "files" -> { env.prefs.storageSource = true; app.sources.refreshStorage() }
        }
        env.back()
    }

    val kind = env.selfKind
    val title: String
    val why: List<String>
    val where: String?
    when (d.step) {
        "texts" -> {
            title = "Read and answer this $kind's texts on your other devices"
            why = listOf(
                "Your computer and tablet keep a copy of your conversations, so you can read them anywhere and reply. Sending always goes through this $kind, from its SIM.",
                "AxiHub is not your messaging app and changes nothing in it. Names come from your contacts if you allow it; otherwise your devices show numbers.",
            )
            where = buildString {
                append("Android asks you to allow *SMS* and *Phone* (for the SIM names), and optionally *Contacts*.")
                if (g.brand == Brand.COLOR_OS) append(" ColorOS can also ask before every text AxiHub sends: in *App info › Permissions › SMS*, choose *Allow*.")
            }
        }
        "calls" -> {
            title = "Let your devices ring when this $kind rings"
            why = listOf(
                "They show who is calling and can answer it onto this $kind, decline it or silence it, place a call, and show the call history. The call's sound stays on this $kind.",
                "AxiHub is not your phone app: it can't hold or swap calls, and muting works only where the $kind allows it.",
            )
            where = "Android asks you to allow *Phone* and *Call logs*. To silence a ringing call from another device, also allow *Do Not Disturb* access for AxiHub (optional)."
        }
        "screen" -> {
            title = "Let your devices tap and type on this $kind"
            why = listOf("When your computer or tablet shows this $kind's screen, you can use it from there too. Android only allows this through an accessibility service. AxiHub uses it only while you share the screen.")
            where = when (g.brand) {
                Brand.COLOR_OS -> "*Settings › Accessibility › Installed apps › AxiHub screen control*, then turn it on. Android warns that the app can control the device: that is what it is for, and only while you share."
                Brand.HUAWEI -> "*Settings › Accessibility features › Accessibility › AxiHub screen control*, then turn it on and confirm."
                Brand.OTHER -> "*Settings › Accessibility › Downloaded apps › AxiHub screen control*, then turn it on. Android warns that the app can control the device: that is what it is for, and only while you share."
            }
        }
        else -> {
            title = "Let your devices browse this $kind"
            why = listOf("They can look in its folders and copy from them, and add files where you allow it. They can't delete or move anything.")
            where = "For every folder, Android asks you to turn on *All files access* for AxiHub. Without it, your devices see only photos, videos and music."
        }
    }

    Column(Modifier.fillMaxSize().background(Tt.colors.wall)) {
        TtAppBar(onBack = env.back)
        val btn = if (form.tablet) Modifier.widthIn(min = 220.dp) else Modifier.fillMaxWidth()
        val body: @Composable ColumnScope.() -> Unit = {
            Text("Optional", style = Tt.type.bodyStrong, color = Tt.colors.ink2, modifier = Modifier.padding(bottom = 10.dp))
            Text(title, style = Tt.type.display, color = Tt.colors.ink, modifier = Modifier.semantics { heading() })
            for (p in why) Text(boldMarked(p), style = Tt.type.bodyLarge, color = Tt.colors.ink2, modifier = Modifier.padding(top = 12.dp))
            where?.let { WhereCard(boldMarked(it), Modifier.padding(top = 16.dp)) }
            if (!done && (SourceSteps.restricted(d.step, g) && (asked || d.step == "screen"))) {
                WhereCard(boldMarked(SourceSteps.restrictedHow(g.brand)), Modifier.padding(top = 10.dp))
            }
            if (d.step == "screen" && !done) {
                for (s in ScreenSetup.steps(screen).filter { it.id != ScreenSetup.STEP_ACCESSIBILITY }) {
                    Text(s.title, style = Tt.type.bodyStrong, color = Tt.colors.ink, modifier = Modifier.padding(top = 14.dp))
                }
            }
            if (done) {
                Row(Modifier.padding(top = 16.dp).semantics(mergeDescendants = true) { liveRegion = LiveRegionMode.Polite }, verticalAlignment = Alignment.CenterVertically) {
                    Icon(TtIcons.Check, null, tint = Tt.colors.live, modifier = Modifier.size(20.dp))
                    Spacer(Modifier.width(8.dp))
                    Text("Done", style = Tt.type.bodyStrong.copy(fontWeight = FontWeight(650)), color = Tt.colors.live)
                }
            }
        }
        val bottom: @Composable ColumnScope.() -> Unit = {
            if (done) {
                TtButton("Done", { finish() }, kind = ButtonKind.PRIMARY, size = ButtonSize.BIG, modifier = btn)
            } else {
                when (d.step) {
                    "texts" -> TtButton("Allow texts", { request.launch((SourceAccess.SMS_PERMISSIONS + SourceAccess.CONTACTS_PERMISSION).toTypedArray()) }, kind = ButtonKind.PRIMARY, size = ButtonSize.BIG, modifier = btn)
                    "calls" -> TtButton("Allow calls", { request.launch((SourceAccess.CALLS_PERMISSIONS + SourceAccess.CONTACTS_PERMISSION).toTypedArray()) }, kind = ButtonKind.PRIMARY, size = ButtonSize.BIG, modifier = btn)
                    "screen" -> TtButton("Open accessibility settings", { asked = true; ScreenAccess.openAccessibility(context) }, kind = ButtonKind.PRIMARY, size = ButtonSize.BIG, icon = TtIcons.Ext, modifier = btn)
                    else -> if (g.sdkInt < 30) {
                        TtButton("Allow photos and media", { request.launch(SourceAccess.mediaPermissions().toTypedArray()) }, kind = ButtonKind.PRIMARY, size = ButtonSize.BIG, modifier = btn)
                    } else TtButton("Allow all files", { open(Intent(Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION, Uri.parse("package:${context.packageName}"))) }, kind = ButtonKind.PRIMARY, size = ButtonSize.BIG, icon = TtIcons.Ext, modifier = btn)
                }
                if (SourceSteps.restricted(d.step, g) && (asked || d.step == "screen")) {
                    Spacer(Modifier.height(10.dp))
                    TtButton("Open app info", { open(SystemAccess.intentFor(context, SettingsTarget.AppDetails)) }, size = ButtonSize.BIG, modifier = btn)
                }
                if (d.step == "files") {
                    Spacer(Modifier.height(10.dp))
                    TtButton(
                        if (g.media) "Only photos, videos and music" else "Allow photos, videos and music only",
                        {
                            if (g.media) finish() else request.launch(SourceAccess.mediaPermissions().toTypedArray())
                        },
                        size = ButtonSize.BIG, modifier = btn,
                    )
                }
                if (d.step == "calls" && g.callsReady && !g.notificationPolicy && Build.VERSION.SDK_INT >= 23) {
                    Spacer(Modifier.height(10.dp))
                    TtButton("Allow silencing (Do Not Disturb access)", { open(Intent(Settings.ACTION_NOTIFICATION_POLICY_ACCESS_SETTINGS)) }, size = ButtonSize.BIG, modifier = btn)
                }
            }
        }
        if (form.tablet) {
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
