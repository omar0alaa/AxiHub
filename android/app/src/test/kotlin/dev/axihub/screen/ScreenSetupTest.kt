package dev.axihub.screen

import dev.axihub.setup.Brand
import dev.axihub.setup.SettingsTarget
import dev.axihub.setup.SystemAccess
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ScreenSetupTest {
    private val fresh = ScreenAccessState(
        sdkInt = 36, brand = Brand.COLOR_OS, serviceEnabled = false, serviceConnected = false,
        restricted = SystemAccess.RestrictedSettings.MAYBE_BLOCKED, audioPermission = false, opusEncoder = true,
    )

    @Test
    fun `a sideloaded app on Android 13+ allows restricted settings before switching the service on`() {
        val steps = ScreenSetup.steps(fresh)
        assertEquals(listOf(ScreenSetup.STEP_RESTRICTED, ScreenSetup.STEP_ACCESSIBILITY), steps.map { it.id })
        assertTrue(steps[0].how.contains("Allow restricted settings"))
        assertTrue(steps[1].how.contains(ScreenSetup.SERVICE_NAME))
        assertFalse(ScreenSetup.controlReady(fresh))
    }

    @Test
    fun `HarmonyOS 4 on Android 12 has no restricted-settings step and its own path`() {
        val tablet = fresh.copy(sdkInt = 31, brand = Brand.HUAWEI, restricted = SystemAccess.RestrictedSettings.NOT_NEEDED)
        val steps = ScreenSetup.steps(tablet)
        assertEquals(listOf(ScreenSetup.STEP_ACCESSIBILITY), steps.map { it.id })
        assertTrue(steps[0].how.contains("Accessibility features"))
        // Allowed already: no restricted step either.
        assertEquals(listOf(ScreenSetup.STEP_ACCESSIBILITY), ScreenSetup.steps(fresh.copy(restricted = SystemAccess.RestrictedSettings.ALLOWED)).map { it.id })
    }

    @Test
    fun `switched on but not bound asks to switch it off and on`() {
        val steps = ScreenSetup.steps(fresh.copy(serviceEnabled = true))
        assertEquals(1, steps.size)
        assertTrue(steps[0].title.contains("off and on"))
        val ready = fresh.copy(serviceEnabled = true, serviceConnected = true)
        assertTrue(ScreenSetup.controlReady(ready))
        assertTrue(ScreenSetup.steps(ready).isEmpty())
        assertTrue(ScreenSetup.summary(ready).contains("tap and type"))
    }

    @Test
    fun `sound needs the microphone permission and an Opus encoder, only when wanted`() {
        val ready = fresh.copy(serviceEnabled = true, serviceConnected = true)
        assertTrue(ScreenSetup.steps(ready, wantAudio = false).isEmpty())
        assertEquals(listOf(ScreenSetup.STEP_AUDIO), ScreenSetup.steps(ready, wantAudio = true).map { it.id })
        assertFalse(ScreenSetup.audioReady(ready))
        assertTrue(ScreenSetup.audioReady(ready.copy(audioPermission = true)))
        // Without an encoder no permission helps: no step, and no sound.
        assertTrue(ScreenSetup.steps(ready.copy(opusEncoder = false), wantAudio = true).isEmpty())
        assertFalse(ScreenSetup.audioReady(ready.copy(audioPermission = true, opusEncoder = false)))
    }

    @Test
    fun `every step ends in a screen that always exists`() {
        for (brand in Brand.values()) {
            for (step in ScreenSetup.steps(fresh.copy(brand = brand), wantAudio = true)) {
                assertEquals(step.id, SettingsTarget.AppDetails, step.targets.last())
            }
        }
    }
}
