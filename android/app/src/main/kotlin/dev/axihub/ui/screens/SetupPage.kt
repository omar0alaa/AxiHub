package dev.axihub.ui.screens

import android.Manifest
import android.os.Build
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import dev.axihub.hub.HubController
import dev.axihub.hub.HubState
import dev.axihub.hub.LocalPrefs
import dev.axihub.sync.SyncState
import dev.axihub.setup.Brand
import dev.axihub.setup.Issue
import dev.axihub.setup.Restrictions
import dev.axihub.setup.SetupStep
import dev.axihub.setup.Severity
import dev.axihub.setup.SystemAccess
import dev.axihub.setup.SystemChecks
import dev.axihub.ui.PageColumn
import dev.axihub.ui.components.AxiButton
import dev.axihub.ui.components.Banner
import dev.axihub.ui.components.BannerTone
import dev.axihub.ui.components.ButtonKind
import dev.axihub.ui.components.Hairline
import dev.axihub.ui.components.PageTitle
import dev.axihub.ui.components.Section
import dev.axihub.ui.theme.Axi
import dev.axihub.ui.theme.AxiIcons

/** What the app detected about its own restrictions, refreshed whenever it comes back on screen. */
class RestrictionsView(
    val checks: SystemChecks,
    val issues: List<Issue>,
    val stepsDone: Set<String>,
    val refresh: () -> Unit,
) {
    val restricted: Boolean get() = Restrictions.looksRestricted(issues)
}

@Composable
fun rememberRestrictions(state: HubState, prefs: LocalPrefs): RestrictionsView {
    val context = LocalContext.current
    var tick by remember { mutableIntStateOf(0) }
    LifecycleEventEffect(Lifecycle.Event.ON_RESUME) { tick++ }
    val checks = remember(tick) { SystemAccess.read(context) }
    val done = remember(tick) { prefs.stepsDone }
    val issues = remember(checks, done, state.lastFreeze) { Restrictions.assess(checks, done, state.lastFreeze, System.currentTimeMillis()) }
    return RestrictionsView(checks, issues, done, refresh = { tick++ })
}

/**
 * First-run setup, reachable again from Settings: notification permission, battery optimisation,
 * and the brand's own background settings with direct links where the system has them.
 */
@Composable
fun SetupPage(state: HubState, ss: SyncState, prefs: LocalPrefs, controller: HubController, onDone: () -> Unit) {
    val context = LocalContext.current
    val view = rememberRestrictions(state, prefs)
    val checks = view.checks
    val brand = checks.brand
    val notify = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        if (!granted) SystemAccess.openNotificationSettings(context)
        view.refresh()
    }

    PageColumn {
        PageTitle("Keep AxiHub running", Modifier.padding(top = 8.dp))
        Text(
            "Your other devices can reach this ${deviceWord(brand)} only while AxiHub is running, including when it is not on screen. " +
                "To save battery, Android${if (brand != Brand.OTHER) " and ${brand.systemName}" else ""} pause or close apps in the background, " +
                "even while their notification is showing. A paused hub cannot announce itself or answer, so your other devices lose it " +
                "until you open AxiHub again. The settings below let it keep running.",
            style = Axi.type.body, color = Axi.colors.inkMuted, modifier = Modifier.padding(top = 8.dp).widthIn(max = 600.dp),
        )
        Text(
            "This device: ${Build.MANUFACTURER} ${Build.MODEL}, Android ${Build.VERSION.RELEASE} (API ${Build.VERSION.SDK_INT})" +
                if (brand != Brand.OTHER) ", ${brand.systemName}" else "",
            style = Axi.type.label, color = Axi.colors.inkFaint, modifier = Modifier.padding(top = 8.dp),
        )
        Spacer(Modifier.height(20.dp))
        val blocking = view.issues.filter { it.severity == Severity.BLOCKING }
        if (blocking.isNotEmpty()) {
            Banner(
                "AxiHub looks restricted",
                blocking.joinToString(" ") { "${it.title}: ${it.detail}" },
                tone = BannerTone.DANGER,
            )
            if (state.lastFreeze != null) {
                Spacer(Modifier.height(8.dp))
                AxiButton("I changed the settings, clear this", kind = ButtonKind.GHOST, onClick = { controller.clearFreeze() })
            }
        } else {
            Banner(
                "Nothing found that would stop the hub",
                if (view.issues.isEmpty()) "Everything AxiHub can check is set." else "Android's own settings are fine. Confirm the ${brand.systemName} steps below once you have done them; AxiHub cannot check those.",
                tone = BannerTone.INFO,
            )
        }

        Section("Notifications", description = "The hub's notification shows while it runs, and pairing requests reach you as notifications when AxiHub is not on screen.") {
            CheckRow(
                ok = checks.notificationsAllowed && checks.pairingChannelEnabled,
                okText = "Allowed",
                badText = if (!checks.notificationsAllowed) "Not allowed" else "Pairing notifications are off",
            ) {
                AxiButton("Allow", kind = ButtonKind.PRIMARY, onClick = {
                    if (Build.VERSION.SDK_INT >= 33 && !checks.notificationsAllowed) {
                        notify.launch(Manifest.permission.POST_NOTIFICATIONS)
                    } else {
                        SystemAccess.openNotificationSettings(context)
                    }
                })
            }
        }

        Section("Battery optimisation", description = "With optimisation on, Android may stop the hub when the screen is off.") {
            CheckRow(ok = checks.batteryOptimizationExempt, okText = "Not optimised", badText = "Optimised: the system may stop the hub") {
                AxiButton("Stop optimising", kind = ButtonKind.PRIMARY, onClick = { SystemAccess.open(context, SystemAccess.batteryTargets()) })
            }
        }

        if (checks.backgroundRestricted) {
            Section("Background restriction") {
                CheckRow(ok = false, okText = "", badText = "Background use is restricted for AxiHub") {
                    AxiButton("Open app info", kind = ButtonKind.PRIMARY, onClick = { SystemAccess.open(context, listOf(dev.axihub.setup.SettingsTarget.AppDetails)) })
                }
            }
        }

        val steps = Restrictions.brandSteps(brand)
        if (steps.isNotEmpty()) {
            Section(
                "${brand.systemName} steps",
                description = "${brand.systemName} adds its own limits, which apps cannot read. Do each step, then mark it done.",
            ) {
                var done by remember { mutableStateOf(prefs.stepsDone) }
                for (step in steps) {
                    BrandStepRow(step, step.id in done, onOpen = { SystemAccess.open(context, step.targets) }) { mark ->
                        done = if (mark) done + step.id else done - step.id
                        prefs.stepsDone = done
                        view.refresh()
                    }
                }
            }
        }

        Section(
            "Notifications to your other devices (optional)",
            description = "For your other devices to show this ${deviceWord(brand)}'s notifications and texts, AxiHub needs notification access.",
        ) {
            NotificationAccessSteps(ss, deviceWord(brand))
        }

        Spacer(Modifier.height(32.dp))
        AxiButton("Done", kind = ButtonKind.PRIMARY, large = true, onClick = {
            prefs.setupSeen = true
            onDone()
        })
    }
}

@Composable
private fun CheckRow(ok: Boolean, okText: String, badText: String, action: @Composable () -> Unit) {
    Column(Modifier.fillMaxWidth().padding(vertical = 14.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Icon(
                if (ok) AxiIcons.Check else AxiIcons.Alert, contentDescription = null,
                tint = if (ok) Axi.colors.accentInk else Axi.colors.danger, modifier = Modifier.size(18.dp),
            )
            Spacer(Modifier.width(8.dp))
            Text(if (ok) okText else badText, style = Axi.type.bodyMedium, color = if (ok) Axi.colors.accentInk else Axi.colors.danger)
        }
        if (!ok) {
            Spacer(Modifier.height(12.dp))
            action()
        }
    }
    Hairline()
}

@Composable
private fun BrandStepRow(step: SetupStep, done: Boolean, onOpen: () -> Unit, onMark: (Boolean) -> Unit) {
    Column(Modifier.fillMaxWidth().padding(vertical = 14.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            if (done) {
                Icon(AxiIcons.Check, contentDescription = null, tint = Axi.colors.accentInk, modifier = Modifier.size(18.dp))
                Spacer(Modifier.width(8.dp))
            }
            Text(step.title, style = Axi.type.title, color = Axi.colors.ink)
        }
        Text(step.how, style = Axi.type.body, color = Axi.colors.ink, modifier = Modifier.padding(top = 6.dp).widthIn(max = 600.dp))
        Text(step.why, style = Axi.type.bodySmall, color = Axi.colors.inkMuted, modifier = Modifier.padding(top = 4.dp).widthIn(max = 600.dp))
        Spacer(Modifier.height(12.dp))
        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            if (step.targets.isNotEmpty()) AxiButton(step.buttonLabel, onClick = onOpen, icon = AxiIcons.External)
            if (done) {
                AxiButton("Done", kind = ButtonKind.GHOST, icon = AxiIcons.Check, onClick = { onMark(false) })
            } else {
                AxiButton("Mark as done", kind = ButtonKind.DEFAULT, onClick = { onMark(true) })
            }
        }
    }
    Hairline()
}

private fun deviceWord(brand: Brand) = if (brand == Brand.HUAWEI) "device" else "phone"
