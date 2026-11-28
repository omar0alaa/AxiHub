package dev.axihub.screen

import android.Manifest
import android.content.ActivityNotFoundException
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.provider.Settings
import androidx.core.content.ContextCompat
import dev.axihub.setup.Brand
import dev.axihub.setup.SettingsTarget
import dev.axihub.setup.SetupStep
import dev.axihub.setup.SystemAccess

/** What the app can read about the screen engine's setup on this device. */
data class ScreenAccessState(
    val sdkInt: Int,
    val brand: Brand,
    /** AxiHub screen control is switched on in Accessibility. */
    val serviceEnabled: Boolean,
    /** ... and Android has bound it (it can take input now). */
    val serviceConnected: Boolean,
    /** Android 13+: "Allow restricted settings" for this sideloaded app. */
    val restricted: SystemAccess.RestrictedSettings,
    /** RECORD_AUDIO, needed only to send the device's sound. */
    val audioPermission: Boolean,
    /** MediaCodec has an Opus encoder (Android 10+ normally does). */
    val opusEncoder: Boolean,
)

/**
 * The setup steps for being viewed and controlled without debugging, as logic and words in the
 * style of [dev.axihub.setup.Restrictions] (the Tabletop UI shows them; this file has no UI).
 * Pure: the state comes from [ScreenAccess.read].
 *
 * Screen capture itself needs no setup: Android asks for consent at the start of every session.
 * Touch control needs the accessibility service switched on once, which on Android 13 and later
 * is a restricted setting for an app installed outside an app store: Android greys the switch out
 * until the user allows restricted settings for AxiHub in App info. Sound needs the microphone
 * permission (Android files capturing other apps' sound under it), asked when a viewer wants it.
 */
object ScreenSetup {
    const val STEP_RESTRICTED = "screen_restricted_settings"
    const val STEP_ACCESSIBILITY = "screen_accessibility"
    const val STEP_AUDIO = "screen_audio"

    /** The name of the service as Accessibility settings list it (res/values/strings.xml, screen_input_label). */
    const val SERVICE_NAME = "AxiHub screen control"

    /** Can a viewer tap and type here? */
    fun controlReady(state: ScreenAccessState) = state.serviceEnabled && state.serviceConnected

    /** Can a viewer hear this device? */
    fun audioReady(state: ScreenAccessState) = state.sdkInt >= 29 && state.audioPermission && state.opusEncoder

    /** The steps still to do, in order. Empty when control (and, with [wantAudio], sound) is ready. */
    fun steps(state: ScreenAccessState, wantAudio: Boolean = false): List<SetupStep> {
        val out = mutableListOf<SetupStep>()
        if (!state.serviceEnabled) {
            if (state.restricted == SystemAccess.RestrictedSettings.MAYBE_BLOCKED) out += restrictedStep(state.brand)
            out += accessibilityStep(state.brand)
        } else if (!state.serviceConnected) {
            out += accessibilityStep(state.brand).copy(
                title = "Turn $SERVICE_NAME off and on again",
                why = "It is switched on, but Android has not started it. This happens after the system stopped AxiHub; switching it off and on again starts it.",
            )
        }
        if (wantAudio && state.sdkInt >= 29 && !state.audioPermission && state.opusEncoder) out += audioStep()
        return out
    }

    /** One line for a settings row: what works now. */
    fun summary(state: ScreenAccessState): String = when {
        controlReady(state) -> "Your other devices can see this screen after you allow it each time, and tap and type on it."
        state.serviceEnabled -> "$SERVICE_NAME is on but not running. Turn it off and on again."
        else -> "Your other devices can see this screen after you allow it each time. To let them tap and type, switch on $SERVICE_NAME."
    }

    fun restrictedStep(brand: Brand) = SetupStep(
        id = STEP_RESTRICTED,
        title = "Allow restricted settings for AxiHub",
        how = when (brand) {
            Brand.COLOR_OS -> "First try to switch on $SERVICE_NAME (next step): ColorOS says the setting is restricted. Then open App info for AxiHub, tap ⋮ at the top right, choose Allow restricted settings and confirm. If there is no ⋮, open Settings › Apps › App management › AxiHub and look for it there."
            else -> "First try to switch on $SERVICE_NAME (next step): Android says the setting is restricted. Then open App info for AxiHub, tap ⋮ at the top right, choose Allow restricted settings and confirm."
        },
        why = "Android greys out accessibility switches of apps installed outside an app store until you allow this, once.",
        targets = listOf(SettingsTarget.AppDetails),
        buttonLabel = "Open app info",
    )

    fun accessibilityStep(brand: Brand) = SetupStep(
        id = STEP_ACCESSIBILITY,
        title = "Switch on $SERVICE_NAME",
        how = when (brand) {
            Brand.COLOR_OS -> "Settings › Accessibility (on some versions Additional settings › Accessibility, or Accessibility & convenience) › Downloaded apps or Installed apps › $SERVICE_NAME: switch it on and allow."
            Brand.HUAWEI -> "Settings › Accessibility features › Accessibility › $SERVICE_NAME (under Installed services): switch it on and confirm."
            Brand.OTHER -> "Settings › Accessibility › Downloaded apps (or Installed apps) › $SERVICE_NAME: switch it on and allow."
        },
        why = "It lets a device you are sharing your screen with tap, swipe and type here. It does nothing unless you accepted a screen session, and it never runs without the screen-capture prompt you allow each time.",
        targets = listOf(SettingsTarget.Action(Settings.ACTION_ACCESSIBILITY_SETTINGS), SettingsTarget.AppDetails),
        buttonLabel = "Open Accessibility",
    )

    fun audioStep() = SetupStep(
        id = STEP_AUDIO,
        title = "Allow sound to be shared",
        how = "Allow the microphone permission when AxiHub asks, or in App info › Permissions › Microphone.",
        why = "Android files capturing other apps' sound under the microphone permission. AxiHub records only what apps play, never the microphone, and only during a session you allowed.",
        targets = listOf(SettingsTarget.AppDetails),
        buttonLabel = "Open app info",
    )
}

/** Reads [ScreenAccessState] and opens the settings screens for it. */
object ScreenAccess {
    fun read(context: Context): ScreenAccessState = ScreenAccessState(
        sdkInt = Build.VERSION.SDK_INT,
        brand = Brand.detect(Build.MANUFACTURER, Build.BRAND),
        serviceEnabled = ScreenInputService.isEnabled(context),
        serviceConnected = ScreenInputService.current != null,
        restricted = SystemAccess.restrictedSettings(context),
        audioPermission = ContextCompat.checkSelfPermission(context, Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED,
        opusEncoder = AudioCapture.hasOpusEncoder(),
    )

    /**
     * The Accessibility list, with AxiHub's entry highlighted where Settings supports the
     * fragment-argument extra (AOSP does; vendors may ignore it). The per-service details screen
     * (`ACTION_ACCESSIBILITY_DETAILS_SETTINGS`) needs a permission only the system holds.
     */
    fun openAccessibility(context: Context): Boolean {
        val component = ComponentName(context, ScreenInputService::class.java).flattenToString()
        val intent = Intent(Settings.ACTION_ACCESSIBILITY_SETTINGS)
            .putExtra(":settings:fragment_args_key", component)
            .putExtra(":settings:show_fragment_args", android.os.Bundle().apply { putString(":settings:fragment_args_key", component) })
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        return try {
            context.startActivity(intent)
            true
        } catch (_: ActivityNotFoundException) {
            SystemAccess.open(context, listOf(SettingsTarget.AppDetails)) != null
        }
    }

    /** Opens the screen a step leads to. */
    fun open(context: Context, step: SetupStep): Boolean = when (step.id) {
        ScreenSetup.STEP_ACCESSIBILITY -> openAccessibility(context)
        else -> SystemAccess.open(context, step.targets) != null
    }
}
